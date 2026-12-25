//! Standards-compliant ZIP reader & writer for OOXML (`.docx`, `.xlsx`, `.pptx`) and archives.
//! Strictly heap-allocated and bounded against ZIP bombs / path traversal.

use alloc::{format, string::String, vec::Vec};

use crate::deflate::{crc32, deflate_raw_heap, inflate_raw};

const ZIP_LOCAL_SIG: u32 = 0x0403_4B50;
const ZIP_CENTRAL_SIG: u32 = 0x0201_4B50;
const ZIP_EOCD_SIG: u32 = 0x0605_4B50;
const ZIP_METHOD_STORE: u16 = 0;
const ZIP_METHOD_DEFLATE: u16 = 8;
const ZIP_FLAG_UTF8: u16 = 1 << 11;

pub const MAX_ZIP_ENTRIES: usize = 2048;
pub const MAX_ENTRY_UNCOMPRESSED: usize = 16 * 1024 * 1024;
pub const MAX_TOTAL_UNCOMPRESSED: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipMethod {
    Store,
    Deflate,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
    pub crc32: u32,
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn normalize_zip_path(raw: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split(|c| c == '/' || c == '\\') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains('\0') {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

/// Parse a ZIP archive (supports Central Directory + Store/Deflate + Data Descriptor fallback).
pub fn parse_zip(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    if bytes.len() < 22 {
        return Err(String::from("ZIP too short"));
    }
    // Find EOCD scanning backward from end (up to 65 KiB comment)
    let min_eocd = bytes.len().saturating_sub(22 + 65_535);
    let mut eocd_pos = None;
    let mut i = bytes.len() - 22;
    loop {
        if read_u32_le(bytes, i) == Some(ZIP_EOCD_SIG) {
            eocd_pos = Some(i);
            break;
        }
        if i == min_eocd {
            break;
        }
        i -= 1;
    }
    let eocd = eocd_pos.ok_or_else(|| String::from("ZIP EOCD not found"))?;
    let total_entries = read_u16_le(bytes, eocd + 10).unwrap_or(0) as usize;
    let cd_size = read_u32_le(bytes, eocd + 12).unwrap_or(0) as usize;
    let cd_off = read_u32_le(bytes, eocd + 16).unwrap_or(0) as usize;

    if total_entries > MAX_ZIP_ENTRIES {
        return Err(format!("ZIP exceeds entry limit ({total_entries})"));
    }
    let cd_end = cd_off
        .checked_add(cd_size)
        .ok_or_else(|| String::from("ZIP central directory overflow"))?;
    if cd_end > bytes.len() {
        return Err(String::from("ZIP central directory out of bounds"));
    }

    let mut out = Vec::with_capacity(total_entries.min(64));
    let mut total_unpacked = 0usize;
    let mut pos = cd_off;

    for _ in 0..total_entries {
        if pos + 46 > cd_end || read_u32_le(bytes, pos) != Some(ZIP_CENTRAL_SIG) {
            break;
        }
        let method = read_u16_le(bytes, pos + 10).unwrap_or(0);
        let expected_crc = read_u32_le(bytes, pos + 16).unwrap_or(0);
        let comp_size = read_u32_le(bytes, pos + 20).unwrap_or(0) as usize;
        let raw_size = read_u32_le(bytes, pos + 24).unwrap_or(0) as usize;
        let name_len = read_u16_le(bytes, pos + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(bytes, pos + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(bytes, pos + 32).unwrap_or(0) as usize;
        let local_off = read_u32_le(bytes, pos + 42).unwrap_or(0) as usize;

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let next_pos = name_end + extra_len + comment_len;
        if next_pos > cd_end {
            return Err(String::from("ZIP central directory truncated"));
        }
        let raw_name = core::str::from_utf8(&bytes[name_start..name_end])
            .unwrap_or("")
            .trim_end_matches('/');
        pos = next_pos;

        if raw_name.is_empty() || bytes[name_end.saturating_sub(1)] == b'/' {
            continue;
        }
        let Some(name) = normalize_zip_path(raw_name) else {
            continue;
        };
        if raw_size > MAX_ENTRY_UNCOMPRESSED || total_unpacked + raw_size > MAX_TOTAL_UNCOMPRESSED {
            return Err(format!("ZIP entry '{name}' exceeds safety size limit"));
        }

        // Read Local File Header to locate exact payload start
        if local_off + 30 > bytes.len() || read_u32_le(bytes, local_off) != Some(ZIP_LOCAL_SIG) {
            return Err(format!("ZIP bad local header for '{name}'"));
        }
        let l_name_len = read_u16_le(bytes, local_off + 26).unwrap_or(0) as usize;
        let l_extra_len = read_u16_le(bytes, local_off + 28).unwrap_or(0) as usize;
        let data_start = local_off + 30 + l_name_len + l_extra_len;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or_else(|| String::from("ZIP payload overflow"))?;
        if data_end > bytes.len() {
            return Err(format!("ZIP truncated payload for '{name}'"));
        }
        let payload = &bytes[data_start..data_end];

        let decoded = match method {
            ZIP_METHOD_STORE => payload.to_vec(),
            ZIP_METHOD_DEFLATE => inflate_raw(payload, MAX_ENTRY_UNCOMPRESSED)?,
            other => return Err(format!("ZIP unsupported method {other} for '{name}'")),
        };
        let actual_crc = crc32(&decoded);
        if expected_crc != 0 && actual_crc != expected_crc {
            return Err(format!("ZIP CRC mismatch for '{name}'"));
        }
        total_unpacked += decoded.len();
        out.push(ZipEntry {
            name,
            data: decoded,
            crc32: actual_crc,
        });
    }

    Ok(out)
}

/// Lookup an entry inside parsed ZIP entries (normalizes leading slashes, case-insensitive fallback).
pub fn zip_find<'a>(entries: &'a [ZipEntry], path: &str) -> Option<&'a [u8]> {
    let target = path.trim_start_matches('/').replace('\\', "/");
    if let Some(e) = entries.iter().find(|e| e.name == target) {
        return Some(&e.data);
    }
    entries
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(&target))
        .map(|e| e.data.as_slice())
}

struct CentralRec {
    name: Vec<u8>,
    method: u16,
    crc: u32,
    comp_size: u32,
    raw_size: u32,
    local_offset: u32,
}

/// Write a standards-compliant ZIP archive (UTF-8 flag, IEEE CRC32, Store/Deflate, full CD + EOCD).
pub fn write_zip(entries: &[(&str, &[u8], ZipMethod)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::with_capacity(entries.len());

    let dos_time: u16 = 0x0000;
    let dos_date: u16 = ((2026 - 1980) << 9) | (1 << 5) | 1;

    for &(name, raw, req_method) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32(raw);

        let (method, payload): (u16, Vec<u8>) = match req_method {
            ZipMethod::Store => (ZIP_METHOD_STORE, raw.to_vec()),
            ZipMethod::Deflate => (ZIP_METHOD_DEFLATE, deflate_raw_heap(raw)),
            ZipMethod::Auto => {
                if raw.len() >= 32 {
                    let comp = deflate_raw_heap(raw);
                    if comp.len() < raw.len() {
                        (ZIP_METHOD_DEFLATE, comp)
                    } else {
                        (ZIP_METHOD_STORE, raw.to_vec())
                    }
                } else {
                    (ZIP_METHOD_STORE, raw.to_vec())
                }
            }
        };

        let comp_size = payload.len() as u32;
        let raw_size = raw.len() as u32;

        out.extend_from_slice(&ZIP_LOCAL_SIG.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&ZIP_FLAG_UTF8.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&raw_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        central.push(CentralRec {
            name: name_bytes.to_vec(),
            method,
            crc,
            comp_size,
            raw_size,
            local_offset,
        });
    }

    let cd_offset = out.len() as u32;
    for rec in &central {
        out.extend_from_slice(&ZIP_CENTRAL_SIG.to_le_bytes());
        out.extend_from_slice(&((3u16 << 8) | 20u16).to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&ZIP_FLAG_UTF8.to_le_bytes());
        out.extend_from_slice(&rec.method.to_le_bytes());
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&rec.crc.to_le_bytes());
        out.extend_from_slice(&rec.comp_size.to_le_bytes());
        out.extend_from_slice(&rec.raw_size.to_le_bytes());
        out.extend_from_slice(&(rec.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&rec.local_offset.to_le_bytes());
        out.extend_from_slice(&rec.name);
    }
    let cd_size = (out.len() as u32) - cd_offset;
    let count = central.len() as u16;

    out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
