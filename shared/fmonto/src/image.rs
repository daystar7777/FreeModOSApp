//! Image verification (§6.5), Table of Contents decoding (§6.4), overflow reassembly (§6.3),
//! `still_lost` calculation (§9.1), and §10 upper-bound room estimation.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::cache::{read_leaf_value, LeafValueRef};
use crate::cipher::{Cipher, NoCipher};
use crate::delta::{LeafEntry, ParsedToc, TocTable};
use crate::error::{ImageLostItem, LostItem, OwnedOp, RecoveredTxn};
use crate::format::{
    pack_block_into_with_cipher, parse_block_with_cipher, shared_prefix, toc_crc, BuildId, Header,
    BLOCK, BLOCK_LEAF, BLOCK_OVERFLOW, BLOCK_TOC, BODY, MAX_INLINE, MAX_KEY, RESTART_INTERVAL,
    TABLE_HAS_VALUES,
};
use crate::varint::Reader;

/// Compact bitset tracking which block numbers `[0..image_blocks)` have already been claimed.
/// Enforces §6.5: every block is used at most once and lies inside `0..image_blocks`.
#[derive(Clone, Debug)]
pub struct BlockBitSet {
    limit: u32,
    words: Vec<u64>,
}

impl BlockBitSet {
    pub fn new(limit: u32) -> Self {
        // Avoid allocating huge bitmaps for malicious headers claiming millions of blocks when
        // the file itself cannot hold them; callers clamp `limit` or use sparse fallback.
        let word_count = (limit as usize).div_ceil(64);
        Self {
            limit,
            words: vec![0u64; word_count],
        }
    }

    pub fn take(&mut self, number: u32) -> Result<u32, String> {
        if number >= self.limit {
            return Err(format!("block {number} lies outside of the image"));
        }
        let idx = (number as usize) / 64;
        let bit = 1u64 << (number % 64);
        if (self.words[idx] & bit) != 0 {
            return Err(format!("block {number} is used twice"));
        }
        self.words[idx] |= bit;
        Ok(number)
    }

    pub fn is_used(&self, number: u32) -> bool {
        if number >= self.limit {
            return false;
        }
        (self.words[(number as usize) / 64] & (1u64 << (number % 64))) != 0
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }
}

/// Result of verifying an entire image (`FORMAT.ko.md` §6.5).
#[derive(Clone, Debug)]
pub struct VerifiedImage {
    /// `None` when the Table of Contents itself cannot be read.
    pub toc: Option<ParsedToc>,
    /// Empty when the image is completely intact.
    pub why: String,
    pub(crate) lost: Vec<ImageLostItem>,
    pub used: BlockBitSet,
    /// Per-leaf bad overflow keys `(table, key)` for damage materialization.
    pub bad_rows: BTreeSet<(u32, Vec<u8>)>,
    /// Bad leaf blocks `(table, block_no)` for damage materialization.
    pub bad_leaves: BTreeSet<(u32, u32)>,
}

/// Header fields describing a newly built image (`FORMAT.ko.md` §4, §6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageFields {
    pub image_blocks: u32,
    pub toc_block: u32,
    pub toc_bytes: u32,
    pub toc_crc: u32,
    pub rows: u64,
}

/// Builds the 1-block empty image on the heap with optional AEAD encryption (§11).
pub fn build_empty_image_with_cipher<C: Cipher>(h: &Header, cipher: &C) -> (alloc::boxed::Box<[u8; BLOCK]>, ImageFields, ParsedToc) {
    let toc = [0u8; 1];
    let mut blk = crate::env::alloc_block_buf();
    let _ = pack_block_into_with_cipher(h, BLOCK_TOC, 0, 0, &toc, 0, 0, &mut blk, cipher);
    let tcrc = toc_crc(h, &blk[64..65]);
    (blk, ImageFields { image_blocks: 1, toc_block: 0, toc_bytes: 1, toc_crc: tcrc, rows: 0 }, ParsedToc::empty())
}

pub fn build_empty_image(h: &Header) -> (alloc::boxed::Box<[u8; BLOCK]>, ImageFields, ParsedToc) {
    build_empty_image_with_cipher(h, &NoCipher)
}

