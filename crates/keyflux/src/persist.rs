//! Crash-safe persistence for KeyFlux:
//! 1. Standard Redis RESP **AOF (`appendonly.aof`)** with `BGREWRITEAOF` compaction & partial-tail
//!    crash-tolerant replay.
//! 2. CRC32C-checksummed binary **Snapshot (`dump.kfdb`, magic `KFSNAP01`)** preserving all 16 DBs,
//!    all 7 data types (String, Hash, List, Set, ZSet, Stream + Consumer Groups, HyperLogLog), and
//!    exact millisecond TTLs (`#![deny(clippy::float_arithmetic)]`).

#![deny(clippy::float_arithmetic)]

use crate::{
    hll::HllRegisterSet,
    resp::{encode_command_vecs, pop_client_command},
    store::{ConsumerGroup, Entry, Keyspace, PendingEntry, StreamData, StreamEntry, StreamId, Value, NUM_DBS},
    zset::{format_score, ZSetData},
};
use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    format,
    string::String,
    vec,
    vec::Vec,
};

pub const SNAP_MAGIC: &[u8; 8] = b"KFSNAP01";
pub const SNAP_VERSION: u32 = 1;

/// Pure-integer Castagnoli CRC32C (polynomial 0x82F63B78).
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0x82F6_3B78;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

