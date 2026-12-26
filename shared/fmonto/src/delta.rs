//! In-memory schema state and `LogDelta` mutation overlay (`FORMAT.ko.md` §5.3, §6.4).
//!
//! Instead of materializing the entire active image into RAM like `reference.py`, `OverlayState`
//! keeps only:
//! - The compact Table of Contents directory (`ParsedToc`, ~50 KiB for an 850-leaf OS code graph),
//! - Active table descriptors (`BTreeMap<u32, TableOverlay>`), and
//! - Log mutations applied since `active.base` (bounded by `MAX_LOG = 8 MiB`).
//!
//! Point lookups and range scans merge `TableOverlay` with the 16 KiB `BlockCache` in `O(log N)`.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Error, Op, OwnedOp, TableInfo};
use crate::format::{BuildId, MAX_KEY, MAX_VALUE, TABLE_HAS_VALUES};

/// One leaf block entry decoded from the Table of Contents (`FORMAT.ko.md` §6.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeafEntry {
    pub block_no: u32,
    pub first_key: Vec<u8>,
}

/// One table entry decoded from the Table of Contents (`FORMAT.ko.md` §6.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocTable {
    pub id: u32,
    pub flags: u8,
    pub name: String,
    pub row_count: u64,
    pub leaves: Vec<LeafEntry>,
}

impl TocTable {
    /// Finds the index of the leaf that could contain `key` (the last leaf with `first_key <= key`).
    pub fn leaf_for_key(&self, key: &[u8]) -> Option<usize> {
        if self.leaves.is_empty() {
            return None;
        }
        let pos = self
            .leaves
            .partition_point(|e| e.first_key.as_slice() <= key);
        if pos == 0 {
            None
        } else {
            Some(pos - 1)
        }
    }

    /// Returns the exclusive upper key bound (`end`) for leaf `idx`, if a next leaf exists.
    pub fn leaf_end_key(&self, idx: usize) -> Option<&[u8]> {
        self.leaves.get(idx + 1).map(|e| e.first_key.as_slice())
    }
}

/// Parsed and CRC-verified Table of Contents of an image.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedToc {
    pub build: Option<BuildId>,
    pub tables: BTreeMap<u32, TocTable>,
}

impl ParsedToc {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn total_rows(&self) -> u64 {
        self.tables.values().map(|t| t.row_count).sum()
    }
}

/// Result of consulting `TableOverlay` before falling through to the base image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaLookup<'a> {
    /// Key is definitely present with this value (written in log overlay).
    Present(&'a [u8]),
    /// Key is definitely absent (deleted/range-deleted in log, or table has no base image).
    Deleted,
    /// Overlay has no decision for this key; consult base image leaf block.
    Fallthrough,
}

/// Per-table mutations accumulated in the log on top of the active base image.
#[derive(Clone, Debug)]
pub struct TableOverlay {
    pub id: u32,
    pub flags: u8,
    pub name: String,
    /// `true` when this table was created (or dropped & recreated) after the base image,
    /// so any rows in the base image with the same table id must be ignored.
    pub base_dropped: bool,
    pub next_seq: u64,
    /// Key -> `(op_seq, Some(value))` for `PUT`, or `(op_seq, None)` for `DEL`.
    pub point_ops: BTreeMap<Vec<u8>, (u64, Option<Vec<u8>>)>,
    /// `(start, end, op_seq)` for `DEL_RANGE` and `PURGE`. Empty `end` means unbounded upper bound.
    pub del_ranges: Vec<(Vec<u8>, Vec<u8>, u64)>,
}

impl TableOverlay {
    pub fn from_base(id: u32, flags: u8, name: String) -> Self {
        Self {
            id,
            flags,
            name,
            base_dropped: false,
            next_seq: 1,
            point_ops: BTreeMap::new(),
            del_ranges: Vec::new(),
        }
    }

    pub fn new_created(id: u32, flags: u8, name: String) -> Self {
        Self {
            id,
            flags,
            name,
            base_dropped: true,
            next_seq: 1,
            point_ops: BTreeMap::new(),
            del_ranges: Vec::new(),
        }
    }