struct BlockSink<'a, E, C: Cipher> {
    h: &'a Header,
    cipher: &'a C,
    emit: E,
    next_block: u32,
    skipped_bad: u32,
    max_bad_skips: u32,
    written: Vec<(u32, u32, u64)>,
    blk_buf: alloc::boxed::Box<[u8; BLOCK]>,
}

impl<'a, E, C: Cipher> BlockSink<'a, E, C> {
    fn write_one<F>(&mut self, kind: u8, table: u32, body: &[u8], rows: u32, restarts: u16) -> Result<u32, F>
    where E: FnMut(u32, &[u8; BLOCK]) -> Result<bool, F> {
        loop {
            let bno = self.next_block;
            let _ = pack_block_into_with_cipher(self.h, kind, bno, table, body, rows, restarts, &mut self.blk_buf, self.cipher);
            if (self.emit)(bno, &self.blk_buf)? {
                let stored_crc = u32::from_le_bytes([self.blk_buf[28], self.blk_buf[29], self.blk_buf[30], self.blk_buf[31]]);
                self.written.push((bno, stored_crc, self.h.sum(&self.blk_buf[32..])));
                self.next_block = bno.saturating_add(1);
                return Ok(bno);
            }
            self.next_block = bno.saturating_add(1);
            self.skipped_bad = self.skipped_bad.saturating_add(1);
            if self.skipped_bad > self.max_bad_skips {
                let bno2 = self.next_block;
                let _ = pack_block_into_with_cipher(self.h, kind, bno2, table, body, rows, restarts, &mut self.blk_buf, self.cipher);
                let _ = (self.emit)(bno2, &self.blk_buf)?;
                let stored_crc = u32::from_le_bytes([self.blk_buf[28], self.blk_buf[29], self.blk_buf[30], self.blk_buf[31]]);
                self.written.push((bno2, stored_crc, self.h.sum(&self.blk_buf[32..])));
                self.next_block = bno2.saturating_add(1);
                return Ok(bno2);
            }
        }
    }

    fn write_contiguous<F>(&mut self, kind: u8, table: u32, payload: &[u8], collect_ct: bool) -> Result<(u32, Vec<u8>), F>
    where E: FnMut(u32, &[u8; BLOCK]) -> Result<bool, F> {
        let piece_count = payload.len().div_ceil(BODY).max(1);
        loop {
            let (chain_start, saved_len, mut failed) = (self.next_block, self.written.len(), false);
            let mut ct_out = if collect_ct { Vec::with_capacity(payload.len()) } else { Vec::new() };
            for piece_idx in 0..piece_count {
                let lo = piece_idx * BODY;
                let hi = (lo + BODY).min(payload.len());
                let bno = self.next_block;
                let _ = pack_block_into_with_cipher(self.h, kind, bno, table, &payload[lo..hi], 0, 0, &mut self.blk_buf, self.cipher);
                if (self.emit)(bno, &self.blk_buf)? {
                    let stored_crc = u32::from_le_bytes([self.blk_buf[28], self.blk_buf[29], self.blk_buf[30], self.blk_buf[31]]);
                    self.written.push((bno, stored_crc, self.h.sum(&self.blk_buf[32..])));
                    if collect_ct { ct_out.extend_from_slice(&self.blk_buf[64..64 + (hi - lo)]); }
                    self.next_block = bno.saturating_add(1);
                } else {
                    self.written.truncate(saved_len);
                    self.next_block = bno.saturating_add(1);
                    self.skipped_bad = self.skipped_bad.saturating_add(1);
                    failed = true;
                    break;
                }
            }
            if !failed { return Ok((chain_start, ct_out)); }
            if self.skipped_bad > self.max_bad_skips {
                let bno = self.next_block;
                let _ = pack_block_into_with_cipher(self.h, kind, bno, table, &payload[..payload.len().min(BODY)], 0, 0, &mut self.blk_buf, self.cipher);
                let _ = (self.emit)(bno, &self.blk_buf)?;
            }
        }
    }
}

/// Optional callback result for Stage 6 incremental unmodified-table block reuse (`FORMAT.ko.md` §13).
pub struct ReusedLeaf { pub first_key: Vec<u8>, pub rows: u32, pub restarts: u16, pub body: Vec<u8> }