// ── Binary Snapshot (KFSNAP01 + CRC32C) ──────────────────────────────────────

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_bytes(out: &mut Vec<u8>, b: &[u8]) {
    push_u32(out, b.len() as u32);
    out.extend_from_slice(b);
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos.saturating_add(n) > self.buf.len() {
            return Err(String::from("Snapshot truncated"));
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let s = self.take(8)?;
        Ok(u64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    fn i64(&mut self) -> Result<i64, String> {
        let s = self.take(8)?;
        Ok(i64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let len = self.u32()? as usize;
        if len > 4 * 1024 * 1024 {
            return Err(String::from("Snapshot field too large"));
        }
        Ok(self.take(len)?.to_vec())
    }
}

/// Encode the entire 16-DB keyspace into a CRC32C-verified `KFSNAP01` binary snapshot.
pub fn encode_snapshot(ks: &Keyspace) -> Vec<u8> {
    let mut payload = Vec::with_capacity(4096);
    push_u64(&mut payload, ks.now_ms);
    push_u64(&mut payload, ks.version_seq);
    payload.push(NUM_DBS as u8);

    for (db_idx, slot) in ks.dbs.iter().enumerate() {
        let live: Vec<(&Vec<u8>, &Entry)> = slot
            .entries
            .iter()
            .filter(|(_, e)| !ks.is_expired_at(e.expires_at_ms))
            .collect();
        payload.push(db_idx as u8);
        push_u32(&mut payload, live.len() as u32);
        for (k, e) in live {
            push_bytes(&mut payload, k);
            match e.expires_at_ms {
                Some(ts) => {
                    payload.push(1);
                    push_u64(&mut payload, ts);
                }
                None => payload.push(0),
            }
            push_u64(&mut payload, e.version);
            match &e.value {
                Value::String(b) => {
                    payload.push(1);
                    push_bytes(&mut payload, b);
                }
                Value::Hash(m) => {
                    payload.push(2);
                    push_u32(&mut payload, m.len() as u32);
                    for (fk, fv) in m {
                        push_bytes(&mut payload, fk);
                        push_bytes(&mut payload, fv);
                    }
                }
                Value::List(l) => {
                    payload.push(3);
                    push_u32(&mut payload, l.len() as u32);
                    for item in l {
                        push_bytes(&mut payload, item);
                    }
                }
                Value::Set(s) => {
                    payload.push(4);
                    push_u32(&mut payload, s.len() as u32);
                    for item in s {
                        push_bytes(&mut payload, item);
                    }
                }
                Value::ZSet(z) => {
                    payload.push(5);
                    push_u32(&mut payload, z.scores.len() as u32);
                    for (m, &sc) in &z.scores {
                        push_bytes(&mut payload, m);
                        push_i64(&mut payload, sc);
                    }
                }
                Value::Stream(st) => {
                    payload.push(6);
                    push_u64(&mut payload, st.last_id.ms);
                    push_u64(&mut payload, st.last_id.seq);
                    push_u32(&mut payload, st.entries.len() as u32);
                    for ent in &st.entries {
                        push_u64(&mut payload, ent.id.ms);
                        push_u64(&mut payload, ent.id.seq);
                        push_u32(&mut payload, ent.fields.len() as u32);
                        for (fk, fv) in &ent.fields {
                            push_bytes(&mut payload, fk);
                            push_bytes(&mut payload, fv);
                        }
                    }
                    push_u32(&mut payload, st.groups.len() as u32);
                    for g in st.groups.values() {
                        push_bytes(&mut payload, g.name.as_bytes());
                        push_u64(&mut payload, g.last_delivered_id.ms);
                        push_u64(&mut payload, g.last_delivered_id.seq);
                        push_u32(&mut payload, g.pending.len() as u32);
                        for (pid, pinfo) in &g.pending {
                            push_u64(&mut payload, pid.ms);
                            push_u64(&mut payload, pid.seq);
                            push_bytes(&mut payload, pinfo.consumer.as_bytes());
                            push_u64(&mut payload, pinfo.delivered_ms);
                            push_u64(&mut payload, pinfo.delivery_count);
                        }
                    }
                }
                Value::HyperLogLog(h) => {
                    payload.push(7);
                    push_bytes(&mut payload, &h.regs);
                }
            }
        }
    }

    let crc = crc32c(&payload);
    let mut out = Vec::with_capacity(28 + payload.len());
    out.extend_from_slice(SNAP_MAGIC);
    push_u32(&mut out, SNAP_VERSION);
    push_u64(&mut out, ks.now_ms);
    push_u32(&mut out, payload.len() as u32);
    push_u32(&mut out, crc);
    out.extend_from_slice(&payload);
    out
}

/// Verify magic + CRC32C and decode a `KFSNAP01` snapshot into a `Keyspace`.
pub fn decode_snapshot(bytes: &[u8]) -> Result<(Keyspace, u32), String> {
    if bytes.len() < 28 || &bytes[0..8] != SNAP_MAGIC {
        return Err(String::from("Invalid KFSNAP01 snapshot header"));
    }
    let mut hdr = Reader {
        buf: &bytes[8..28],
        pos: 0,
    };
    let ver = hdr.u32()?;
    if ver != SNAP_VERSION {
        return Err(format!("Unsupported snapshot version {ver}"));
    }
    let _ts = hdr.u64()?;
    let payload_len = hdr.u32()? as usize;
    let stored_crc = hdr.u32()?;
    if bytes.len() < 28 + payload_len {
        return Err(String::from("Snapshot payload truncated"));
    }
    let payload = &bytes[28..28 + payload_len];
    let calc_crc = crc32c(payload);
    if calc_crc != stored_crc {
        return Err(format!(
            "Snapshot CRC32C mismatch (expected 0x{stored_crc:08x}, got 0x{calc_crc:08x})"
        ));
    }

    let mut r = Reader {
        buf: payload,
        pos: 0,
    };
    let now_ms = r.u64()?;
    let version_seq = r.u64()?;
    let db_count = r.u8()? as usize;
    let mut ks = Keyspace::new(now_ms);
    ks.version_seq = version_seq;

    for _ in 0..db_count {
        let db_idx = r.u8()? as usize;
        let entry_count = r.u32()? as usize;
        for _ in 0..entry_count {
            let key = r.bytes()?;
            let has_exp = r.u8()? != 0;
            let expires_at_ms = if has_exp { Some(r.u64()?) } else { None };
            let version = r.u64()?;
            let tag = r.u8()?;
            let value = match tag {
                1 => Value::String(r.bytes()?),
                2 => {
                    let n = r.u32()? as usize;
                    let mut m = BTreeMap::new();
                    for _ in 0..n {
                        let fk = r.bytes()?;
                        let fv = r.bytes()?;
                        m.insert(fk, fv);
                    }
                    Value::Hash(m)
                }
                3 => {
                    let n = r.u32()? as usize;
                    let mut l = VecDeque::with_capacity(n.min(64));
                    for _ in 0..n {
                        l.push_back(r.bytes()?);
                    }
                    Value::List(l)
                }
                4 => {
                    let n = r.u32()? as usize;
                    let mut s = BTreeSet::new();
                    for _ in 0..n {
                        s.insert(r.bytes()?);
                    }
                    Value::Set(s)
                }
                5 => {
                    let n = r.u32()? as usize;
                    let mut z = ZSetData::default();
                    for _ in 0..n {
                        let m = r.bytes()?;
                        let sc = r.i64()?;
                        z.add_with_opts(m, sc, Default::default());
                    }
                    Value::ZSet(z)
                }
                6 => {
                    let last_ms = r.u64()?;
                    let last_seq = r.u64()?;
                    let n_ent = r.u32()? as usize;
                    let mut entries = Vec::with_capacity(n_ent.min(64));
                    for _ in 0..n_ent {
                        let id = StreamId {
                            ms: r.u64()?,
                            seq: r.u64()?,
                        };
                        let nf = r.u32()? as usize;
                        let mut fields = Vec::with_capacity(nf.min(16));
                        for _ in 0..nf {
                            let fk = r.bytes()?;
                            let fv = r.bytes()?;
                            fields.push((fk, fv));
                        }
                        entries.push(StreamEntry { id, fields });
                    }
                    let n_grp = r.u32()? as usize;
                    let mut groups = BTreeMap::new();
                    for _ in 0..n_grp {
                        let gname = String::from_utf8_lossy(&r.bytes()?).into_owned();
                        let last_delivered_id = StreamId {
                            ms: r.u64()?,
                            seq: r.u64()?,
                        };
                        let np = r.u32()? as usize;
                        let mut grp = ConsumerGroup::new(gname.clone(), last_delivered_id);
                        for _ in 0..np {
                            let pid = StreamId {
                                ms: r.u64()?,
                                seq: r.u64()?,
                            };
                            let consumer = String::from_utf8_lossy(&r.bytes()?).into_owned();
                            let delivered_ms = r.u64()?;
                            let delivery_count = r.u64()?;
                            *grp.consumers.entry(consumer.clone()).or_insert(0) += 1;
                            grp.pending.insert(
                                pid,
                                PendingEntry {
                                    consumer,
                                    delivered_ms,
                                    delivery_count,
                                },
                            );
                        }
                        groups.insert(gname, grp);
                    }
                    Value::Stream(StreamData {
                        entries,
                        last_id: StreamId {
                            ms: last_ms,
                            seq: last_seq,
                        },
                        groups,
                    })
                }
                7 => {
                    let regs = r.bytes()?;
                    let hll = HllRegisterSet::from_bytes(&regs)
                        .ok_or_else(|| String::from("Invalid HLL register size in snapshot"))?;
                    Value::HyperLogLog(hll)
                }
                other => return Err(format!("Unknown value tag {other} in snapshot")),
            };
            if db_idx < NUM_DBS {
                ks.dbs[db_idx].entries.insert(
                    key,
                    Entry {
                        value,
                        expires_at_ms,
                        version,
                        last_access_ms: now_ms,
                    },
                );
            }
        }
    }
    Ok((ks, calc_crc))
}

// ── Standard Redis RESP AOF Generator & Crash-Tolerant Parser ────────────────

/// Synthesize a minimal, standard-Redis-compatible RESP AOF reproducing all live keys & TTLs.
pub fn generate_aof_rewrite(ks: &Keyspace) -> Vec<u8> {
    let mut out = Vec::with_capacity(2048);
    for (db_idx, slot) in ks.dbs.iter().enumerate() {
        let live: Vec<(&Vec<u8>, &Entry)> = slot
            .entries
            .iter()
            .filter(|(_, e)| !ks.is_expired_at(e.expires_at_ms))
            .collect();
        if live.is_empty() {
            continue;
        }
        out.extend_from_slice(&encode_command_vecs(&[
            b"SELECT".to_vec(),
            format!("{db_idx}").into_bytes(),
        ]));
        for (key, entry) in live {
            match &entry.value {
                Value::String(b) => {
                    out.extend_from_slice(&encode_command_vecs(&[
                        b"SET".to_vec(),
                        key.clone(),
                        b.clone(),
                    ]));
                }
                Value::Hash(m) if !m.is_empty() => {
                    let mut cmd = vec![b"HSET".to_vec(), key.clone()];
                    for (fk, fv) in m {
                        cmd.push(fk.clone());
                        cmd.push(fv.clone());
                    }
                    out.extend_from_slice(&encode_command_vecs(&cmd));
                }
                Value::List(l) if !l.is_empty() => {
                    let mut cmd = vec![b"RPUSH".to_vec(), key.clone()];
                    for item in l {
                        cmd.push(item.clone());
                    }
                    out.extend_from_slice(&encode_command_vecs(&cmd));
                }
                Value::Set(s) if !s.is_empty() => {
                    let mut cmd = vec![b"SADD".to_vec(), key.clone()];
                    for item in s {
                        cmd.push(item.clone());
                    }
                    out.extend_from_slice(&encode_command_vecs(&cmd));
                }
                Value::ZSet(z) if !z.is_empty() => {
                    let mut cmd = vec![b"ZADD".to_vec(), key.clone()];
                    for (sc, m) in &z.ordered {
                        cmd.push(format_score(*sc).into_bytes());
                        cmd.push(m.clone());
                    }
                    out.extend_from_slice(&encode_command_vecs(&cmd));
                }
                Value::Stream(st) => {
                    for ent in &st.entries {
                        let mut cmd = vec![
                            b"XADD".to_vec(),
                            key.clone(),
                            ent.id.format_id().into_bytes(),
                        ];
                        for (fk, fv) in &ent.fields {
                            cmd.push(fk.clone());
                            cmd.push(fv.clone());
                        }
                        out.extend_from_slice(&encode_command_vecs(&cmd));
                    }
                    for g in st.groups.values() {
                        out.extend_from_slice(&encode_command_vecs(&[
                            b"XGROUP".to_vec(),
                            b"CREATE".to_vec(),
                            key.clone(),
                            g.name.as_bytes().to_vec(),
                            g.last_delivered_id.format_id().into_bytes(),
                            b"MKSTREAM".to_vec(),
                        ]));
                    }
                }
                Value::HyperLogLog(h) => {
                    // Store exact HLL register payload via internal restore command
                    out.extend_from_slice(&encode_command_vecs(&[
                        b"PFRESTORE".to_vec(),
                        key.clone(),
                        h.regs.clone(),
                    ]));
                }
                _ => {}
            }
            if let Some(exp) = entry.expires_at_ms {
                out.extend_from_slice(&encode_command_vecs(&[
                    b"PEXPIREAT".to_vec(),
                    key.clone(),
                    format!("{exp}").into_bytes(),
                ]));
            }
        }
    }
    out
}

/// Parse all complete RESP commands from an AOF buffer, stopping cleanly at any truncated tail
/// (crash-safe power-loss recovery!). Returns `(commands, truncated_tail_bytes)`.
pub fn parse_aof_commands(raw: &[u8]) -> (Vec<Vec<Vec<u8>>>, usize) {
    let mut buf = raw.to_vec();
    let mut cmds = Vec::new();
    while !buf.is_empty() {
        match pop_client_command(&mut buf) {
            Ok(Some(argv)) => {
                if !argv.is_empty() {
                    cmds.push(argv);
                }
            }
            Ok(None) | Err(_) => break,
        }
    }
    (cmds, buf.len())
}
