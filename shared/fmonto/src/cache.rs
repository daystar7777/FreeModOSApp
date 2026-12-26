//! 256 KiB slab arena, 16 KiB CLOCK block cache, open-time memory sizing (`DESIGN.ko.md` §7.2),
//! and zero-copy 16-row restart-point binary search over cached `LEAF` blocks (`FORMAT.ko.md` §6.2).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::env::{CacheBudgetMode, Env, MemStats, Slab, BLOCKS_PER_SLAB, SLAB_BYTES};
use crate::error::IoError;
use crate::format::{shared_prefix, BLOCK, BODY, MAX_INLINE, MAX_KEY, MAX_VALUE, RESTART_INTERVAL, TABLE_HAS_VALUES};
use crate::varint::{DecodeError, Reader};

/// Computes `(slots, budget_bytes, headroom_bytes, floor_cache_bytes)` using `DESIGN.ko.md` §7.2–§7.3.
pub fn compute_budget_detail(
    mode: CacheBudgetMode,
    mem_stats: Option<MemStats>,
    fixed_bytes: usize,
    image_bytes: usize,
) -> (usize, usize, i64, usize) {
    let floor_cache = image_bytes.min(4 * 1024 * 1024);
    let mut headroom: i64 = 0;
    let target_total = match mode {
        CacheBudgetMode::Fixed(bytes) => fixed_bytes.saturating_add(bytes),
        CacheBudgetMode::Full { max_bytes } => fixed_bytes.saturating_add(image_bytes.min(max_bytes)),
        CacheBudgetMode::Auto { max_bytes, ratio_num, ratio_den } => {
            if let Some(m) = mem_stats {
                let page = m.page_size.max(4096);
                let ram = m.total_phys.saturating_mul(page);
                let min_unit = (ram / 128).clamp(1024 * 1024, 16 * 1024 * 1024);
                let has_pf = m.pagefile_total > 0;
                let reserve = (if has_pf { 12u64 } else { 24u64 }).saturating_mul(min_unit);
                let commit_free = m.commit_limit.saturating_sub(m.commit_system_reserve).saturating_sub(m.commit_charge).saturating_mul(page);
                let raw_avail = m.avail_phys.saturating_mul(page).min(commit_free);
                headroom = (raw_avail as i128 - reserve as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
                let avail = raw_avail.saturating_sub(reserve);
                let ratio_cap = ram.saturating_mul(ratio_num as u64).checked_div(ratio_den.max(1) as u64).unwrap_or(0);
                let upper = (max_bytes as u64).min(ratio_cap) / if has_pf { 1 } else { 2 };
                let lower = (fixed_bytes as u64).saturating_add(floor_cache as u64);
                let total = if lower > upper { lower } else { (fixed_bytes as u64).saturating_add(avail).clamp(lower, upper) };
                usize::try_from(total).unwrap_or(max_bytes)
            } else {
                fixed_bytes.saturating_add(image_bytes.max(4 * 1024 * 1024).min(max_bytes))
            }
        }
    };
    let cache_bytes = target_total.saturating_sub(fixed_bytes);
    let slots = (cache_bytes / BLOCK).max(1);
    (slots, slots.saturating_mul(BLOCK), headroom, floor_cache)
}

/// Computes the 16 KiB slot capacity and total byte budget using the exact `DESIGN.ko.md` §7.2 rule.
pub fn compute_cache_budget(mode: CacheBudgetMode, mem_stats: Option<MemStats>, fixed_bytes: usize, image_bytes: usize) -> (usize, usize) {
    let (s, b, _, _) = compute_budget_detail(mode, mem_stats, fixed_bytes, image_bytes);
    (s, b)
}

#[derive(Clone, Copy, Debug)]
struct SlotMeta {
    key: Option<(u8, u32)>,
    ref_bit: u8,
    pin_count: u16,
}

/// 16 KiB block cache backed by 256 KiB slabs with CLOCK (second-chance) eviction.
///
/// Memory is acquired from `Env::alloc_slab` in 256 KiB slabs (`BLOCKS_PER_SLAB = 16` slots)
/// while eviction operates strictly at 16 KiB block granularity (`DESIGN.ko.md` §7.2).
pub struct BlockCache {
    slabs: Vec<Slab>,
    meta: Vec<SlotMeta>,
    index: BTreeMap<(u8, u32), usize>,
    slots_cap: usize,
    budget_bytes: usize,
    clock_hand: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

impl BlockCache {
    pub fn new(slots_cap: usize, budget_bytes: usize) -> Self {
        Self {
            slabs: Vec::new(),
            meta: Vec::new(),
            index: BTreeMap::new(),
            slots_cap: slots_cap.max(1),
            budget_bytes,
            clock_hand: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    pub fn slots_cap(&self) -> usize {
        self.slots_cap
    }

    pub fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    pub fn slots_used(&self) -> usize {
        self.index.len()
    }

    pub fn slabs_allocated(&self) -> usize {
        self.slabs.len()
    }

    /// Recomputes budget capacity, compacting and releasing trailing 256 KiB slabs when shrinking (§7.3).
    pub fn resize_cap(&mut self, slots_cap: usize, budget_bytes: usize) {
        let new_cap = slots_cap.max(1);
        self.slots_cap = new_cap;
        self.budget_bytes = budget_bytes;
        if self.meta.len() > new_cap {
            self.shrink_to(new_cap);
        }
    }

    /// Evicts lowest-priority CLOCK entries, compacts survivors into `0..target_slots`, and drops
    /// freed trailing 256 KiB slabs back to the OS (`munmap` on FreeModOS, `DESIGN.ko.md` §7.3).
    pub fn shrink_to(&mut self, target_slots: usize) {
        let cap = target_slots.max(1);
        while self.index.len() > cap {
            let len = self.meta.len();
            if len == 0 { break; }
            let mut evicted = false;
            for _ in 0..(2 * len + 1) {
                let idx = self.clock_hand % len;
                self.clock_hand = (idx + 1) % len;
                if self.meta[idx].key.is_none() || self.meta[idx].pin_count > 0 { continue; }
                if self.meta[idx].ref_bit != 0 { self.meta[idx].ref_bit = 0; continue; }
                if let Some(old_k) = self.meta[idx].key.take() {
                    self.index.remove(&old_k);
                    self.evictions = self.evictions.saturating_add(1);
                    evicted = true;
                    break;
                }
            }
            if !evicted { break; }
        }
        // Compact surviving slots above `cap` down into free slots `< cap`.
        let mut dst = 0usize;
        for src in cap..self.meta.len() {
            let Some(k) = self.meta[src].key.take() else { continue; };
            while dst < cap && self.meta[dst].key.is_some() { dst += 1; }
            if dst >= cap { self.index.remove(&k); continue; }
            let mut tmp = crate::env::alloc_block_buf();
            tmp.copy_from_slice(self.slot_slice(src));
            self.slot_slice_mut(dst).copy_from_slice(&tmp[..]);
            self.meta[dst] = SlotMeta { key: Some(k), ref_bit: self.meta[src].ref_bit, pin_count: 0 };
            self.index.insert(k, dst);
            dst += 1;
        }
        self.meta.truncate(cap);
        let max_slabs = cap.div_ceil(BLOCKS_PER_SLAB);
        self.slabs.truncate(max_slabs);
        if self.clock_hand >= self.meta.len().max(1) { self.clock_hand = 0; }
    }

    /// Clears all cached entries (retaining allocated slabs only up to `slots_cap`).
    pub fn clear(&mut self) {
        self.index.clear();
        let max_slabs = self.slots_cap.div_ceil(BLOCKS_PER_SLAB);
        self.slabs.truncate(max_slabs);
        self.meta.clear();
        self.clock_hand = 0;
    }

    /// Drops all cached blocks belonging to `file_no` (e.g. after generation switch or wipe).
    pub fn invalidate_file(&mut self, file_no: u8) {
        let keys: Vec<(u8, u32)> = self
            .index
            .keys()
            .copied()
            .filter(|&(f, _)| f == file_no)
            .collect();
        for k in keys {
            if let Some(slot) = self.index.remove(&k) {
                self.meta[slot].key = None;
                self.meta[slot].ref_bit = 0;
            }
        }
    }

    /// Looks up `(file_no, block_no)` in cache, marking it recently used on hit.
    pub fn get(&mut self, file_no: u8, block_no: u32) -> Option<&[u8]> {
        let &slot = self.index.get(&(file_no, block_no))?;
        self.meta[slot].ref_bit = 1;
        self.hits = self.hits.saturating_add(1);
        Some(self.slot_slice(slot))
    }

    /// Returns a cached block without touching stats (used for §7.4-1 in-place repair check).
    pub fn peek(&self, file_no: u8, block_no: u32) -> Option<&[u8]> {
        let &slot = self.index.get(&(file_no, block_no))?;
        Some(self.slot_slice(slot))
    }

    /// Inserts a verified 16 KiB block into the cache, allocating a 256 KiB slab or evicting a
    /// 16 KiB slot via CLOCK as needed. Returns the slot index.
    pub fn insert<E: Env>(
        &mut self,
        env: &E,
        file_no: u8,
        block_no: u32,
        data: &[u8],
    ) -> Result<usize, IoError> {
        debug_assert_eq!(data.len(), BLOCK);
        self.misses = self.misses.saturating_add(1);

        if let Some(&slot) = self.index.get(&(file_no, block_no)) {
            self.slot_slice_mut(slot).copy_from_slice(data);
            self.meta[slot].ref_bit = 1;
            return Ok(slot);
        }

        // 1. Reuse any invalidated/free slot in existing meta table.
        if let Some(slot) = self.meta.iter().position(|m| m.key.is_none() && m.pin_count == 0) {
            self.slot_slice_mut(slot).copy_from_slice(data);
            self.meta[slot] = SlotMeta {
                key: Some((file_no, block_no)),
                ref_bit: 1,
                pin_count: 0,
            };
            self.index.insert((file_no, block_no), slot);
            return Ok(slot);
        }

        // 2. Grow into a new slot within `slots_cap`, allocating a 256 KiB slab when needed.
        if self.meta.len() < self.slots_cap {
            let slot = self.meta.len();
            let slab_idx = slot / BLOCKS_PER_SLAB;
            if slab_idx >= self.slabs.len() {
                if let Ok(slab) = env.alloc_slab() {
                    self.slabs.push(slab);
                } else if !self.meta.is_empty() {
                    // Memory pressure: fall back to evicting an existing slot rather than failing.
                    return self.evict_and_insert(file_no, block_no, data);
                } else {
                    return Err(IoError::NoMem);
                }
            }
            self.meta.push(SlotMeta {
                key: Some((file_no, block_no)),
                ref_bit: 1,
                pin_count: 0,
            });
            self.slot_slice_mut(slot).copy_from_slice(data);
            self.index.insert((file_no, block_no), slot);
            return Ok(slot);
        }

        // 3. Evict one 16 KiB slot using CLOCK (second-chance).
        self.evict_and_insert(file_no, block_no, data)
    }

    fn evict_and_insert(
        &mut self,
        file_no: u8,
        block_no: u32,
        data: &[u8],
    ) -> Result<usize, IoError> {
        let len = self.meta.len();
        if len == 0 {
            return Err(IoError::NoMem);
        }
        // At most `2 * len` steps guarantees finding an unpinned victim (first pass clears ref_bit).
        for _ in 0..(2 * len + 1) {
            let idx = self.clock_hand % len;
            self.clock_hand = (idx + 1) % len;
            if self.meta[idx].pin_count > 0 {
                continue;
            }
            if self.meta[idx].ref_bit != 0 {
                self.meta[idx].ref_bit = 0;
                continue;
            }
            if let Some(old_key) = self.meta[idx].key.take() {
                self.index.remove(&old_key);
                self.evictions = self.evictions.saturating_add(1);
            }
            self.slot_slice_mut(idx).copy_from_slice(data);
            self.meta[idx] = SlotMeta {
                key: Some((file_no, block_no)),
                ref_bit: 1,
                pin_count: 0,
            };
            self.index.insert((file_no, block_no), idx);
            return Ok(idx);
        }
        Err(IoError::NoMem)
    }

    #[inline]
    pub fn slot_slice(&self, slot: usize) -> &[u8] {
        let slab = slot / BLOCKS_PER_SLAB;
        let off = slot % BLOCKS_PER_SLAB;
        self.slabs[slab].slot(off)
    }

    #[inline]
    fn slot_slice_mut(&mut self, slot: usize) -> &mut [u8] {
        let slab = slot / BLOCKS_PER_SLAB;
        let off = slot % BLOCKS_PER_SLAB;
        self.slabs[slab].slot_mut(off)
    }

    /// Returns total byte footprint of allocated 256 KiB slabs.
    pub fn slab_bytes_allocated(&self) -> usize {
        self.slabs.len().saturating_mul(SLAB_BYTES)
    }
}

// ---------------------------------------------------------------------------
// Leaf block binary search & decoding (FORMAT.ko.md §6.2)
// ---------------------------------------------------------------------------

/// Value descriptor located inside a verified `LEAF` block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafValueRef<'a> {
    Inline(&'a [u8]),
    Overflow { size: usize, first_block: u32 },
}

/// Decodes the key at a restart offset (`same == 0` guaranteed by format).
fn read_restart_key(rows_bytes: &[u8], offset: usize) -> Result<&[u8], DecodeError> {
    if offset >= rows_bytes.len() {
        return Err(DecodeError("restart offset out of bounds"));
    }
    let mut r = Reader::new(&rows_bytes[offset..]);
    let b = r.u8()?;
    let same = if (b >> 4) < 15 {
        usize::from(b >> 4)
    } else {
        15usize
            .checked_add(r.varint_usize()?)
            .ok_or(DecodeError("prefix overflow"))?
    };
    if same != 0 {
        return Err(DecodeError("restart row has non-zero prefix"));
    }
    let rest = if (b & 15) < 15 {
        usize::from(b & 15)
    } else {
        15usize
            .checked_add(r.varint_usize()?)
            .ok_or(DecodeError("rest overflow"))?
    };
    if rest > MAX_KEY {
        return Err(DecodeError("key too long"));
    }
    r.take(rest)
}

/// Decodes one value header (inline slice or overflow descriptor) from a leaf `Reader`.
pub fn read_leaf_value<'a>(
    r: &mut Reader<'a>,
    flags: u8,
) -> Result<LeafValueRef<'a>, DecodeError> {
    if (flags & TABLE_HAS_VALUES) == 0 {
        return Ok(LeafValueRef::Inline(&[]));
    }
    let enc = r.varint()?;
    let size_u64 = enc >> 1;
    let is_long = (enc & 1) != 0;
    let size = usize::try_from(size_u64).map_err(|_| DecodeError("value size overflow"))?;
    if is_long != (size > MAX_INLINE) || size > MAX_VALUE {
        return Err(DecodeError("value length/inline flag mismatch"));
    }
    if !is_long {
        Ok(LeafValueRef::Inline(r.take(size)?))
    } else {
        let first = u32::try_from(r.varint()?)
            .map_err(|_| DecodeError("overflow block id exceeds u32"))?;
        Ok(LeafValueRef::Overflow {
            size,
            first_block: first,
        })
    }
}

/// Searches a verified raw 16 KiB `LEAF` block for `target` using binary search over the
/// 16-row restart table (`RESTART_INTERVAL = 16`), inspecting at most 16 sequential rows.
pub fn leaf_lookup<'a>(
    block_bytes: &'a [u8],
    table_flags: u8,
    target: &[u8],
) -> Result<Option<LeafValueRef<'a>>, DecodeError> {
    if block_bytes.len() != BLOCK {
        return Err(DecodeError("short leaf block"));
    }
    let restarts = usize::from(u16::from_le_bytes([block_bytes[6], block_bytes[7]]));
    let used = u32::from_le_bytes([
        block_bytes[16],
        block_bytes[17],
        block_bytes[18],
        block_bytes[19],
    ]) as usize;
    let row_count = u32::from_le_bytes([
        block_bytes[20],
        block_bytes[21],
        block_bytes[22],
        block_bytes[23],
    ]) as usize;
    if used > BODY || row_count == 0 || restarts == 0 {
        return Err(DecodeError("invalid leaf metadata"));
    }
    let body = &block_bytes[64..64 + used];
    let restart_bytes = restarts
        .checked_mul(2)
        .ok_or(DecodeError("restart table overflow"))?;
    if restart_bytes > body.len() {
        return Err(DecodeError("restart table exceeds body"));
    }
    let rows_end = body.len() - restart_bytes;
    let rows_slice = &body[..rows_end];
    let restart_slice = &body[rows_end..];

    let restart_off = |i: usize| -> usize {
        usize::from(u16::from_le_bytes([
            restart_slice[i * 2],
            restart_slice[i * 2 + 1],
        ]))
    };

    // Binary search for the last restart index whose key <= target.
    let mut lo = 0usize;
    let mut hi = restarts;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let k = read_restart_key(rows_slice, restart_off(mid))?;
        if k <= target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 {
        return Ok(None);
    }
    let restart_idx = lo - 1;
    let start_off = restart_off(restart_idx);
    let end_off = if restart_idx + 1 < restarts {
        restart_off(restart_idx + 1)
    } else {
        rows_end
    };
    if start_off > end_off || end_off > rows_end {
        return Err(DecodeError("non-monotonic restart offsets"));
    }

    let mut r = Reader::new(&rows_slice[start_off..end_off]);
    let mut key_buf: Vec<u8> = Vec::with_capacity(64);
    let mut row_in_group = 0usize;

    while !r.is_empty() && row_in_group < RESTART_INTERVAL {
        let b = r.u8()?;
        let same = if (b >> 4) < 15 {
            usize::from(b >> 4)
        } else {
            15usize
                .checked_add(r.varint_usize()?)
                .ok_or(DecodeError("same overflow"))?
        };
        let rest = if (b & 15) < 15 {
            usize::from(b & 15)
        } else {
            15usize
                .checked_add(r.varint_usize()?)
                .ok_or(DecodeError("rest overflow"))?
        };
        if same > key_buf.len() || same + rest > MAX_KEY {
            return Err(DecodeError("corrupt prefix key"));
        }
        let suffix = r.take(rest)?;
        key_buf.truncate(same);
        key_buf.extend_from_slice(suffix);

        let val_ref = read_leaf_value(&mut r, table_flags)?;
        match key_buf.as_slice().cmp(target) {
            core::cmp::Ordering::Equal => return Ok(Some(val_ref)),
            core::cmp::Ordering::Greater => return Ok(None),
            core::cmp::Ordering::Less => {}
        }
        row_in_group += 1;
    }
    Ok(None)
}

