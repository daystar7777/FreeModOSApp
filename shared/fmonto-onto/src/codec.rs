//! Order-preserving varint (`OrderVarint`, 1–9 bytes) and key/value codecs for all 9 tables.

use alloc::string::String;
use alloc::vec::Vec;

use crate::{
    ChangeEntry, ChangeKind, Fact, FactKey, GraphId, OntoError, Origin, TermId, TermMeta, TermVal,
    ValKind,
};

/// Encodes `u64` into 1–9 bytes preserving unsigned order under lexicographic byte comparison.
pub fn encode_ov(v: u64, out: &mut Vec<u8>) {
    if v <= 239 { out.push(v as u8); }
    else if v <= 2_287 { let x = v - 240; out.extend_from_slice(&[0xF0 + (x >> 8) as u8, (x & 0xFF) as u8]); }
    else if v <= 67_823 { let x = ((v - 2_288) as u16).to_be_bytes(); out.extend_from_slice(&[0xF8, x[0], x[1]]); }
    else {
        let (b, tail) = (v.to_be_bytes(), (8 - (v.leading_zeros() / 8) as usize).max(3));
        out.push(0xF6 + tail as u8);
        out.extend_from_slice(&b[8 - tail..8]);
    }
}

/// Decodes one `OrderVarint`, returning `(value, bytes_consumed)`.
pub fn decode_ov(inp: &[u8]) -> Result<(u64, usize), OntoError> {
    let b0 = *inp.first().ok_or(OntoError::Codec("truncated ov"))?;
    if b0 <= 0xEF { return Ok((u64::from(b0), 1)); }
    if b0 <= 0xF7 {
        let b1 = *inp.get(1).ok_or(OntoError::Codec("truncated ov2"))?;
        return Ok((240 + (u64::from(b0 - 0xF0) << 8) + u64::from(b1), 2));
    }
    if b0 == 0xF8 {
        if inp.len() < 3 { return Err(OntoError::Codec("truncated ov3")); }
        return Ok((2_288 + u64::from(u16::from_be_bytes([inp[1], inp[2]])), 3));
    }
    if b0 > 0xFE { return Err(OntoError::Codec("invalid ov tag")); }
    let tail = (b0 - 0xF6) as usize;
    if inp.len() < 1 + tail { return Err(OntoError::Codec("truncated ovN")); }
    let mut buf = [0u8; 8];
    buf[8 - tail..].copy_from_slice(&inp[1..1 + tail]);
    Ok((u64::from_be_bytes(buf), 1 + tail))
}

#[inline] pub const fn zigzag_encode(x: i64) -> u64 { ((x << 1) ^ (x >> 63)) as u64 }
#[inline] pub const fn zigzag_decode(u: u64) -> i64 { ((u >> 1) as i64) ^ (-((u & 1) as i64)) }
#[inline] pub const fn i64_to_ordered(x: i64) -> u64 { (x as u64) ^ (1u64 << 63) }
#[inline] pub const fn ordered_to_i64(u: u64) -> i64 { (u ^ (1u64 << 63)) as i64 }

pub fn next_prefix(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut out = prefix.to_vec();
    while let Some(last) = out.last_mut() { if *last < 0xFF { *last += 1; return Some(out); } out.pop(); }
    None
}
#[inline] pub const fn pack_rel(g: GraphId, detail: i64, def_graph: GraphId, def_detail: i64) -> (u64, u64) {
    if def_graph != 0 && g == def_graph { (0, zigzag_encode(detail.wrapping_sub(def_detail))) } else { (g, zigzag_encode(detail)) }
}
#[inline] pub const fn unpack_rel(g_rel: u64, d_rel: u64, def_graph: GraphId, def_detail: i64) -> (GraphId, i64) {
    if g_rel == 0 && def_graph != 0 { (def_graph, def_detail.wrapping_add(zigzag_decode(d_rel))) } else { (g_rel, zigzag_decode(d_rel)) }
}
pub fn encode_term_key(id: TermId) -> Vec<u8> { let mut k = Vec::with_capacity(9); encode_ov(id, &mut k); k }

