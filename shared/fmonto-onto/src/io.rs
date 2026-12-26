//! Zero-dependency lossless JSON Lines, N-Quads export, and D31 record bridge (`DESIGN.ko.md` §5.4).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::ops::{Bound, ControlFlow};

use fmonto::{Cipher, Env};

use crate::codec::{decode_ov, decode_term_val};
use crate::query::OntoStore;
use crate::{Fact, FactKey, Granularity, OntoError, Origin, ScanQuery, TermId, TermMeta, TermVal, TBL_TERM};

fn push_u64(out: &mut String, mut n: u64) {
    let (mut buf, mut i) = ([0u8; 20], 20);
    loop { i -= 1; buf[i] = b'0' + (n % 10) as u8; n /= 10; if n == 0 { break; } }
    out.push_str(core::str::from_utf8(&buf[i..]).unwrap());
}
fn push_i64(out: &mut String, n: i64) { if n < 0 { out.push('-'); push_u64(out, n.unsigned_abs()); } else { push_u64(out, n as u64); } }
fn push_kv_u(out: &mut String, k: &str, v: u64) { out.push_str(k); push_u64(out, v); }
fn push_kv_i(out: &mut String, k: &str, v: i64) { out.push_str(k); push_i64(out, v); }

pub fn export_jsonl<E: Env, C: Cipher, W: Write>(onto: &mut OntoStore<E, C>, out: &mut W) -> Result<(), OntoError> {
    let (mut terms, mut line) = (Vec::new(), String::with_capacity(128));
    onto.store_mut().scan(TBL_TERM, Bound::Unbounded, Bound::Unbounded, |k, v| {
        if let Ok((id, _)) = decode_ov(k) { if let Ok(m) = decode_term_val(id, v) { terms.push(m); } }
        ControlFlow::Continue(())
    })?;
    for m in &terms {
        let (ktag, vstr) = format_term_val(&m.val);
        line.clear(); push_kv_u(&mut line, "{\"t\":\"term\",\"id\":", m.id);
        line.push_str(",\"k\":\""); line.push_str(ktag); line.push_str("\",\"v\":\""); line.push_str(&escape_json(&vstr));
        push_kv_u(&mut line, "\",\"dg\":", m.def_graph); push_kv_i(&mut line, ",\"dd\":", m.def_detail); line.push_str("}\n");
        let _ = out.write_str(&line);
    }
    let all = onto.scan(&ScanQuery { include_inferred: false, granularity: Granularity::Occurrence, include_closed: true, limit: usize::MAX, ..ScanQuery::default() })?;
    for r in &all.rows {
        line.clear(); push_kv_u(&mut line, "{\"t\":\"fact\",\"g\":", r.graph.unwrap_or(0));
        push_kv_u(&mut line, ",\"s\":", r.s); push_kv_u(&mut line, ",\"p\":", r.p); push_kv_u(&mut line, ",\"o\":", r.o);
        push_kv_i(&mut line, ",\"d\":", r.detail); push_kv_u(&mut line, ",\"c\":", r.closed);
        push_kv_u(&mut line, ",\"or\":", r.origin as u64); push_kv_u(&mut line, ",\"r\":", r.rule.unwrap_or(0)); line.push_str("}\n");
        let _ = out.write_str(&line);
    }
    Ok(())
}

pub fn import_jsonl<E: Env, C: Cipher>(onto: &mut OntoStore<E, C>, input: &str) -> Result<u64, OntoError> {
    let (mut terms, mut facts) = (Vec::new(), Vec::new());
    for line in input.lines().map(str::trim_ascii).filter(|l| !l.is_empty()) {
        match json_str(line, "\"t\":").as_deref() {
            Some("term") => {
                let id = json_u64(line, "\"id\":").ok_or(OntoError::Codec("jsonl term id"))?;
                let k = json_str(line, "\"k\":").ok_or(OntoError::Codec("jsonl term k"))?;
                let v = json_str(line, "\"v\":").ok_or(OntoError::Codec("jsonl term v"))?;
                terms.push(TermMeta { id, val: parse_term_val(&k, &v)?, def_graph: json_u64(line, "\"dg\":").unwrap_or(0), def_detail: json_i64(line, "\"dd\":").unwrap_or(0) });
            }
            Some("fact") => {
                let g = json_u64(line, "\"g\":").ok_or(OntoError::Codec("jsonl g"))?;
                let s = json_u64(line, "\"s\":").ok_or(OntoError::Codec("jsonl s"))?;
                let p = json_u64(line, "\"p\":").ok_or(OntoError::Codec("jsonl p"))?;
                let o = json_u64(line, "\"o\":").ok_or(OntoError::Codec("jsonl o"))?;
                let r = json_u64(line, "\"r\":").unwrap_or(0);
                facts.push(Fact {
                    key: FactKey { g, s, p, o, detail: json_i64(line, "\"d\":").unwrap_or(0), closed: json_u64(line, "\"c\":").unwrap_or(0) },
                    origin: Origin::from_u8(json_u64(line, "\"or\":").unwrap_or(0) as u8).unwrap_or(Origin::Extracted),
                    rule: (r != 0).then_some(r),
                });
            }
            _ => return Err(OntoError::Codec("unknown jsonl record")),
        }
    }
    onto.bulk_import(&terms, &facts, b"onto:import_jsonl")
}