/// Streaming image builder (§6.1–§6.4, §11 AEAD, §13 incremental table block reuse).
#[allow(clippy::too_many_arguments)]
pub fn build_image_streaming_with_cipher<S, R, E, C, F>(
    h: &Header, table_metas: &[(u32, u8, String)], cipher: &C,
    mut reuse_table: R, mut stream_table: S, emit_block: E, max_bad_skips: u32,
) -> Result<(ImageFields, ParsedToc, Vec<(u32, u32, u64)>, u32, u64), F>
where
    C: Cipher,
    R: FnMut(u32) -> Result<Option<(u64, Vec<ReusedLeaf>)>, F>,
    S: FnMut(u32, &mut dyn FnMut(&[u8], &[u8]) -> Result<(), F>) -> Result<(), F>,
    E: FnMut(u32, &[u8; BLOCK]) -> Result<bool, F>,
{
    let mut sink = BlockSink { h, cipher, emit: emit_block, next_block: 0, skipped_bad: 0, max_bad_skips, written: Vec::new(), blk_buf: crate::env::alloc_block_buf() };
    let mut toc_buf: Vec<u8> = Vec::new();
    crate::varint::encode_varint(table_metas.len() as u64, &mut toc_buf);
    let (mut toc_tables, mut total_rows, mut reused_blocks) = (BTreeMap::new(), 0u64, 0u64);

    for (table_id, flags, name) in table_metas {
        let (table_id, flags) = (*table_id, *flags);
        let (mut leaves, mut table_rows): (Vec<LeafEntry>, u64) = (Vec::new(), 0);
        if let Some((rc, rleaves)) = reuse_table(table_id)? {
            table_rows = rc;
            for rl in rleaves {
                let bno = sink.write_one(BLOCK_LEAF, table_id, &rl.body, rl.rows, rl.restarts)?;
                leaves.push(LeafEntry { block_no: bno, first_key: rl.first_key });
                reused_blocks += 1;
            }
        } else {
            let (mut body, mut restarts, mut count, mut before, mut first_key, mut row_scratch) =
                (Vec::with_capacity(BODY), Vec::<u16>::new(), 0u32, Vec::<u8>::new(), Vec::<u8>::new(), Vec::with_capacity(256));
            let finish_leaf = |body: &mut Vec<u8>, restarts: &mut Vec<u16>, count: &mut u32, before: &mut Vec<u8>, first_key: &mut Vec<u8>, leaves: &mut Vec<LeafEntry>, sink: &mut BlockSink<'_, E, C>| -> Result<(), F> {
                if *count > 0 {
                    for &r in restarts.iter() { body.extend_from_slice(&r.to_le_bytes()); }
                    let bno = sink.write_one(BLOCK_LEAF, table_id, body, *count, restarts.len() as u16)?;
                    leaves.push(LeafEntry { block_no: bno, first_key: core::mem::take(first_key) });
                }
                body.clear(); restarts.clear(); *count = 0; before.clear();
                Ok(())
            };
            stream_table(table_id, &mut |key: &[u8], val: &[u8]| -> Result<(), F> {
                let opt_val = ((flags & TABLE_HAS_VALUES) != 0).then_some(val);
                let overflow_at = match opt_val {
                    Some(v) if v.len() > MAX_INLINE => Some(sink.write_contiguous(BLOCK_OVERFLOW, table_id, v, false)?.0),
                    _ => None,
                };
                for _ in 0..2 {
                    let is_restart = (count as usize) % RESTART_INTERVAL == 0;
                    row_scratch.clear();
                    crate::format::pack_row_into(if is_restart { &[] } else { &before }, key, opt_val, overflow_at, &mut row_scratch);
                    if body.len() + row_scratch.len() + 2 * (restarts.len() + usize::from(is_restart)) <= BODY { break; }
                    finish_leaf(&mut body, &mut restarts, &mut count, &mut before, &mut first_key, &mut leaves, &mut sink)?;
                }
                if (count as usize) % RESTART_INTERVAL == 0 { restarts.push(body.len() as u16); }
                if count == 0 { first_key.clear(); first_key.extend_from_slice(key); }
                body.extend_from_slice(&row_scratch);
                count += 1; table_rows += 1;
                before.clear(); before.extend_from_slice(key);
                Ok(())
            })?;
            finish_leaf(&mut body, &mut restarts, &mut count, &mut before, &mut first_key, &mut leaves, &mut sink)?;
        }

        total_rows += table_rows;
        let nb = name.as_bytes();
        crate::varint::encode_varint(u64::from(table_id), &mut toc_buf);
        toc_buf.push(flags);
        crate::varint::encode_varint(nb.len() as u64, &mut toc_buf);
        toc_buf.extend_from_slice(nb);
        crate::varint::encode_varint(table_rows, &mut toc_buf);
        crate::varint::encode_varint(leaves.len() as u64, &mut toc_buf);
        let mut last_k: &[u8] = &[];
        for leaf in &leaves {
            let same = shared_prefix(last_k, &leaf.first_key);
            crate::varint::encode_varint(u64::from(leaf.block_no), &mut toc_buf);
            crate::varint::encode_varint(same as u64, &mut toc_buf);
            crate::varint::encode_varint((leaf.first_key.len() - same) as u64, &mut toc_buf);
            toc_buf.extend_from_slice(&leaf.first_key[same..]);
            last_k = &leaf.first_key;
        }
        toc_tables.insert(table_id, TocTable { id: table_id, flags, name: name.clone(), row_count: table_rows, leaves });
    }

    let (toc_start, toc_ct) = sink.write_contiguous(BLOCK_TOC, 0, &toc_buf, true)?;
    let fields = ImageFields { image_blocks: sink.next_block, toc_block: toc_start, toc_bytes: toc_buf.len() as u32, toc_crc: toc_crc(h, &toc_ct), rows: total_rows };
    let parsed_toc = ParsedToc { build: Some(BuildId { session: h.session, session_nonce: h.session_nonce }), tables: toc_tables };
    Ok((fields, parsed_toc, sink.written, sink.skipped_bad, reused_blocks))
}

