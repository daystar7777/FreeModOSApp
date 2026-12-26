//! Multi-DB (`0..15`) in-memory Keyspace, Redis Streams + Consumer Groups, TTL expiration,
//! LRU eviction, glob matching, and starter workspace dataset (`#![deny(clippy::float_arithmetic)]`).

#![deny(clippy::float_arithmetic)]

use crate::{
    bitmap,
    hll::HllRegisterSet,
    zset::{format_score, parse_score, ZSetData},
};
use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    format,
    string::String,
    vec,
    vec::Vec,
};

pub const NUM_DBS: usize = 16;

/// Redis Stream ID (`<ms>-<seq>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct StreamId {
    pub ms: u64,
    pub seq: u64,
}

impl StreamId {
    pub const ZERO: Self = Self { ms: 0, seq: 0 };
    pub const MAX: Self = Self {
        ms: u64::MAX,
        seq: u64::MAX,
    };

    pub fn format_id(self) -> String {
        format!("{}-{}", self.ms, self.seq)
    }

    pub fn parse_exact(s: &str) -> Result<Self, String> {
        if let Some((a, b)) = s.split_once('-') {
            let ms = a
                .parse::<u64>()
                .map_err(|_| String::from("ERR Invalid stream ID specified as stream command argument"))?;
            let seq = b
                .parse::<u64>()
                .map_err(|_| String::from("ERR Invalid stream ID specified as stream command argument"))?;
            Ok(Self { ms, seq })
        } else {
            let ms = s
                .parse::<u64>()
                .map_err(|_| String::from("ERR Invalid stream ID specified as stream command argument"))?;
            Ok(Self { ms, seq: 0 })
        }
    }