pub fn encode_raw_val(val: &TermVal, out: &mut Vec<u8>) {
    match val {
        TermVal::Entity(s) | TermVal::Str(s) => out.extend_from_slice(s.as_bytes()),
        TermVal::Int(n) | TermVal::Timestamp(n) => out.extend_from_slice(&i64_to_ordered(*n).to_be_bytes()),
        TermVal::Bool(b) => out.push(u8::from(*b)),
        TermVal::Bytes(b) => out.extend_from_slice(b),
    }
}

pub fn decode_raw_val(kind: ValKind, raw: &[u8]) -> Result<TermVal, OntoError> {
    let as_i64 = |r: &[u8]| -> Result<i64, OntoError> {
        let arr: [u8; 8] = r.try_into().map_err(|_| OntoError::Codec("i64 len"))?;
        Ok(ordered_to_i64(u64::from_be_bytes(arr)))
    };
    match kind {
        ValKind::Entity => Ok(TermVal::Entity(String::from_utf8(raw.to_vec()).map_err(|_| OntoError::Codec("utf8"))?)),
        ValKind::String => Ok(TermVal::Str(String::from_utf8(raw.to_vec()).map_err(|_| OntoError::Codec("utf8"))?)),
        ValKind::Int64 => Ok(TermVal::Int(as_i64(raw)?)),
        ValKind::Bool => if raw.len() == 1 { Ok(TermVal::Bool(raw[0] != 0)) } else { Err(OntoError::Codec("bool")) },
        ValKind::TimestampMs => Ok(TermVal::Timestamp(as_i64(raw)?)),
        ValKind::Bytes => Ok(TermVal::Bytes(raw.to_vec())),
    }
}

pub fn encode_term_val(meta: &TermMeta) -> Vec<u8> {
    let mut v = Vec::with_capacity(24);
    v.push(meta.val.kind() as u8);
    encode_ov(meta.def_graph, &mut v);
    encode_ov(zigzag_encode(meta.def_detail), &mut v);
    encode_raw_val(&meta.val, &mut v);
    v
}

pub fn decode_term_val(id: TermId, raw: &[u8]) -> Result<TermMeta, OntoError> {
    let kind = ValKind::from_u8(*raw.first().ok_or(OntoError::Codec("empty term"))?)
        .ok_or(OntoError::Codec("bad term kind"))?;
    let (def_graph, n1) = decode_ov(&raw[1..])?;
    let (d_zz, n2) = decode_ov(&raw[1 + n1..])?;
    Ok(TermMeta { id, val: decode_raw_val(kind, &raw[1 + n1 + n2..])?, def_graph, def_detail: zigzag_decode(d_zz) })
}

pub fn encode_text_key(val: &TermVal) -> Vec<u8> { let mut k = Vec::with_capacity(32); k.push(val.kind() as u8); encode_raw_val(val, &mut k); k }
fn encode_6(vals: [u64; 6]) -> Vec<u8> { let mut k = Vec::with_capacity(24); for x in vals { encode_ov(x, &mut k); } k }
fn decode_6(raw: &[u8]) -> Result<[u64; 6], OntoError> {
    let (mut i, mut vals) = (0, [0u64; 6]);
    for slot in &mut vals { let (v, n) = decode_ov(&raw[i..])?; *slot = v; i += n; }
    if i != raw.len() { return Err(OntoError::Codec("trailing key bytes")); }
    Ok(vals)
}