pub fn build_image_streaming<S, E, F>(
    h: &Header, table_metas: &[(u32, u8, String)], stream_table: S, emit_block: E, max_bad_skips: u32,
) -> Result<(ImageFields, ParsedToc, Vec<(u32, u32, u64)>, u32), F>
where S: FnMut(u32, &mut dyn FnMut(&[u8], &[u8]) -> Result<(), F>) -> Result<(), F>, E: FnMut(u32, &[u8; BLOCK]) -> Result<bool, F> {
    let (f, t, w, s, _) = build_image_streaming_with_cipher(h, table_metas, &NoCipher, |_| Ok(None), stream_table, emit_block, max_bad_skips)?;
    Ok((f, t, w, s))
}

impl VerifiedImage {
    pub fn is_ok(&self) -> bool {
        self.why.is_empty() && self.toc.is_some()
    }
}

/// Reads contiguous multi-block payload (`TOC` or `OVERFLOW`) verifying checksum + AEAD (§11).
#[allow(clippy::too_many_arguments)]
pub fn read_pieces_with_cipher<F, G, C: Cipher>(
    h: &Header, read_block: &mut F, on_good: &mut G, kind: u8, first: u32, size: usize, table: u32,
    mut build: Option<BuildId>, used: &mut BlockBitSet, cipher: &C, collect_ct: bool,
) -> Result<(Vec<u8>, Vec<u8>, BuildId), String>
where F: FnMut(u32) -> Vec<u8>, G: FnMut(u32, &[u8]) {
    if size == 0 { return Err(String::from("zero-length piece chain")); }
    let count_u32 = u32::try_from(size.div_ceil(BODY)).map_err(|_| String::from("piece count overflow"))?;
    let end_block = first.checked_add(count_u32).ok_or_else(|| String::from("block number overflow"))?;
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| String::from("out of memory reading pieces"))?;
    let mut ct_out = if collect_ct { Vec::with_capacity(size) } else { Vec::new() };
    for number in first..end_block {
        used.take(number)?;
        let mut raw = read_block(number);
        let expected_len = BODY.min(size - out.len());
        if collect_ct && raw.len() == BLOCK { ct_out.extend_from_slice(&raw[64..64 + expected_len]); }
        let head = parse_block_with_cipher(h, &mut raw, kind, number, table, build, cipher)
            .map_err(|e| format!("block {number} is bad: {}", e.0))?;
        build = Some(head.build);
        if (head.used as usize) != expected_len { return Err(format!("block {number} holds a piece of the wrong length")); }
        on_good(number, &raw);
        out.extend_from_slice(&raw[64..64 + expected_len]);
    }
    let final_build = build.ok_or_else(|| String::from("empty piece chain"))?;
    Ok((out, ct_out, final_build))
}