    pub fn parse_range_bound(s: &str, is_end: bool) -> Result<Self, String> {
        if s == "-" {
            return Ok(Self::ZERO);
        }
        if s == "+" {
            return Ok(Self::MAX);
        }
        if let Some((a, b)) = s.split_once('-') {
            let ms = a
                .parse::<u64>()
                .map_err(|_| String::from("ERR Invalid stream ID specified as stream command argument"))?;
            let seq = b
                .parse::<u64>()
                .map_err(|_| String::from("ERR Invalid stream ID specified as stream command argument"))?;
            Ok(Self { ms, seq })
        } else {
            let ms = s
                .parse::<u64>()
                .map_err(|_| String::from("ERR Invalid stream ID specified as stream command argument"))?;
            Ok(Self {
                ms,
                seq: if is_end { u64::MAX } else { 0 },
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamEntry {
    pub id: StreamId,
    pub fields: Vec<(Vec<u8>, Vec<u8>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingEntry {
    pub consumer: String,
    pub delivered_ms: u64,
    pub delivery_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerGroup {
    pub name: String,
    pub last_delivered_id: StreamId,
    pub pending: BTreeMap<StreamId, PendingEntry>,
    pub consumers: BTreeMap<String, u64>,
}

impl ConsumerGroup {
    pub fn new(name: String, start_id: StreamId) -> Self {
        Self {
            name,
            last_delivered_id: start_id,
            pending: BTreeMap::new(),
            consumers: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamData {
    pub entries: Vec<StreamEntry>,
    pub last_id: StreamId,
    pub groups: BTreeMap<String, ConsumerGroup>,
}

impl StreamData {
    pub fn add(
        &mut self,
        raw_id: &str,
        fields: Vec<(Vec<u8>, Vec<u8>)>,
        now_ms: u64,
        maxlen: Option<usize>,
    ) -> Result<StreamId, String> {
        let id = if raw_id == "*" {
            let ms = now_ms.max(self.last_id.ms);
            let seq = if ms == self.last_id.ms && (self.last_id.ms > 0 || !self.entries.is_empty()) {
                self.last_id.seq.saturating_add(1)
            } else {
                0
            };
            StreamId { ms, seq }
        } else if let Some(ms_str) = raw_id.strip_suffix("-*") {
            let ms = ms_str
                .parse::<u64>()
                .map_err(|_| String::from("ERR Invalid stream ID specified as stream command argument"))?;
            if ms < self.last_id.ms {
                return Err(String::from(
                    "ERR The ID specified in XADD is equal or smaller than the target stream top item",
                ));
            }
            let seq = if ms == self.last_id.ms && !self.entries.is_empty() {
                self.last_id.seq.saturating_add(1)
            } else {
                0
            };
            StreamId { ms, seq }
        } else {
            let parsed = StreamId::parse_exact(raw_id)?;
            if parsed == StreamId::ZERO {
                return Err(String::from("ERR The ID specified in XADD must be greater than 0-0"));
            }
            if !self.entries.is_empty() && parsed <= self.last_id {
                return Err(String::from(
                    "ERR The ID specified in XADD is equal or smaller than the target stream top item",
                ));
            }
            parsed
        };
        self.last_id = id;
        self.entries.push(StreamEntry { id, fields });
        if let Some(max) = maxlen {
            self.trim(max);
        }
        Ok(id)
    }

    pub fn trim(&mut self, maxlen: usize) -> usize {
        if self.entries.len() > maxlen {
            let drop_n = self.entries.len() - maxlen;
            self.entries.drain(..drop_n);
            drop_n
        } else {
            0
        }
    }

    pub fn delete_ids(&mut self, ids: &[StreamId]) -> usize {
        let before = self.entries.len();
        self.entries.retain(|e| !ids.contains(&e.id));
        before - self.entries.len()
    }

    pub fn range(&self, start: StreamId, end: StreamId, count: Option<usize>, rev: bool) -> Vec<StreamEntry> {
        let iter: Vec<StreamEntry> = if !rev {
            self.entries
                .iter()
                .filter(|e| e.id >= start && e.id <= end)
                .cloned()
                .collect()
        } else {
            self.entries
                .iter()
                .rev()
                .filter(|e| e.id >= start && e.id <= end)
                .cloned()
                .collect()
        };
        match count {
            Some(c) => iter.into_iter().take(c).collect(),
            None => iter,
        }
    }

    pub fn create_group(&mut self, group_name: &str, start_raw: &str) -> Result<(), String> {
        if self.groups.contains_key(group_name) {
            return Err(String::from("BUSYGROUP Consumer Group name already exists"));
        }
        let start_id = if start_raw == "$" {
            self.last_id
        } else {
            StreamId::parse_exact(start_raw)?
        };
        self.groups.insert(
            String::from(group_name),
            ConsumerGroup::new(String::from(group_name), start_id),
        );
        Ok(())
    }

    pub fn read_group(
        &mut self,
        group_name: &str,
        consumer: &str,
        id_spec: &str,
        count: Option<usize>,
        noack: bool,
        now_ms: u64,
    ) -> Result<Vec<StreamEntry>, String> {
        let group = self.groups.get_mut(group_name).ok_or_else(|| {
            format!("NOGROUP No such consumer group '{group_name}' for key name")
        })?;
        *group.consumers.entry(String::from(consumer)).or_insert(0) += 0;

        if id_spec == ">" {
            let last = group.last_delivered_id;
            let mut out = Vec::new();
            let limit = count.unwrap_or(usize::MAX);
            for entry in &self.entries {
                if entry.id > last {
                    out.push(entry.clone());
                    group.last_delivered_id = entry.id;
                    if !noack {
                        group.pending.insert(
                            entry.id,
                            PendingEntry {
                                consumer: String::from(consumer),
                                delivered_ms: now_ms,
                                delivery_count: 1,
                            },
                        );
                        *group.consumers.entry(String::from(consumer)).or_insert(0) += 1;
                    }
                    if out.len() >= limit {
                        break;
                    }
                }
            }
            Ok(out)
        } else {
            let after = StreamId::parse_exact(id_spec)?;
            let limit = count.unwrap_or(usize::MAX);
            let mut out = Vec::new();
            for (&pid, pinfo) in group.pending.iter_mut() {
                if pinfo.consumer == consumer && pid >= after {
                    if let Some(entry) = self.entries.iter().find(|e| e.id == pid) {
                        pinfo.delivered_ms = now_ms;
                        pinfo.delivery_count += 1;
                        out.push(entry.clone());
                        if out.len() >= limit {
                            break;
                        }
                    }
                }
            }
            Ok(out)
        }
    }

    pub fn ack(&mut self, group_name: &str, ids: &[StreamId]) -> usize {
        let Some(group) = self.groups.get_mut(group_name) else {
            return 0;
        };
        let mut acked = 0usize;
        for id in ids {
            if let Some(p) = group.pending.remove(id) {
                acked += 1;
                if let Some(c) = group.consumers.get_mut(&p.consumer) {
                    *c = c.saturating_sub(1);
                }
            }
        }
        acked
    }
}

/// Logical key type tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    String,
    Hash,
    List,
    Set,
    ZSet,
    Stream,
    HyperLogLog,
}

impl ValueKind {
    pub fn redis_type(self) -> &'static str {
        match self {
            Self::String | Self::HyperLogLog => "string",
            Self::Hash => "hash",
            Self::List => "list",
            Self::Set => "set",
            Self::ZSet => "zset",
            Self::Stream => "stream",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            Self::String => "STR",
            Self::Hash => "HASH",
            Self::List => "LIST",
            Self::Set => "SET",
            Self::ZSet => "ZSET",
            Self::Stream => "STRM",
            Self::HyperLogLog => "HLL",
        }
    }
}

/// Tagged Redis data value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    String(Vec<u8>),
    Hash(BTreeMap<Vec<u8>, Vec<u8>>),
    List(VecDeque<Vec<u8>>),
    Set(BTreeSet<Vec<u8>>),
    ZSet(ZSetData),
    Stream(StreamData),
    HyperLogLog(HllRegisterSet),
}

impl Value {
    pub fn kind(&self) -> ValueKind {
        match self {
            Self::String(_) => ValueKind::String,
            Self::Hash(_) => ValueKind::Hash,
            Self::List(_) => ValueKind::List,
            Self::Set(_) => ValueKind::Set,
            Self::ZSet(_) => ValueKind::ZSet,
            Self::Stream(_) => ValueKind::Stream,
            Self::HyperLogLog(_) => ValueKind::HyperLogLog,
        }
    }

    pub fn approx_bytes(&self) -> usize {
        match self {
            Self::String(b) => b.len() + 24,
            Self::Hash(m) => {
                32 + m
                    .iter()
                    .map(|(k, v)| k.len() + v.len() + 32)
                    .sum::<usize>()
            }
            Self::List(l) => 32 + l.iter().map(|v| v.len() + 16).sum::<usize>(),
            Self::Set(s) => 32 + s.iter().map(|v| v.len() + 24).sum::<usize>(),
            Self::ZSet(z) => 48 + z.scores.keys().map(|k| k.len() * 2 + 40).sum::<usize>(),
            Self::Stream(st) => {
                64 + st
                    .entries
                    .iter()
                    .map(|e| {
                        24 + e
                            .fields
                            .iter()
                            .map(|(k, v)| k.len() + v.len() + 16)
                            .sum::<usize>()
                    })
                    .sum::<usize>()
            }
            Self::HyperLogLog(h) => h.regs.len() + 24,
        }
    }

    pub fn item_count(&self) -> usize {
        match self {
            Self::String(b) => b.len(),
            Self::Hash(m) => m.len(),
            Self::List(l) => l.len(),
            Self::Set(s) => s.len(),
            Self::ZSet(z) => z.len(),
            Self::Stream(st) => st.entries.len(),
            Self::HyperLogLog(h) => h.count() as usize,
        }
    }

    pub fn preview_one_line(&self, max_chars: usize) -> String {
        let s = match self {
            Self::String(b) => {
                if let Ok(text) = core::str::from_utf8(b) {
                    let clean: String = text
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect();
                    format!("\"{clean}\"")
                } else {
                    format!(
                        "<bin {}B, {} bits=1>",
                        b.len(),
                        bitmap::bit_count(b, None)
                    )
                }
            }
            Self::Hash(m) => {
                let pairs: Vec<String> = m
                    .iter()
                    .take(4)
                    .map(|(k, v)| {
                        format!(
                            "{}={}",
                            String::from_utf8_lossy(k),
                            String::from_utf8_lossy(v)
                        )
                    })
                    .collect();
                format!("{{{}}} ({} fields)", pairs.join(", "), m.len())
            }
            Self::List(l) => {
                let items: Vec<String> = l
                    .iter()
                    .take(4)
                    .map(|v| String::from_utf8_lossy(v).into_owned())
                    .collect();
                format!("[{}] ({} items)", items.join(", "), l.len())
            }
            Self::Set(s) => {
                let items: Vec<String> = s
                    .iter()
                    .take(4)
                    .map(|v| String::from_utf8_lossy(v).into_owned())
                    .collect();
                format!("{{{}}} ({} members)", items.join(", "), s.len())
            }
            Self::ZSet(z) => {
                let items: Vec<String> = z
                    .ordered
                    .iter()
                    .take(4)
                    .map(|(sc, m)| format!("{}:{}", String::from_utf8_lossy(m), format_score(*sc)))
                    .collect();
                format!("[{}] ({} members)", items.join(", "), z.len())
            }
            Self::Stream(st) => {
                let last = st.last_id.format_id();
                format!(
                    "{} entries | {} groups | last={last}",
                    st.entries.len(),
                    st.groups.len()
                )
            }
            Self::HyperLogLog(h) => format!("~{} distinct (1024 regs)", h.count()),
        };
        truncate_chars(&s, max_chars)
    }

    pub fn detail_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        match self {
            Self::String(b) => {
                let bits = bitmap::bit_count(b, None);
                lines.push(format!("Length: {} bytes | Popcount: {bits} set bits", b.len()));
                if let Ok(text) = core::str::from_utf8(b) {
                    for chunk in text.lines().take(10) {
                        lines.push(format!("  {chunk}"));
                    }
                } else {
                    let hex: Vec<String> = b.iter().take(24).map(|x| format!("{x:02x}")).collect();
                    lines.push(format!("  Hex: {}", hex.join(" ")));
                }
            }
            Self::Hash(m) => {
                lines.push(format!("Hash ({} fields):", m.len()));
                for (k, v) in m.iter().take(12) {
                    lines.push(format!(
                        "  {} => {}",
                        String::from_utf8_lossy(k),
                        String::from_utf8_lossy(v)
                    ));
                }
            }
            Self::List(l) => {
                lines.push(format!("List ({} elements):", l.len()));
                for (i, v) in l.iter().take(12).enumerate() {
                    lines.push(format!("  [{i}] {}", String::from_utf8_lossy(v)));
                }
            }
            Self::Set(s) => {
                lines.push(format!("Set ({} members):", s.len()));
                for v in s.iter().take(12) {
                    lines.push(format!("  * {}", String::from_utf8_lossy(v)));
                }
            }
            Self::ZSet(z) => {
                lines.push(format!("Sorted Set ({} members, asc):", z.len()));
                for (i, (sc, m)) in z.ordered.iter().take(12).enumerate() {
                    lines.push(format!(
                        "  #{} {} (score={})",
                        i + 1,
                        String::from_utf8_lossy(m),
                        format_score(*sc)
                    ));
                }
            }
            Self::Stream(st) => {
                lines.push(format!(
                    "Stream ({} entries, {} groups, last={}):",
                    st.entries.len(),
                    st.groups.len(),
                    st.last_id.format_id()
                ));
                for e in st.entries.iter().rev().take(8) {
                    let fs: Vec<String> = e
                        .fields
                        .iter()
                        .map(|(k, v)| {
                            format!(
                                "{}={}",
                                String::from_utf8_lossy(k),
                                String::from_utf8_lossy(v)
                            )
                        })
                        .collect();
                    lines.push(format!("  {}  {}", e.id.format_id(), fs.join(" ")));
                }
            }
            Self::HyperLogLog(h) => {
                let nz = h.regs.iter().filter(|&&r| r > 0).count();
                lines.push(format!(
                    "HyperLogLog: est ~{} distinct | {nz}/1024 active registers",
                    h.count()
                ));
            }
        }
        lines
    }
}

/// Stored key entry with TTL, WATCH version counter, and LRU access clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub value: Value,
    pub expires_at_ms: Option<u64>,
    pub version: u64,
    pub last_access_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct DbSlot {
    pub entries: BTreeMap<Vec<u8>, Entry>,
}

/// Complete 16-database Keyspace with clock, TTL expiry, LRU cap, and telemetry.
#[derive(Debug, Clone)]
pub struct Keyspace {
    pub dbs: Vec<DbSlot>,
    pub now_ms: u64,
    pub version_seq: u64,
    pub max_keys: usize, // 0 = unlimited
    pub keyspace_hits: u64,
    pub keyspace_misses: u64,
    pub expired_keys: u64,
    pub evicted_keys: u64,
    pub dirty_mutations: u64,
}

impl Default for Keyspace {
    fn default() -> Self {
        Self::new(1_798_290_000_000)
    }
}

impl Keyspace {
    pub fn new(initial_now_ms: u64) -> Self {
        let mut dbs = Vec::with_capacity(NUM_DBS);
        for _ in 0..NUM_DBS {
            dbs.push(DbSlot::default());
        }
        Self {
            dbs,
            now_ms: initial_now_ms,
            version_seq: 1,
            max_keys: 0,
            keyspace_hits: 0,
            keyspace_misses: 0,
            expired_keys: 0,
            evicted_keys: 0,
            dirty_mutations: 0,
        }
    }

    pub fn set_clock_ms(&mut self, now_ms: u64) {
        if now_ms > self.now_ms {
            self.now_ms = now_ms;
        }
    }

    pub fn advance_clock_ms(&mut self, delta_ms: u64) {
        self.now_ms = self.now_ms.saturating_add(delta_ms);
    }

    pub fn next_version(&mut self) -> u64 {
        self.version_seq = self.version_seq.saturating_add(1);
        self.version_seq
    }

    pub fn key_version(&mut self, db: usize, key: &[u8]) -> u64 {
        self.purge_if_expired(db, key);
        self.dbs
            .get(db)
            .and_then(|d| d.entries.get(key))
            .map(|e| e.version)
            .unwrap_or(0)
    }

    pub fn is_expired_at(&self, exp: Option<u64>) -> bool {
        match exp {
            Some(ts) => ts <= self.now_ms,
            None => false,
        }
    }

    pub fn purge_if_expired(&mut self, db: usize, key: &[u8]) -> bool {
        let Some(slot) = self.dbs.get_mut(db) else {
            return false;
        };
        let expired = slot
            .entries
            .get(key)
            .map(|e| e.expires_at_ms.is_some_and(|t| t <= self.now_ms))
            .unwrap_or(false);
        if expired {
            slot.entries.remove(key);
            self.expired_keys += 1;
            true
        } else {
            false
        }
    }

    /// Active expiration sweep across all DBs. Returns count purged.
    pub fn active_expire_cycle(&mut self) -> usize {
        let now = self.now_ms;
        let mut purged = 0usize;
        for slot in &mut self.dbs {
            let before = slot.entries.len();
            slot.entries
                .retain(|_, e| e.expires_at_ms.map_or(true, |t| t > now));
            purged += before - slot.entries.len();
        }
        self.expired_keys += purged as u64;
        purged
    }

    pub fn get(&mut self, db: usize, key: &[u8]) -> Option<&Entry> {
        self.purge_if_expired(db, key);
        let now = self.now_ms;
        if let Some(entry) = self.dbs.get_mut(db).and_then(|d| d.entries.get_mut(key)) {
            entry.last_access_ms = now;
            self.keyspace_hits += 1;
            self.dbs.get(db).and_then(|d| d.entries.get(key))
        } else {
            self.keyspace_misses += 1;
            None
        }
    }

    pub fn get_mut_for_write(&mut self, db: usize, key: &[u8]) -> Option<&mut Entry> {
        self.purge_if_expired(db, key);
        let ver = self.next_version();
        let now = self.now_ms;
        let entry = self.dbs.get_mut(db)?.entries.get_mut(key)?;
        entry.version = ver;
        entry.last_access_ms = now;
        self.dirty_mutations += 1;
        Some(entry)
    }

    pub fn insert_entry(&mut self, db: usize, key: Vec<u8>, value: Value, expires_at_ms: Option<u64>) {
        if self.max_keys > 0 && self.total_keys() >= self.max_keys {
            self.evict_one_lru(db);
        }
        let ver = self.next_version();
        let now = self.now_ms;
        if let Some(slot) = self.dbs.get_mut(db) {
            slot.entries.insert(
                key,
                Entry {
                    value,
                    expires_at_ms,
                    version: ver,
                    last_access_ms: now,
                },
            );
            self.dirty_mutations += 1;
        }
    }

    fn evict_one_lru(&mut self, db: usize) {
        let Some(slot) = self.dbs.get_mut(db) else {
            return;
        };
        if let Some(victim) = slot
            .entries
            .iter()
            .min_by_key(|(_, e)| e.last_access_ms)
            .map(|(k, _)| k.clone())
        {
            slot.entries.remove(&victim);
            self.evicted_keys += 1;
        }
    }

    pub fn remove(&mut self, db: usize, key: &[u8]) -> bool {
        self.purge_if_expired(db, key);
        let removed = self
            .dbs
            .get_mut(db)
            .map(|d| d.entries.remove(key).is_some())
            .unwrap_or(false);
        if removed {
            let _ = self.next_version();
            self.dirty_mutations += 1;
        }
        removed
    }

    pub fn exists(&mut self, db: usize, key: &[u8]) -> bool {
        self.purge_if_expired(db, key);
        self.dbs
            .get(db)
            .map(|d| d.entries.contains_key(key))
            .unwrap_or(false)
    }

    pub fn pttl(&mut self, db: usize, key: &[u8]) -> i64 {
        self.purge_if_expired(db, key);
        match self.dbs.get(db).and_then(|d| d.entries.get(key)) {
            None => -2,
            Some(e) => match e.expires_at_ms {
                None => -1,
                Some(ts) => ts.saturating_sub(self.now_ms) as i64,
            },
        }
    }

    pub fn db_size(&mut self, db: usize) -> usize {
        self.active_expire_cycle();
        self.dbs.get(db).map(|d| d.entries.len()).unwrap_or(0)
    }

    pub fn db_size_peek(&self, db: usize) -> usize {
        let now = self.now_ms;
        self.dbs
            .get(db)
            .map(|d| {
                d.entries
                    .values()
                    .filter(|e| e.expires_at_ms.map_or(true, |t| t > now))
                    .count()
            })
            .unwrap_or(0)
    }

    pub fn total_keys(&self) -> usize {
        (0..NUM_DBS).map(|i| self.db_size_peek(i)).sum()
    }

    pub fn approx_memory_bytes(&self) -> usize {
        let mut total = 4096usize;
        for slot in &self.dbs {
            for (k, e) in &slot.entries {
                total += k.len() + 48 + e.value.approx_bytes();
            }
        }
        total
    }

    pub fn expiring_keys_count(&self, db: usize) -> usize {
        let now = self.now_ms;
        self.dbs
            .get(db)
            .map(|d| {
                d.entries
                    .values()
                    .filter(|e| e.expires_at_ms.is_some_and(|t| t > now))
                    .count()
            })
            .unwrap_or(0)
    }

    pub fn flush_db(&mut self, db: usize) {
        if let Some(slot) = self.dbs.get_mut(db) {
            slot.entries.clear();
            let _ = self.next_version();
            self.dirty_mutations += 1;
        }
    }

    pub fn flush_all(&mut self) {
        for slot in &mut self.dbs {
            slot.entries.clear();
        }
        let _ = self.next_version();
        self.dirty_mutations += 1;
    }

    /// Seed rich, realistic FreeModOS developer & AI-agent sample data across DB 0 (and DB 1).
    pub fn seed_starter_workspace(&mut self) {
        self.flush_all();
        let now = self.now_ms;

        // 1. Strings (plain + JSON session with TTL + distributed lock)
        self.insert_entry(
            0,
            b"app:version".to_vec(),
            Value::String(b"KeyFlux 1.0.0 (RESP2/RESP3)".to_vec()),
            None,
        );
        self.insert_entry(
            0,
            b"cache:session:player".to_vec(),
            Value::String(b"{\"user\":\"player\",\"role\":\"admin\",\"tier\":\"slim\"}".to_vec()),
            Some(now + 3_600_000),
        );
        self.insert_entry(
            0,
            b"agent:lock:deploy".to_vec(),
            Value::String(b"worker-01:tok-9f2a".to_vec()),
            Some(now + 120_000),
        );

        // 2. Hash
        let mut h = BTreeMap::new();
        h.insert(b"name".to_vec(), b"Alice".to_vec());
        h.insert(b"role".to_vec(), b"architect".to_vec());
        h.insert(b"credits".to_vec(), b"420".to_vec());
        h.insert(b"region".to_vec(), b"kr-seoul".to_vec());
        self.insert_entry(0, b"user:1001".to_vec(), Value::Hash(h), None);

        // 3. List (build queue)
        let mut l = VecDeque::new();
        l.push_back(b"job-104:tabledb-v1.0".to_vec());
        l.push_back(b"job-105:keyflux-v1.0".to_vec());
        l.push_back(b"job-106:agentherd-dag".to_vec());
        self.insert_entry(0, b"queue:builds".to_vec(), Value::List(l), None);

        // 4. Set
        let mut s = BTreeSet::new();
        for tag in ["redis", "resp3", "streams", "lua", "freemodos"] {
            s.insert(tag.as_bytes().to_vec());
        }
        self.insert_entry(0, b"tags:featured".to_vec(), Value::Set(s), None);

        // 5. Sorted Set (ZSet leaderboard)
        let mut z = ZSetData::default();
        for (m, sc) in [
            ("keyflux", "1.2"),
            ("fmonto", "2.1"),
            ("tabledb", "3.8"),
            ("agentherd", "5.4"),
        ] {
            if let Ok(v) = parse_score(sc) {
                z.add_with_opts(m.as_bytes().to_vec(), v, Default::default());
            }
        }
        self.insert_entry(0, b"leaderboard:latency".to_vec(), Value::ZSet(z), None);

        // 6. Stream + Consumer Group ("workers")
        let mut st = StreamData::default();
        let _ = st.add(
            "1798290001000-0",
            vec![
                (b"agent".to_vec(), b"planner".to_vec()),
                (b"task".to_vec(), b"build-keyflux".to_vec()),
                (b"status".to_vec(), b"queued".to_vec()),
            ],
            now,
            None,
        );
        let _ = st.add(
            "1798290002000-0",
            vec![
                (b"agent".to_vec(), b"verifier".to_vec()),
                (b"task".to_vec(), b"resp3-e2e".to_vec()),
                (b"status".to_vec(), b"running".to_vec()),
            ],
            now,
            None,
        );
        let _ = st.add(
            "1798290003000-0",
            vec![
                (b"agent".to_vec(), b"publisher".to_vec()),
                (b"task".to_vec(), b"sign-fmp".to_vec()),
                (b"status".to_vec(), b"ready".to_vec()),
            ],
            now,
            None,
        );
        let _ = st.create_group("workers", "0-0");
        let _ = st.read_group("workers", "worker-1", ">", Some(1), false, now);
        self.insert_entry(0, b"stream:agent_events".to_vec(), Value::Stream(st), None);

        // 7. HyperLogLog
        let mut hll = HllRegisterSet::new();
        for i in 1..=16 {
            hll.add(format!("visitor-{i:03}").as_bytes());
        }
        self.insert_entry(0, b"hll:visitors:daily".to_vec(), Value::HyperLogLog(hll), None);

        // 8. Bitmap (feature flags)
        let mut bits = Vec::new();
        for bit in [0usize, 2, 5, 7, 11, 15] {
            let _ = bitmap::set_bit(&mut bits, bit, 1);
        }
        self.insert_entry(0, b"bits:feature_flags".to_vec(), Value::String(bits), None);

        // Secondary DB 1 sample key so DB switching immediately shows distinct keyspace
        self.insert_entry(
            1,
            b"staging:flag:resp3".to_vec(),
            Value::String(b"enabled".to_vec()),
            None,
        );
        self.dirty_mutations = 0;
    }
}

/// Redis-compatible glob pattern matcher (`*`, `?`, `[abc]`, `[a-z]`, `[^a]`, `\x`).
pub fn match_glob(pattern: &[u8], text: &[u8]) -> bool {
    match_glob_rec(pattern, text)
}

fn match_glob_rec(pat: &[u8], txt: &[u8]) -> bool {
    let mut pi = 0usize;
    let mut ti = 0usize;
    while pi < pat.len() {
        match pat[pi] {
            b'*' => {
                while pi + 1 < pat.len() && pat[pi + 1] == b'*' {
                    pi += 1;
                }
                if pi + 1 == pat.len() {
                    return true;
                }
                for next_t in ti..=txt.len() {
                    if match_glob_rec(&pat[pi + 1..], &txt[next_t..]) {
                        return true;
                    }
                }
                return false;
            }
            b'?' => {
                if ti >= txt.len() {
                    return false;
                }
                pi += 1;
                ti += 1;
            }
            b'\\' => {
                pi += 1;
                if pi >= pat.len() || ti >= txt.len() || pat[pi] != txt[ti] {
                    return false;
                }
                pi += 1;
                ti += 1;
            }
            b'[' => {
                if ti >= txt.len() {
                    return false;
                }
                pi += 1;
                let invert = pi < pat.len() && pat[pi] == b'^';
                if invert {
                    pi += 1;
                }
                let mut matched = false;
                while pi < pat.len() && pat[pi] != b']' {
                    if pi + 2 < pat.len() && pat[pi + 1] == b'-' && pat[pi + 2] != b']' {
                        let lo = pat[pi];
                        let hi = pat[pi + 2];
                        if txt[ti] >= lo && txt[ti] <= hi {
                            matched = true;
                        }
                        pi += 3;
                    } else {
                        if txt[ti] == pat[pi] {
                            matched = true;
                        }
                        pi += 1;
                    }
                }
                if pi < pat.len() && pat[pi] == b']' {
                    pi += 1;
                }
                if invert {
                    matched = !matched;
                }
                if !matched {
                    return false;
                }
                ti += 1;
            }
            c => {
                if ti >= txt.len() || txt[ti] != c {
                    return false;
                }
                pi += 1;
                ti += 1;
            }
        }
    }
    ti == txt.len()
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return String::from(s);
    }
    if max_chars <= 2 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 2).collect();
    out.push_str("..");
    out
}

pub fn format_ttl_human(pttl_ms: i64) -> String {
    if pttl_ms == -1 {
        String::from("INF")
    } else if pttl_ms < 0 {
        String::from("EXP")
    } else if pttl_ms < 10_000 {
        format!("{}ms", pttl_ms)
    } else if pttl_ms < 3_600_000 {
        format!("{}s", pttl_ms / 1000)
    } else {
        format!("{}m", pttl_ms / 60_000)
    }
}

pub fn format_bytes_human(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let kb = bytes / 1024;
        let frac = ((bytes % 1024) * 10) / 1024;
        format!("{kb}.{frac} KiB")
    } else {
        let mb = bytes / (1024 * 1024);
        let frac = ((bytes % (1024 * 1024)) * 10) / (1024 * 1024);
        format!("{mb}.{frac} MiB")
    }
}