pub fn encode_spo_key(s: TermId, p: TermId, o: TermId, gr: u64, dr: u64, cl: u64) -> Vec<u8> { encode_6([s, p, o, gr, dr, cl]) }
pub fn decode_spo_key(raw: &[u8]) -> Result<(TermId, TermId, TermId, u64, u64, u64), OntoError> { let a = decode_6(raw)?; Ok((a[0], a[1], a[2], a[3], a[4], a[5])) }
pub fn encode_pos_key(p: TermId, o: TermId, s: TermId, gr: u64, dr: u64, cl: u64) -> Vec<u8> { encode_6([p, o, s, gr, dr, cl]) }
pub fn decode_pos_key(raw: &[u8]) -> Result<(TermId, TermId, TermId, u64, u64, u64), OntoError> { decode_spo_key(raw) }

pub fn encode_spo_val(origin: Origin, rule: Option<TermId>) -> Vec<u8> {
    if origin == Origin::Extracted && rule.is_none() { return Vec::new(); }
    let mut v = Vec::with_capacity(10);
    v.push((origin as u8) | if rule.is_some() { 0x80 } else { 0 });
    if let Some(r) = rule { encode_ov(r, &mut v); }
    v
}

pub fn decode_spo_val(raw: &[u8]) -> Result<(Origin, Option<TermId>), OntoError> {
    if raw.is_empty() { return Ok((Origin::Extracted, None)); }
    let origin = Origin::from_u8(raw[0] & 0x7F).ok_or(OntoError::Codec("bad origin"))?;
    let rule = if (raw[0] & 0x80) != 0 {
        let (r, n) = decode_ov(&raw[1..])?;
        if 1 + n != raw.len() { return Err(OntoError::Codec("trailing rule")); }
        Some(r)
    } else { None };
    Ok((origin, rule))
}

pub fn encode_gs_key(g: GraphId, s: TermId) -> Vec<u8> { let mut k = Vec::with_capacity(16); encode_ov(g, &mut k); encode_ov(s, &mut k); k }
pub fn decode_gs_key(raw: &[u8]) -> Result<(GraphId, TermId), OntoError> {
    let (g, n1) = decode_ov(raw)?; let (s, n2) = decode_ov(&raw[n1..])?;
    if n1 + n2 != raw.len() { return Err(OntoError::Codec("trailing gs")); }
    Ok((g, s))
}

pub fn ascii_fold(s: &str) -> Vec<u8> { s.bytes().map(|b| b.to_ascii_lowercase()).collect() }

pub fn encode_name_key(text: &str, id: TermId) -> Vec<u8> {
    let mut folded = ascii_fold(text);
    folded.truncate(960);
    for b in &mut folded { if *b == 0 { *b = b' '; } }
    folded.push(0);
    encode_ov(id, &mut folded);
    folded
}

pub fn decode_name_key(raw: &[u8]) -> Result<(&[u8], TermId), OntoError> {
    let sep = raw.iter().position(|&b| b == 0).ok_or(OntoError::Codec("name sep"))?;
    let (id, n) = decode_ov(&raw[sep + 1..])?;
    if sep + 1 + n != raw.len() { return Err(OntoError::Codec("trailing name")); }
    Ok((&raw[..sep], id))
}

pub fn encode_time_key(p: TermId, ts_ms: i64, s: TermId, g: GraphId, detail: i64) -> Vec<u8> {
    let mut k = Vec::with_capacity(28);
    encode_ov(p, &mut k);
    k.extend_from_slice(&(!i64_to_ordered(ts_ms)).to_be_bytes());
    for x in [s, g, zigzag_encode(detail)] { encode_ov(x, &mut k); }
    k
}

pub fn decode_time_key(raw: &[u8]) -> Result<(TermId, i64, TermId, GraphId, i64), OntoError> {
    let (p, n1) = decode_ov(raw)?;
    if raw.len() < n1 + 8 { return Err(OntoError::Codec("time short")); }
    let ts = ordered_to_i64(!u64::from_be_bytes(raw[n1..n1 + 8].try_into().unwrap()));
    let (mut i, mut tail) = (n1 + 8, [0u64; 3]);
    for slot in &mut tail { let (v, n) = decode_ov(&raw[i..])?; *slot = v; i += n; }
    if i != raw.len() { return Err(OntoError::Codec("trailing time")); }
    Ok((p, ts, tail[0], tail[1], zigzag_decode(tail[2])))
}