pub fn export_nquads<E: Env, C: Cipher, W: Write>(onto: &mut OntoStore<E, C>, out: &mut W) -> Result<(), OntoError> {
    let mut terms: Vec<(TermId, TermVal)> = Vec::new();
    onto.store_mut().scan(TBL_TERM, Bound::Unbounded, Bound::Unbounded, |k, v| {
        if let Ok((id, _)) = decode_ov(k) {
            if let Ok(m) = decode_term_val(id, v) { terms.push((id, m.val)); }
        }
        ControlFlow::Continue(())
    })?;
    let lookup = |id: TermId| terms.binary_search_by_key(&id, |(k, _)| *k).ok().map(|i| &terms[i].1);
    let all = onto.scan(&ScanQuery { include_inferred: false, granularity: Granularity::Occurrence, include_closed: false, limit: usize::MAX, ..ScanQuery::default() })?;
    let mut line = String::with_capacity(128);
    for r in &all.rows {
        let g = r.graph.unwrap_or(0);
        line.clear();
        fmt_nq_iri(&mut line, lookup(r.s), r.s); line.push(' ');
        fmt_nq_iri(&mut line, lookup(r.p), r.p); line.push(' ');
        fmt_nq_obj(&mut line, lookup(r.o), r.o); line.push(' ');
        fmt_nq_iri(&mut line, lookup(g), g); line.push_str(" .\n");
        let _ = out.write_str(&line);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct D31Node { pub id: String, pub kind: String, pub name: String, pub path: String, pub line: i64, pub origin: String, pub detail: String, pub last: i64 }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct D31Edge { pub src: String, pub rel: String, pub dst: String, pub path: String, pub line: i64, pub origin: String, pub rule: String }

pub fn parse_d31_node(line: &str) -> Result<D31Node, OntoError> {
    Ok(D31Node {
        id: json_str(line, "\"id\":").ok_or(OntoError::Codec("d31 node id"))?,
        kind: json_str(line, "\"kind\":").unwrap_or_default(), name: json_str(line, "\"name\":").unwrap_or_default(),
        path: json_str(line, "\"path\":").unwrap_or_default(), line: json_i64(line, "\"line\":").unwrap_or(0),
        origin: json_str(line, "\"origin\":").unwrap_or_default(), detail: json_str(line, "\"detail\":").unwrap_or_default(),
        last: json_i64(line, "\"last\":").unwrap_or(0),
    })
}

pub fn parse_d31_edge(line: &str) -> Result<D31Edge, OntoError> {
    Ok(D31Edge {
        src: json_str(line, "\"src\":").ok_or(OntoError::Codec("d31 edge src"))?,
        rel: json_str(line, "\"rel\":").ok_or(OntoError::Codec("d31 edge rel"))?,
        dst: json_str(line, "\"dst\":").ok_or(OntoError::Codec("d31 edge dst"))?,
        path: json_str(line, "\"path\":").unwrap_or_default(), line: json_i64(line, "\"line\":").unwrap_or(0),
        origin: json_str(line, "\"origin\":").unwrap_or_default(), rule: json_str(line, "\"rule\":").unwrap_or_default(),
    })
}

fn format_term_val(v: &TermVal) -> (&'static str, String) {
    let mut s = String::new();
    match v {
        TermVal::Entity(x) => ("e", x.clone()), TermVal::Str(x) => ("s", x.clone()),
        TermVal::Int(n) => { push_i64(&mut s, *n); ("i", s) }
        TermVal::Bool(b) => ("b", String::from(if *b { "1" } else { "0" })),
        TermVal::Timestamp(ms) => { push_i64(&mut s, *ms); ("t", s) }
        TermVal::Bytes(b) => ("x", hex_encode(b)),
    }
}

fn parse_term_val(k: &str, v: &str) -> Result<TermVal, OntoError> {
    match k {
        "e" => Ok(TermVal::Entity(String::from(v))), "s" => Ok(TermVal::Str(String::from(v))),
        "i" => Ok(TermVal::Int(v.parse().map_err(|_| OntoError::Codec("int"))?)),
        "b" => Ok(TermVal::Bool(v == "1" || v == "true")),
        "t" => Ok(TermVal::Timestamp(v.parse().map_err(|_| OntoError::Codec("ts"))?)),
        "x" => Ok(TermVal::Bytes(hex_decode(v)?)),
        _ => Err(OntoError::Codec("kind")),
    }
}

fn fmt_nq_iri(out: &mut String, v: Option<&TermVal>, id: TermId) {
    match v {
        Some(TermVal::Entity(s)) => { out.push_str("<urn:fmonto:"); escape_iri_into(out, s); out.push('>'); }
        _ => { out.push_str("<urn:fmonto:id:"); push_u64(out, id); out.push('>'); }
    }
}

fn fmt_nq_obj(out: &mut String, v: Option<&TermVal>, id: TermId) {
    match v {
        Some(TermVal::Entity(_)) | None => fmt_nq_iri(out, v, id),
        Some(TermVal::Str(s)) => { out.push('"'); out.push_str(&escape_json(s)); out.push('"'); }
        Some(TermVal::Int(n)) => { out.push('"'); push_i64(out, *n); out.push_str("\"^^<http://www.w3.org/2001/XMLSchema#integer>"); }
        Some(TermVal::Bool(b)) => { out.push('"'); out.push_str(if *b { "true" } else { "false" }); out.push_str("\"^^<http://www.w3.org/2001/XMLSchema#boolean>"); }
        Some(TermVal::Timestamp(ms)) => { out.push('"'); push_i64(out, *ms); out.push_str("\"^^<urn:fmonto:timestampMs>"); }
        Some(TermVal::Bytes(b)) => { out.push('"'); out.push_str(&hex_encode(b)); out.push_str("\"^^<http://www.w3.org/2001/XMLSchema#hexBinary>"); }
    }
}

const HEX_U: &[u8; 16] = b"0123456789ABCDEF";
fn escape_iri_into(out: &mut String, s: &str) {
    for b in s.bytes() {
        if b <= 0x20 || matches!(b, b'<' | b'>' | b'"' | b'{' | b'}' | b'|' | b'^' | b'`' | b'\\') {
            out.push('%'); out.push(HEX_U[(b >> 4) as usize] as char); out.push(HEX_U[(b & 0xF) as usize] as char);
        } else { out.push(b as char); }
    }
}

pub fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"), '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let x = c as u32;
                out.push_str("\\u00"); out.push(HEX_U[((x >> 4) & 0xF) as usize] as char); out.push(HEX_U[(x & 0xF) as usize] as char);
            }
            c => out.push(c),
        }
    }
    out
}