    #[inline]
    fn alloc_seq(&mut self) -> u64 {
        let s = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        s
    }

    /// Maximum `del_ranges` sequence number covering `key`, or `0` if none covers `key`.
    #[inline]
    pub fn max_del_range_seq(&self, key: &[u8]) -> u64 {
        let mut best = 0u64;
        for (start, end, seq) in &self.del_ranges {
            if *seq > best
                && start.as_slice() <= key
                && (end.is_empty() || key < end.as_slice())
            {
                best = *seq;
            }
        }
        best
    }

    /// Looks up `key` in the overlay alone.
    pub fn lookup(&self, key: &[u8]) -> DeltaLookup<'_> {
        let r_seq = self.max_del_range_seq(key);
        if let Some((p_seq, val)) = self.point_ops.get(key) {
            if *p_seq > r_seq {
                return match val {
                    Some(v) => DeltaLookup::Present(v.as_slice()),
                    None => DeltaLookup::Deleted,
                };
            }
        }
        if r_seq > 0 || self.base_dropped {
            DeltaLookup::Deleted
        } else {
            DeltaLookup::Fallthrough
        }
    }

    /// Returns whether a base-image key is hidden by `base_dropped` or a `del_range` or `point_ops`.
    #[inline]
    pub fn hides_base_key(&self, key: &[u8]) -> bool {
        self.base_dropped || self.max_del_range_seq(key) > 0 || self.point_ops.contains_key(key)
    }

    pub fn put(&mut self, key: Vec<u8>, value: Vec<u8>) {
        let seq = self.alloc_seq();
        self.point_ops.insert(key, (seq, Some(value)));
    }

    pub fn del(&mut self, key: Vec<u8>) {
        let seq = self.alloc_seq();
        if self.base_dropped {
            // No base image rows exist; removing any prior point_op suffices.
            self.point_ops.remove(&key);
        } else {
            self.point_ops.insert(key, (seq, None));
        }
    }

    pub fn del_range(&mut self, start: Vec<u8>, end: Vec<u8>) {
        // Empty range when end is non-empty and start >= end is a no-op.
        if !end.is_empty() && start >= end {
            return;
        }
        let seq = self.alloc_seq();
        // Prune point_ops covered by this range so memory stays bounded.
        let to_remove: Vec<Vec<u8>> = self
            .point_ops
            .keys()
            .filter(|k| {
                start.as_slice() <= k.as_slice() && (end.is_empty() || k.as_slice() < end.as_slice())
            })
            .cloned()
            .collect();
        for k in to_remove {
            self.point_ops.remove(&k);
        }
        if !self.base_dropped {
            self.del_ranges.push((start, end, seq));
        }
    }

    /// Approximate heap bytes occupied by this overlay (for §7.2 fixed-memory accounting).
    pub fn approx_bytes(&self) -> usize {
        let mut total = self.name.len() + 64;
        for (k, (_, v)) in &self.point_ops {
            total += k.len() + v.as_ref().map_or(0, Vec::len) + 48;
        }
        for (s, e, _) in &self.del_ranges {
            total += s.len() + e.len() + 48;
        }
        total
    }
}

/// Complete live schema + unapplied log delta on top of an active `ParsedToc`.
#[derive(Clone, Debug, Default)]
pub struct OverlayState {
    pub tables: BTreeMap<u32, TableOverlay>,
    pub names: BTreeSet<String>,
}

impl OverlayState {
    pub fn from_toc(toc: &ParsedToc) -> Self {
        let mut tables = BTreeMap::new();
        let mut names = BTreeSet::new();
        for (&id, t) in &toc.tables {
            names.insert(t.name.clone());
            tables.insert(id, TableOverlay::from_base(id, t.flags, t.name.clone()));
        }
        Self { tables, names }
    }

    pub fn table_infos(&self) -> Vec<TableInfo> {
        self.tables
            .values()
            .map(|t| TableInfo {
                id: t.id,
                flags: t.flags,
                name: t.name.clone(),
            })
            .collect()
    }