/// Reads and validates the Table of Contents (`FORMAT.ko.md` §6.4, §11), claiming all ToC and Leaf blocks.
pub fn read_toc_with_cipher<F, G, C: Cipher>(
    h: &Header, read_block: &mut F, on_good: &mut G, used: &mut BlockBitSet, cipher: &C,
) -> Result<(BuildId, ParsedToc), String>
where F: FnMut(u32) -> Vec<u8>, G: FnMut(u32, &[u8]) {
    if h.toc_bytes == 0 { return Err(String::from("table of contents is empty")); }
    let (toc_bytes, toc_ct, build) = read_pieces_with_cipher(
        h, read_block, on_good, BLOCK_TOC, h.toc_block, h.toc_bytes as usize, 0, None, used, cipher, true,
    )?;
    if toc_bytes.is_empty() || toc_crc(h, &toc_ct) != h.toc_crc {
        return Err(String::from("table of contents does not match the header"));
    }

    let mut r = Reader::new(&toc_bytes);
    let table_count = r.varint_usize().map_err(|e| String::from(e.0))?;
    let mut tables = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut prev_id: u32 = 0;

    for _ in 0..table_count {
        let n_u64 = r.varint().map_err(|e| String::from(e.0))?;
        let n = u32::try_from(n_u64).map_err(|_| String::from("table id overflow"))?;
        let flags = r.u8().map_err(|e| String::from(e.0))?;
        let name_bytes = r.bytes().map_err(|e| String::from(e.0))?;
        let row_count = r.varint().map_err(|e| String::from(e.0))?;
        let leaf_count = r.varint_usize().map_err(|e| String::from(e.0))?;

        if !(prev_id < n && n <= 65535)
            || (flags & !TABLE_HAS_VALUES) != 0
            || !(1..=64).contains(&name_bytes.len())
            || names.contains(name_bytes)
            || (row_count != 0) != (leaf_count != 0)
        {
            return Err(format!("table {n} is described wrongly"));
        }
        let name = core::str::from_utf8(name_bytes)
            .map_err(|_| String::from("table name is not valid utf-8"))?;
        names.insert(name_bytes.to_vec());
        prev_id = n;

        let mut leaves = Vec::new();
        leaves
            .try_reserve_exact(leaf_count.min(4096))
            .map_err(|_| String::from("oom allocating leaves"))?;
        let mut prev_key: Vec<u8> = Vec::new();
        for _ in 0..leaf_count {
            let at_u64 = r.varint().map_err(|e| String::from(e.0))?;
            let at = u32::try_from(at_u64).map_err(|_| String::from("leaf block overflow"))?;
            used.take(at)?;
            let same = r.varint_usize().map_err(|e| String::from(e.0))?;
            let suffix = r.bytes().map_err(|e| String::from(e.0))?;
            if same > prev_key.len() || same.saturating_add(suffix.len()) > MAX_KEY {
                return Err(format!("the first keys of table {n} are out of order"));
            }
            let mut key = Vec::with_capacity(same + suffix.len());
            key.extend_from_slice(&prev_key[..same]);
            key.extend_from_slice(suffix);
            if prev_key >= key || same != shared_prefix(&prev_key, &key) {
                return Err(format!("the first keys of table {n} are out of order"));
            }
            leaves.push(LeafEntry {
                block_no: at,
                first_key: key.clone(),
            });
            prev_key = key;
        }

        tables.insert(
            n,
            TocTable {
                id: n,
                flags,
                name: String::from(name),
                row_count,
                leaves,
            },
        );
    }

    if !r.is_empty() {
        return Err(String::from("bytes behind table of contents end"));
    }
    Ok((
        build,
        ParsedToc {
            build: Some(build),
            tables,
        },
    ))
}