pub fn encode_commit_key(commit_no: u64) -> [u8; 8] { commit_no.to_be_bytes() }

pub fn encode_commit_val(utc_ms: u64, clock_ok: bool, uid: Option<u64>, req: &[u8], changes: &[ChangeEntry]) -> Vec<u8> {
    let mut v = Vec::with_capacity(32 + req.len() + changes.len() * 16);
    v.extend_from_slice(&utc_ms.to_be_bytes());
    v.push(u8::from(clock_ok) | if uid.is_some() { 2 } else { 0 });
    encode_ov(uid.unwrap_or(0), &mut v);
    encode_ov(req.len() as u64, &mut v);
    v.extend_from_slice(req);
    encode_ov(changes.len() as u64, &mut v);
    for c in changes {
        v.push(c.kind as u8);
        encode_ov(c.g, &mut v);
        if let Some(f) = c.fact {
            for x in [f.key.s, f.key.p, f.key.o, zigzag_encode(f.key.detail), f.key.closed] { encode_ov(x, &mut v); }
            v.push(f.origin as u8);
            encode_ov(f.rule.unwrap_or(0), &mut v);
        }
    }
    v
}

pub struct DecodedCommit {
    pub commit_no: u64, pub utc_ms: u64, pub clock_ok: bool, pub uid: Option<u64>,
    pub request: Vec<u8>, pub changes: Vec<ChangeEntry>,
}

pub fn decode_commit_val(commit_no: u64, raw: &[u8]) -> Result<DecodedCommit, OntoError> {
    if raw.len() < 9 { return Err(OntoError::Codec("commit short")); }
    let utc_ms = u64::from_be_bytes(raw[0..8].try_into().unwrap());
    let flags = raw[8];
    let mut i = 9;
    let next_ov = |raw: &[u8], i: &mut usize| -> Result<u64, OntoError> {
        let (v, n) = decode_ov(&raw[*i..])?; *i += n; Ok(v)
    };
    let uid_v = next_ov(raw, &mut i)?;
    let rlen = next_ov(raw, &mut i)? as usize;
    if raw.len() < i + rlen { return Err(OntoError::Codec("commit req")); }
    let request = raw[i..i + rlen].to_vec();
    i += rlen;
    let cnt = next_ov(raw, &mut i)?;
    let mut changes = Vec::with_capacity(cnt.min(4096) as usize);
    for _ in 0..cnt {
        let kind = ChangeKind::from_u8(*raw.get(i).ok_or(OntoError::Codec("ctag"))?)
            .ok_or(OntoError::Codec("ckind"))?;
        i += 1;
        let g = next_ov(raw, &mut i)?;
        let fact = if kind.has_fact() {
            let (s, p, o, d, closed) = (next_ov(raw, &mut i)?, next_ov(raw, &mut i)?,
                next_ov(raw, &mut i)?, next_ov(raw, &mut i)?, next_ov(raw, &mut i)?);
            let origin = Origin::from_u8(*raw.get(i).ok_or(OntoError::Codec("corig"))?)
                .ok_or(OntoError::Codec("corig"))?;
            i += 1;
            let r = next_ov(raw, &mut i)?;
            Some(Fact { key: FactKey { g, s, p, o, detail: zigzag_decode(d), closed }, origin, rule: (r != 0).then_some(r) })
        } else { None };
        changes.push(ChangeEntry { commit_no, kind, g, fact });
    }
    Ok(DecodedCommit { commit_no, utc_ms, clock_ok: (flags & 1) != 0, uid: ((flags & 2) != 0).then_some(uid_v), request, changes })
}