/// Decodes every row `(key, LeafValueRef)` of a verified `LEAF` block in sorted order.
pub fn leaf_decode_all<'a>(
    block_bytes: &'a [u8],
    table_flags: u8,
) -> Result<Vec<(Vec<u8>, LeafValueRef<'a>)>, DecodeError> {
    if block_bytes.len() != BLOCK {
        return Err(DecodeError("short leaf block"));
    }
    let restarts = usize::from(u16::from_le_bytes([block_bytes[6], block_bytes[7]]));
    let used = u32::from_le_bytes([
        block_bytes[16],
        block_bytes[17],
        block_bytes[18],
        block_bytes[19],
    ]) as usize;
    let row_count = u32::from_le_bytes([
        block_bytes[20],
        block_bytes[21],
        block_bytes[22],
        block_bytes[23],
    ]) as usize;
    if used > BODY || row_count == 0 {
        return Err(DecodeError("invalid leaf block"));
    }
    let body = &block_bytes[64..64 + used];
    let restart_bytes = restarts
        .checked_mul(2)
        .ok_or(DecodeError("restart table overflow"))?;
    if restart_bytes > body.len() {
        return Err(DecodeError("restart table exceeds body"));
    }
    let rows_end = body.len() - restart_bytes;
    let mut r = Reader::new(&body[..rows_end]);
    let mut out = Vec::with_capacity(row_count.min(1024));
    let mut prev_key: Vec<u8> = Vec::new();

    for i in 0..row_count {
        let b = r.u8()?;
        let same = if (b >> 4) < 15 {
            usize::from(b >> 4)
        } else {
            15usize
                .checked_add(r.varint_usize()?)
                .ok_or(DecodeError("same overflow"))?
        };
        let rest = if (b & 15) < 15 {
            usize::from(b & 15)
        } else {
            15usize
                .checked_add(r.varint_usize()?)
                .ok_or(DecodeError("rest overflow"))?
        };
        if same > prev_key.len() || same + rest > MAX_KEY {
            return Err(DecodeError("bad key prefix"));
        }
        let suffix = r.take(rest)?;
        let mut key = Vec::with_capacity(same + rest);
        key.extend_from_slice(&prev_key[..same]);
        key.extend_from_slice(suffix);

        let expected_same = if i % RESTART_INTERVAL == 0 {
            0
        } else {
            shared_prefix(&prev_key, &key)
        };
        if same != expected_same || prev_key >= key {
            return Err(DecodeError("keys out of order or non-minimal prefix"));
        }
        let val = read_leaf_value(&mut r, table_flags)?;
        out.push((key.clone(), val));
        prev_key = key;
    }
    Ok(out)
}