/// Verifies a single leaf block and all of its overflow chains without retaining row payloads in RAM.
/// Returns `(good_row_count, bad_overflow_keys)` on intact leaf structure, or `Err` if the entire
/// leaf block is unreadable/corrupt.
#[allow(clippy::too_many_arguments)]
pub fn verify_leaf_with_cipher<F, G, C: Cipher>(
    h: &Header, read_block: &mut F, on_good: &mut G, block_no: u32, table: u32, flags: u8,
    build: BuildId, used: &mut BlockBitSet, expected_first: &[u8], expected_end: Option<&[u8]>, cipher: &C,
) -> Result<(u64, Vec<(Vec<u8>, String)>), String>
where F: FnMut(u32) -> Vec<u8>, G: FnMut(u32, &[u8]) {
    let mut raw = read_block(block_no);
    let head = parse_block_with_cipher(h, &mut raw, BLOCK_LEAF, block_no, table, Some(build), cipher)
        .map_err(|e| format!("block {block_no} is bad: {}", e.0))?;
    let body = &raw[64..64 + (head.used as usize)];
    let count = head.rows as usize;
    let restarts = head.restarts as usize;
    let restart_bytes = restarts
        .checked_mul(2)
        .ok_or_else(|| String::from("restart table overflow"))?;
    if count == 0 || restart_bytes > body.len() {
        return Err(String::from(
            "no rows, or a restart list that is longer than the block",
        ));
    }
    let rows_end = body.len() - restart_bytes;
    let mut r = Reader::new(&body[..rows_end]);
    let mut starts: Vec<u16> = Vec::with_capacity(restarts.min(1024));
    let mut prev_key: Vec<u8> = Vec::new();
    let mut first_key: Option<Vec<u8>> = None;
    let mut good_rows: u64 = 0;
    let mut bad: Vec<(Vec<u8>, String)> = Vec::new();

    for i in 0..count {
        if i % RESTART_INTERVAL == 0 {
            let pos_u16 =
                u16::try_from(r.pos()).map_err(|_| String::from("restart offset exceeds u16"))?;
            starts.push(pos_u16);
        }
        let b = r.u8().map_err(|e| String::from(e.0))?;
        let same = if (b >> 4) < 15 {
            usize::from(b >> 4)
        } else {
            15usize
                .checked_add(r.varint_usize().map_err(|e| String::from(e.0))?)
                .ok_or_else(|| String::from("prefix length overflow"))?
        };
        let rest = if (b & 15) < 15 {
            usize::from(b & 15)
        } else {
            15usize
                .checked_add(r.varint_usize().map_err(|e| String::from(e.0))?)
                .ok_or_else(|| String::from("rest length overflow"))?
        };
        if same > prev_key.len() || same.saturating_add(rest) > MAX_KEY {
            return Err(String::from("keys out of order or too long"));
        }
        let suffix = r.take(rest).map_err(|e| String::from(e.0))?;
        let mut key = Vec::with_capacity(same + rest);
        key.extend_from_slice(&prev_key[..same]);
        key.extend_from_slice(suffix);

        let expected_same = if i % RESTART_INTERVAL == 0 {
            0
        } else {
            shared_prefix(&prev_key, &key)
        };
        if same != expected_same || prev_key >= key {
            return Err(String::from(
                "keys out of order, or not shortened as they should be",
            ));
        }
        if first_key.is_none() {
            first_key = Some(key.clone());
        }

        let val_ref = read_leaf_value(&mut r, flags).map_err(|e| String::from(e.0))?;
        match val_ref {
            LeafValueRef::Inline(_) => {
                good_rows += 1;
            }
            LeafValueRef::Overflow { size, first_block } => {
                match read_pieces_with_cipher(h, read_block, on_good, BLOCK_OVERFLOW, first_block, size, table, Some(build), used, cipher, false) {
                    Ok(_) => good_rows += 1,
                    Err(e) => bad.push((key.clone(), e)),
                }
            }
        }
        prev_key = key;
    }

    if r.pos() != rows_end || starts.len() != restarts {
        return Err(String::from("rows and restart list do not match"));
    }
    let stored_restarts = &body[rows_end..];
    for (idx, &want) in starts.iter().enumerate() {
        let got = u16::from_le_bytes([stored_restarts[idx * 2], stored_restarts[idx * 2 + 1]]);
        if got != want {
            return Err(String::from("rows and restart list do not match"));
        }
    }
    if first_key.as_deref() != Some(expected_first) {
        return Err(String::from("other keys than the table of contents says"));
    }
    if let Some(end) = expected_end {
        if prev_key.as_slice() >= end {
            return Err(String::from("other keys than the table of contents says"));
        }
    }
    on_good(block_no, &raw);
    Ok((good_rows, bad))
}