    /// Validates an entire slice of operations atomically without mutating `self` (`FORMAT.ko.md` §5.3).
    pub fn validate_ops(&self, ops: &[Op<'_>]) -> Result<(), Error> {
        let mut sim_tables: BTreeMap<u32, (String, u8)> = self
            .tables
            .iter()
            .map(|(&id, t)| (id, (t.name.clone(), t.flags)))
            .collect();
        let mut sim_names: BTreeSet<String> = self.names.clone();

        for op in ops {
            match *op {
                Op::Create { table, flags, name } => {
                    if sim_tables.contains_key(&table)
                        || !(1..=65535).contains(&table)
                        || sim_names.contains(name)
                        || !(1..=64).contains(&name.len())
                        || (flags & !TABLE_HAS_VALUES) != 0
                    {
                        return Err(Error::InvalidInput(
                            "table exists or invalid id/name/flags",
                        ));
                    }
                    sim_names.insert(String::from(name));
                    sim_tables.insert(table, (String::from(name), flags));
                }
                Op::Purge {
                    table: 0,
                    start,
                    end,
                } => {
                    if !start.is_empty() || !end.is_empty() {
                        return Err(Error::InvalidInput(
                            "table-0 purge cannot specify a key range",
                        ));
                    }
                }
                Op::Put { table, key, value } => {
                    let (_, flags) = sim_tables
                        .get(&table)
                        .ok_or(Error::InvalidInput("table does not exist"))?;
                    if !(1..=MAX_KEY).contains(&key.len())
                        || value.len() > MAX_VALUE
                        || (!value.is_empty() && (*flags & TABLE_HAS_VALUES) == 0)
                    {
                        return Err(Error::InvalidInput("key or value not allowed"));
                    }
                }
                Op::Del { table, key } => {
                    if !sim_tables.contains_key(&table) {
                        return Err(Error::InvalidInput("table does not exist"));
                    }
                    if !(1..=MAX_KEY).contains(&key.len()) {
                        return Err(Error::InvalidInput("key not allowed"));
                    }
                }
                Op::Drop { table } => {
                    let (name, _) = sim_tables
                        .remove(&table)
                        .ok_or(Error::InvalidInput("table does not exist"))?;
                    sim_names.remove(&name);
                }
                Op::DelRange { table, start, end } | Op::Purge { table, start, end } => {
                    if !sim_tables.contains_key(&table) {
                        return Err(Error::InvalidInput("table does not exist"));
                    }
                    if start.len().max(end.len()) > MAX_KEY {
                        return Err(Error::InvalidInput("range bound key too long"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Validates and applies borrowed operations atomically.
    pub fn apply_ops(&mut self, ops: &[Op<'_>]) -> Result<(), Error> {
        self.validate_ops(ops)?;
        for op in ops {
            match *op {
                Op::Create { table, flags, name } => {
                    let s = String::from(name);
                    self.names.insert(s.clone());
                    self.tables
                        .insert(table, TableOverlay::new_created(table, flags, s));
                }
                Op::Purge { table: 0, .. } => {}
                Op::Put { table, key, value } => {
                    if let Some(t) = self.tables.get_mut(&table) {
                        t.put(key.to_vec(), value.to_vec());
                    }
                }
                Op::Del { table, key } => {
                    if let Some(t) = self.tables.get_mut(&table) {
                        t.del(key.to_vec());
                    }
                }
                Op::Drop { table } => {
                    if let Some(old) = self.tables.remove(&table) {
                        self.names.remove(&old.name);
                    }
                }
                Op::DelRange { table, start, end } | Op::Purge { table, start, end } => {
                    if let Some(t) = self.tables.get_mut(&table) {
                        t.del_range(start.to_vec(), end.to_vec());
                    }
                }
            }
        }
        Ok(())
    }

    /// Validates and applies owned operations atomically.
    pub fn apply_owned_ops(&mut self, ops: &[OwnedOp]) -> Result<(), Error> {
        let borrowed: Vec<Op<'_>> = ops.iter().map(OwnedOp::as_op).collect();
        self.apply_ops(&borrowed)
    }

    pub fn approx_bytes(&self) -> usize {
        self.tables.values().map(TableOverlay::approx_bytes).sum()
    }
}