pub fn json_str(line: &str, key: &str) -> Option<String> {
    let rest = line[find_json_field(line, key)?..].trim_ascii_start();
    let bytes = rest.as_bytes();
    if bytes.first() != Some(&b'"') { return None; }
    let (mut out, mut i) = (String::new(), 1);
    while i < bytes.len() {
        if bytes[i] == b'"' { return Some(out); }
        if bytes[i] == b'\\' {
            i += 1;
            match *bytes.get(i)? {
                b'"' => out.push('"'), b'\\' => out.push('\\'), b'/' => out.push('/'),
                b'n' => out.push('\n'), b'r' => out.push('\r'), b't' => out.push('\t'),
                b'b' => out.push('\x08'), b'f' => out.push('\x0C'),
                b'u' => {
                    let code = u32::from_str_radix(core::str::from_utf8(bytes.get(i + 1..i + 5)?).ok()?, 16).ok()?;
                    if let Some(c) = char::from_u32(code) { out.push(c); }
                    i += 4;
                }
                c => out.push(c as char),
            }
            i += 1;
        } else {
            let ch = rest[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

pub fn json_i64(line: &str, key: &str) -> Option<i64> {
    let rest = line[find_json_field(line, key)?..].trim_ascii_start();
    let end = rest.bytes().position(|b| !(b.is_ascii_digit() || b == b'-')).unwrap_or(rest.len());
    rest[..end].parse::<i64>().ok()
}

pub fn json_u64(line: &str, key: &str) -> Option<u64> { json_i64(line, key).and_then(|v| u64::try_from(v).ok()) }

fn find_json_field(line: &str, key: &str) -> Option<usize> {
    let (bytes, mut in_str, mut esc, mut i) = (line.as_bytes(), false, false, 0);
    while i < bytes.len() {
        let b = bytes[i];
        if esc { esc = false; }
        else if in_str { if b == b'\\' { esc = true; } else if b == b'"' { in_str = false; } }
        else if b == b'"' {
            if line[i..].starts_with(key) { return Some(i + key.len()); }
            in_str = true;
        }
        i += 1;
    }
    None
}

fn hex_encode(b: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(b.len() * 2);
    for &x in b { out.push(H[(x >> 4) as usize] as char); out.push(H[(x & 0xF) as usize] as char); }
    out
}

fn hex_decode(s: &str) -> Result<Vec<u8>, OntoError> {
    if s.len() % 2 != 0 { return Err(OntoError::Codec("odd hex")); }
    let (mut out, b) = (Vec::with_capacity(s.len() / 2), s.as_bytes());
    for i in (0..b.len()).step_by(2) {
        let hi = (b[i] as char).to_digit(16).ok_or(OntoError::Codec("hex"))?;
        let lo = (b[i + 1] as char).to_digit(16).ok_or(OntoError::Codec("hex"))?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}