pub fn verify_image<F>(h: &Header, file_len: u64, read_block: F) -> VerifiedImage where F: FnMut(u32) -> Vec<u8> {
    verify_image_with_cipher(h, file_len, read_block, |_, _| {}, &NoCipher)
}

/// Verifies an entire image streaming block-by-block with optional AEAD (`FORMAT.ko.md` §6.5, §11).
pub fn verify_image_with_cipher<F, G, C: Cipher>(
    h: &Header, file_len: u64, mut read_block: F, mut on_good: G, cipher: &C,
) -> VerifiedImage
where F: FnMut(u32) -> Vec<u8>, G: FnMut(u32, &[u8]) {
    let max_possible = file_len
        .saturating_sub(crate::format::LOG_AT + u64::from(h.log_bytes))
        / (BLOCK as u64);
    let effective_limit = h.image_blocks.min(u32::try_from(max_possible).unwrap_or(u32::MAX));

    if h.base == 0 {
        let mut used = BlockBitSet::new(effective_limit.max(
            h.toc_block.saturating_add((h.toc_bytes as usize).div_ceil(BODY) as u32),
        ));
        for b in h.toc_block..h.toc_block.saturating_add((h.toc_bytes as usize).div_ceil(BODY) as u32) {
            let _ = used.take(b);
        }
        return VerifiedImage {
            toc: Some(ParsedToc::empty()), why: String::new(), lost: Vec::new(), used,
            bad_rows: BTreeSet::new(), bad_leaves: BTreeSet::new(),
        };
    }

    let mut used = BlockBitSet::new(effective_limit);
    let (build, toc) = match read_toc_with_cipher(h, &mut read_block, &mut on_good, &mut used, cipher) {
        Ok(ok) => ok,
        Err(e) => return VerifiedImage {
            toc: None, why: format!("table of contents: {e}"), lost: Vec::new(), used,
            bad_rows: BTreeSet::new(), bad_leaves: BTreeSet::new(),
        },
    };

    let mut why = String::new();
    let mut lost: Vec<ImageLostItem> = Vec::new();
    let mut bad_rows = BTreeSet::new();
    let mut bad_leaves = BTreeSet::new();
    let mut total_declared_rows: u64 = 0;

    for (&table_id, t) in &toc.tables {
        total_declared_rows = total_declared_rows.saturating_add(t.row_count);
        let mut good_rows: u64 = 0;
        let mut whole = true;

        for (idx, leaf) in t.leaves.iter().enumerate() {
            let end = t.leaf_end_key(idx);
            match verify_leaf_with_cipher(
                h, &mut read_block, &mut on_good, leaf.block_no, table_id, t.flags, build,
                &mut used, &leaf.first_key, end, cipher,
            ) {
                Ok((rows_in_leaf, bad_ovf)) => {
                    good_rows = good_rows.saturating_add(rows_in_leaf);
                    if !bad_ovf.is_empty() {
                        whole = false;
                        if why.is_empty() {
                            why = format!(
                                "table {table_id}, block {}: {}",
                                leaf.block_no, bad_ovf[0].1
                            );
                        }
                        for (k, _) in bad_ovf {
                            bad_rows.insert((table_id, k.clone()));
                            lost.push(ImageLostItem {
                                table: table_id,
                                key: k,
                                leaf: false,
                                end_key: None,
                            });
                        }
                    }
                }
                Err(e) => {
                    whole = false;
                    if why.is_empty() {
                        why = format!("table {table_id}, block {}: {e}", leaf.block_no);
                    }
                    bad_leaves.insert((table_id, leaf.block_no));
                    lost.push(ImageLostItem {
                        table: table_id,
                        key: leaf.first_key.clone(),
                        leaf: true,
                        end_key: end.map(|s| s.to_vec()),
                    });
                }
            }
        }

        if whole && good_rows != t.row_count && why.is_empty() {
            why = format!(
                "table {table_id} has {good_rows} rows, not {}",
                t.row_count
            );
        }
    }

    if total_declared_rows != h.rows && why.is_empty() {
        why = String::from("the header has another number of rows");
    }

    VerifiedImage {
        toc: Some(toc),
        why,
        lost,
        used,
        bad_rows,
        bad_leaves,
    }
}

/// Filters `ImageLostItem` by commits in the same file's log (`FORMAT.ko.md` §9.1).
pub(crate) fn still_lost(lost: &[ImageLostItem], commits: &[RecoveredTxn]) -> Vec<LostItem> {
    let mut keep: Vec<&ImageLostItem> = lost.iter().collect();
    for txn in commits {
        for op in &txn.ops {
            keep.retain(|item| !op_replaces_lost(op, item));
        }
    }
    keep.into_iter()
        .map(|item| LostItem {
            table: item.table,
            key: item.key.clone(),
            leaf: item.leaf,
        })
        .collect()
}

fn op_replaces_lost(op: &OwnedOp, item: &ImageLostItem) -> bool {
    match op {
        OwnedOp::Create { .. } => false,
        OwnedOp::Drop { table } => *table == item.table,
        OwnedOp::Put { table, key, .. } | OwnedOp::Del { table, key } => {
            *table == item.table && !item.leaf && key.as_slice() == item.key.as_slice()
        }
        OwnedOp::DelRange { table, start, end } | OwnedOp::Purge { table, start, end } => {
            if *table != item.table {
                return false;
            }
            if start.as_slice() > item.key.as_slice() {
                return false;
            }
            if end.is_empty() {
                return true;
            }
            if item.leaf {
                item.end_key
                    .as_deref()
                    .is_some_and(|e| e <= end.as_slice())
            } else {
                item.key.as_slice() < end.as_slice()
            }
        }
    }
}

/// Reads an overflow value chain from verified/decrypted block buffers (for runtime `get`/`scan`).
pub fn read_overflow_value<F>(
    h: &Header, build: BuildId, table: u32, first_block: u32, size: usize, mut read_block: F,
) -> Result<Vec<u8>, String>
where F: FnMut(u32) -> Result<Vec<u8>, String> {
    if size == 0 { return Ok(Vec::new()); }
    let count_u32 = u32::try_from(size.div_ceil(BODY)).map_err(|_| String::from("overflow count"))?;
    let end_block = first_block.checked_add(count_u32).ok_or_else(|| String::from("overflow block id wrap"))?;
    if end_block > h.image_blocks { return Err(String::from("overflow block outside image")); }
    let mut out = Vec::with_capacity(size);
    for b in first_block..end_block {
        let raw = read_block(b)?;
        let head = crate::format::parse_block_head_unchecked(&raw, BLOCK_OVERFLOW, b, table, Some(build))
            .map_err(|e| format!("overflow block {b}: {}", e.0))?;
        let need = BODY.min(size - out.len());
        if (head.used as usize) != need { return Err(format!("overflow block {b} length mismatch")); }
        out.extend_from_slice(&raw[64..64 + need]);
    }
    Ok(out)
}

/// Conservative upper bound on the number of 16 KiB blocks needed to build an image (`FORMAT.ko.md` §10).
/// Matches `reference.py:image_bound` exactly for a given table row set.
pub fn image_bound_from_stats(per_table: &[(usize, usize, usize)]) -> u32 {
    // Each entry: `(total_row_bytes, max_single_row_bytes, overflow_blocks)`.
    let mut blocks: usize = 0;
    let mut toc: usize = 0;
    for &(size, most, ovf) in per_table {
        blocks = blocks.saturating_add(ovf);
        let leaves = if size > 0 {
            let denom = BODY.saturating_sub(most).max(1);
            size / denom + 1
        } else {
            0
        };
        blocks = blocks.saturating_add(leaves);
        toc = toc.saturating_add(90 + leaves.saturating_mul(1034));
    }
    let total = blocks.saturating_add(toc / BODY + 1);
    u32::try_from(total).unwrap_or(u32::MAX)
}

/// Computes `(row_bytes, overflow_blocks)` for one row according to §10.
#[inline]
pub fn row_bound_contrib(key_len: usize, val_len: usize) -> (usize, usize) {
    let long = val_len > MAX_INLINE;
    let row = key_len + 14 + if long { 0 } else { val_len };
    let ovf = if long { val_len.div_ceil(BODY) } else { 0 };
    (row, ovf)
}
