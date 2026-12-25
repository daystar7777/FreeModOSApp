//! General constant-RAM streaming 7z Copy-archive extractor (`no_std + alloc`, zero-float).
//!
//! Used to unpack Chromium/Aside/Ego Lite `chrome.7z` payloads directly from either:
//! - a standalone `chrome.7z` file (e.g., decoded Aside 2.0.2650.118 archive), or
//! - an embedded `7z\xbc\xaf\x27\x1c` resource inside `mini_installer_uncompressed.exe` (Ego Lite).
//!
//! Security & memory invariants:
//! - Verifies 7z `SignatureHeader` CRC-32 and `NextHeader` CRC-32.
//! - Supports `kEncodedHeader` (LZMA1-compressed header via `lzma_rust2`) and raw `kHeader`.
//! - Enforces Copy-only data folders (`0x00`), path traversal (`..`/absolute) rejection,
//!   and `ExtractLimits` file/byte caps.
//! - Streams every file directly from `ReadSeek` into `ExtractSink` in ~128 KiB RAM.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use lzma_rust2::{LzmaReader, Read as LzmaRead};

use crate::archive::{
    crc32, sanitize_archive_path, ExtractLimits, ExtractReport, ExtractSink, ReadSeek,
};

pub const SEVENZ_MAGIC: [u8; 6] = [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C];

const K_END: u8 = 0x00;
const K_HEADER: u8 = 0x01;
const K_MAIN_STREAMS_INFO: u8 = 0x04;
const K_FILES_INFO: u8 = 0x05;
const K_PACK_INFO: u8 = 0x06;
const K_UNPACK_INFO: u8 = 0x07;
const K_SUBSTREAMS_INFO: u8 = 0x08;
const K_SIZE: u8 = 0x09;
const K_CRC: u8 = 0x0A;
const K_FOLDER: u8 = 0x0B;
const K_CODERS_UNPACK_SIZE: u8 = 0x0C;
const K_EMPTY_STREAM: u8 = 0x0E;
const K_EMPTY_FILE: u8 = 0x0F;
const K_NAME: u8 = 0x11;
const K_ENCODED_HEADER: u8 = 0x17;

const MAX_HEADER_BYTES: usize = 4 * 1024 * 1024; // 4 MiB decompressed 7z header cap

#[derive(Debug, Clone)]
pub struct SevenZEntry {
    pub rel_path: String,
    pub is_dir: bool,
    pub size: u64,
}

fn read_7z_u64(buf: &[u8], pos: &mut usize) -> Result<u64, String> {
    let b0 = *buf
        .get(*pos)
        .ok_or_else(|| String::from("truncated 7z varint"))?;
    *pos += 1;
    let extra = b0.leading_ones() as usize;
    if extra > 8 || *pos + extra > buf.len() {
        return Err(String::from("invalid 7z varint"));
    }
    let mut val = 0u64;
    for i in 0..extra {
        val |= (buf[*pos + i] as u64) << (8 * i);
    }
    *pos += extra;
    if extra < 8 {
        let mask = (1u8 << (7 - extra)) - 1;
        val |= ((b0 & mask) as u64) << (8 * extra);
    }
    Ok(val)
}

fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

fn skip_digests(buf: &[u8], pos: &mut usize, count: usize) -> Result<(), String> {
    let all_def = *buf
        .get(*pos)
        .ok_or_else(|| String::from("truncated 7z CRC block"))?;
    *pos += 1;
    let defined = if all_def != 0 {
        count
    } else {
        let bbytes = count.div_ceil(8);
        if *pos + bbytes > buf.len() {
            return Err(String::from("truncated 7z CRC bitmask"));
        }
        let mut c = 0usize;
        for i in 0..count {
            if (buf[*pos + (i >> 3)] & (0x80 >> (i & 7))) != 0 {
                c += 1;
            }
        }
        *pos += bbytes;
        c
    };
    let need = defined
        .checked_mul(4)
        .ok_or_else(|| String::from("7z CRC count overflow"))?;
    if *pos + need > buf.len() {
        return Err(String::from("truncated 7z CRC values"));
    }
    *pos += need;
    Ok(())
}

/// Scans a PE installer (e.g. `mini_installer_uncompressed.exe`) for an embedded 7z archive
/// with a valid 32-byte `SignatureHeader` (magic + StartHeader CRC-32 + in-bounds NextHeader).
pub fn find_embedded_7z_offset<R: ReadSeek>(reader: &mut R) -> Result<u64, String> {
    let file_len = reader.file_len();
    let mut buf = vec![0u8; 256 * 1024 + 32];
    let mut off = 0u64;
    while off + 32 <= file_len {
        let to_read = ((file_len - off).min(buf.len() as u64)) as usize;
        reader.read_exact_at(off, &mut buf[..to_read])?;
        let scan_end = to_read.saturating_sub(31);
        for i in 0..scan_end {
            if buf[i..i + 6] == SEVENZ_MAGIC {
                let hdr = &buf[i..i + 32];
                let start_crc = read_u32_le(hdr, 8);
                if crc32(&hdr[12..32]) != start_crc {
                    continue;
                }
                let next_off = read_u64_le(hdr, 12);
                let next_sz = read_u64_le(hdr, 20);
                let cand = off + i as u64;
                if next_sz > 0
                    && next_sz <= MAX_HEADER_BYTES as u64
                    && cand
                        .checked_add(32)
                        .and_then(|v| v.checked_add(next_off))
                        .and_then(|v| v.checked_add(next_sz))
                        .is_some_and(|end| end <= file_len)
                {
                    return Ok(cand);
                }
            }
        }
        if off + to_read as u64 >= file_len {
            break;
        }
        off += (to_read - 32) as u64;
    }
    Err(String::from("no valid embedded 7z archive found in installer"))
}

fn decode_encoded_header<R: ReadSeek>(
    reader: &mut R,
    base: u64,
    nh: &[u8],
) -> Result<Vec<u8>, String> {
    let mut pos = 1usize; // skip K_ENCODED_HEADER
    let mut pack_pos = 0u64;
    let mut pack_size = 0u64;
    let mut lzma_props = [0u8; 5];
    let mut have_lzma = false;
    let mut unpack_size = 0u64;

    while pos < nh.len() {
        let nid = nh[pos];
        pos += 1;
        match nid {
            K_END => break,
            K_PACK_INFO => {
                pack_pos = read_7z_u64(nh, &mut pos)?;
                let num_pack = read_7z_u64(nh, &mut pos)?;
                if num_pack != 1 {
                    return Err(format!("unsupported 7z encoded header pack streams: {num_pack}"));
                }
                loop {
                    let pid = *nh
                        .get(pos)
                        .ok_or_else(|| String::from("truncated 7z encoded pack info"))?;
                    pos += 1;
                    match pid {
                        K_END => break,
                        K_SIZE => pack_size = read_7z_u64(nh, &mut pos)?,
                        K_CRC => skip_digests(nh, &mut pos, 1)?,
                        other => return Err(format!("unexpected 7z encoded pack prop {other:#x}")),
                    }
                }
            }
            K_UNPACK_INFO => {
                loop {
                    let uid = *nh
                        .get(pos)
                        .ok_or_else(|| String::from("truncated 7z encoded unpack info"))?;
                    pos += 1;
                    match uid {
                        K_END => break,
                        K_FOLDER => {
                            let num_f = read_7z_u64(nh, &mut pos)?;
                            let ext = *nh
                                .get(pos)
                                .ok_or_else(|| String::from("truncated 7z folder ext"))?;
                            pos += 1;
                            if num_f != 1 || ext != 0 {
                                return Err(String::from("unsupported 7z encoded header folder"));
                            }
                            let num_coders = read_7z_u64(nh, &mut pos)?;
                            if num_coders != 1 {
                                return Err(String::from("unsupported 7z encoded header coder count"));
                            }
                            let cflag = *nh
                                .get(pos)
                                .ok_or_else(|| String::from("truncated 7z coder flag"))?;
                            pos += 1;
                            let id_len = (cflag & 0x0F) as usize;
                            if pos + id_len > nh.len() {
                                return Err(String::from("truncated 7z coder id"));
                            }
                            let cid = &nh[pos..pos + id_len];
                            pos += id_len;
                            if (cflag & 0x10) != 0 {
                                let _ = read_7z_u64(nh, &mut pos)?;
                                let _ = read_7z_u64(nh, &mut pos)?;
                            }
                            if (cflag & 0x20) != 0 {
                                let plen = read_7z_u64(nh, &mut pos)? as usize;
                                if pos + plen > nh.len() {
                                    return Err(String::from("truncated 7z coder props"));
                                }
                                if cid == [0x03, 0x01, 0x01] && plen == 5 {
                                    lzma_props.copy_from_slice(&nh[pos..pos + 5]);
                                    have_lzma = true;
                                }
                                pos += plen;
                            }
                            if !have_lzma {
                                return Err(String::from("7z encoded header is not LZMA1"));
                            }
                        }
                        K_CODERS_UNPACK_SIZE => {
                            unpack_size = read_7z_u64(nh, &mut pos)?;
                        }
                        K_CRC => skip_digests(nh, &mut pos, 1)?,
                        other => return Err(format!("unexpected 7z encoded unpack prop {other:#x}")),
                    }
                }
            }
            other => return Err(format!("unexpected 7z encoded header nid {other:#x}")),
        }
    }

    if pack_size == 0 || pack_size > MAX_HEADER_BYTES as u64 {
        return Err(format!("invalid 7z encoded header packed size {pack_size}"));
    }
    if unpack_size == 0 || unpack_size > MAX_HEADER_BYTES as u64 {
        return Err(format!("invalid 7z encoded header unpacked size {unpack_size}"));
    }
    let stream_off = base
        .checked_add(32)
        .and_then(|v| v.checked_add(pack_pos))
        .ok_or_else(|| String::from("7z header offset overflow"))?;
    let mut comp = vec![0u8; pack_size as usize];
    reader.read_exact_at(stream_off, &mut comp)?;

    let lc_lp_pb = lzma_props[0];
    let dict_size = u32::from_le_bytes([lzma_props[1], lzma_props[2], lzma_props[3], lzma_props[4]]);
    let mut out = vec![0u8; unpack_size as usize];
    let mut dec = LzmaReader::new_with_props(comp.as_slice(), unpack_size, lc_lp_pb, dict_size, None)
        .map_err(|_| String::from("failed to initialize LZMA1 7z header decoder"))?;
    dec.read_exact(&mut out)
        .map_err(|_| String::from("failed to decompress 7z EncodedHeader"))?;
    Ok(out)
}

fn decode_utf16le_names(raw: &[u8], expected: usize) -> Result<Vec<String>, String> {
    if raw.is_empty() || raw[0] != 0 {
        return Err(String::from("unsupported external 7z kName block"));
    }
    let body = &raw[1..];
    if body.len() % 2 != 0 {
        return Err(String::from("odd-length UTF-16LE 7z kName block"));
    }
    let mut out = Vec::with_capacity(expected);
    let mut cur = Vec::<u16>::new();
    for ch in body.chunks_exact(2) {
        let u = u16::from_le_bytes([ch[0], ch[1]]);
        if u == 0 {
            let s = String::from_utf16(&cur)
                .map_err(|_| String::from("invalid UTF-16LE filename in 7z"))?;
            out.push(s);
            cur.clear();
        } else {
            cur.push(u);
        }
    }
    if out.len() != expected {
        return Err(format!(
            "7z kName count mismatch: got {}, expected {}",
            out.len(),
            expected
        ));
    }
    Ok(out)
}

/// Parses a Copy-only 7z header (`kHeader`) and returns `(pack_pos_rel, entries)`.
fn parse_copy_7z_header(
    hdr: &[u8],
    strip_prefix: Option<&str>,
    limits: ExtractLimits,
) -> Result<(u64, Vec<SevenZEntry>), String> {
    if hdr.first() != Some(&K_HEADER) {
        return Err(String::from("expected 7z kHeader (0x01)"));
    }
    let mut pos = 1usize;
    let mut pack_pos = 0u64;
    let mut pack_sizes: Vec<u64> = Vec::new();
    let mut raw_entries: Vec<SevenZEntry> = Vec::new();

    while pos < hdr.len() {
        let nid = hdr[pos];
        pos += 1;
        match nid {
            K_END => break,
            K_MAIN_STREAMS_INFO => {
                loop {
                    let snid = *hdr
                        .get(pos)
                        .ok_or_else(|| String::from("truncated 7z MainStreamsInfo"))?;
                    pos += 1;
                    match snid {
                        K_END => break,
                        K_PACK_INFO => {
                            pack_pos = read_7z_u64(hdr, &mut pos)?;
                            let num_pack = read_7z_u64(hdr, &mut pos)? as usize;
                            if num_pack > limits.max_entries as usize {
                                return Err(String::from("7z pack stream count exceeds limit"));
                            }
                            loop {
                                let pid = *hdr
                                    .get(pos)
                                    .ok_or_else(|| String::from("truncated 7z PackInfo"))?;
                                pos += 1;
                                match pid {
                                    K_END => break,
                                    K_SIZE => {
                                        pack_sizes.clear();
                                        pack_sizes.reserve(num_pack);
                                        for _ in 0..num_pack {
                                            pack_sizes.push(read_7z_u64(hdr, &mut pos)?);
                                        }
                                    }
                                    K_CRC => skip_digests(hdr, &mut pos, num_pack)?,
                                    other => {
                                        return Err(format!("unexpected 7z PackInfo prop {other:#x}"))
                                    }
                                }
                            }
                        }
                        K_UNPACK_INFO => {
                            let mut num_folders = 0usize;
                            loop {
                                let uid = *hdr
                                    .get(pos)
                                    .ok_or_else(|| String::from("truncated 7z UnpackInfo"))?;
                                pos += 1;
                                match uid {
                                    K_END => break,
                                    K_FOLDER => {
                                        num_folders = read_7z_u64(hdr, &mut pos)? as usize;
                                        let ext = *hdr
                                            .get(pos)
                                            .ok_or_else(|| String::from("truncated 7z folder ext"))?;
                                        pos += 1;
                                        if ext != 0 {
                                            return Err(String::from("unsupported external 7z folders"));
                                        }
                                        for _ in 0..num_folders {
                                            let nc = read_7z_u64(hdr, &mut pos)?;
                                            if nc != 1 {
                                                return Err(String::from("expected single Copy coder in 7z"));
                                            }
                                            let cf = *hdr
                                                .get(pos)
                                                .ok_or_else(|| String::from("truncated 7z coder"))?;
                                            pos += 1;
                                            let id_len = (cf & 0x0F) as usize;
                                            if pos + id_len > hdr.len() {
                                                return Err(String::from("truncated 7z coder id"));
                                            }
                                            let cid = &hdr[pos..pos + id_len];
                                            pos += id_len;
                                            if cid != [0x00] {
                                                return Err(String::from(
                                                    "non-Copy 7z data folder is not supported here",
                                                ));
                                            }
                                            if (cf & 0x10) != 0 {
                                                let _ = read_7z_u64(hdr, &mut pos)?;
                                                let _ = read_7z_u64(hdr, &mut pos)?;
                                            }
                                            if (cf & 0x20) != 0 {
                                                let plen = read_7z_u64(hdr, &mut pos)? as usize;
                                                if pos + plen > hdr.len() {
                                                    return Err(String::from("truncated 7z props"));
                                                }
                                                pos += plen;
                                            }
                                        }
                                    }
                                    K_CODERS_UNPACK_SIZE => {
                                        for _ in 0..num_folders {
                                            let _ = read_7z_u64(hdr, &mut pos)?;
                                        }
                                    }
                                    K_CRC => skip_digests(hdr, &mut pos, num_folders)?,
                                    other => {
                                        return Err(format!("unexpected 7z UnpackInfo prop {other:#x}"))
                                    }
                                }
                            }
                        }
                        K_SUBSTREAMS_INFO => {
                            loop {
                                let ssid = *hdr
                                    .get(pos)
                                    .ok_or_else(|| String::from("truncated 7z SubStreamsInfo"))?;
                                pos += 1;
                                match ssid {
                                    K_END => break,
                                    K_CRC => skip_digests(hdr, &mut pos, pack_sizes.len())?,
                                    other => {
                                        return Err(format!("unsupported 7z SubStreamsInfo {other:#x}"))
                                    }
                                }
                            }
                        }
                        other => return Err(format!("unexpected 7z MainStreamsInfo {other:#x}")),
                    }
                }
            }
            K_FILES_INFO => {
                let nfiles = read_7z_u64(hdr, &mut pos)? as usize;
                if nfiles > limits.max_entries as usize {
                    return Err(format!("7z entry count {nfiles} exceeds limit"));
                }
                let mut empty_stream = vec![false; nfiles];
                let mut empty_file = vec![false; nfiles];
                let mut names: Option<Vec<String>> = None;
                loop {
                    let pid = *hdr
                        .get(pos)
                        .ok_or_else(|| String::from("truncated 7z FilesInfo"))?;
                    pos += 1;
                    if pid == K_END {
                        break;
                    }
                    let psz = read_7z_u64(hdr, &mut pos)? as usize;
                    if pos + psz > hdr.len() {
                        return Err(String::from("truncated 7z FilesInfo property"));
                    }
                    let pdata = &hdr[pos..pos + psz];
                    pos += psz;
                    match pid {
                        K_EMPTY_STREAM => {
                            for (i, slot) in empty_stream.iter_mut().enumerate() {
                                let byte = *pdata.get(i >> 3).unwrap_or(&0);
                                if (byte & (0x80 >> (i & 7))) != 0 {
                                    *slot = true;
                                }
                            }
                        }
                        K_EMPTY_FILE => {
                            let mut ei = 0usize;
                            for i in 0..nfiles {
                                if empty_stream[i] {
                                    let byte = *pdata.get(ei >> 3).unwrap_or(&0);
                                    if (byte & (0x80 >> (ei & 7))) != 0 {
                                        empty_file[i] = true;
                                    }
                                    ei += 1;
                                }
                            }
                        }
                        K_NAME => {
                            names = Some(decode_utf16le_names(pdata, nfiles)?);
                        }
                        _ => {} // timestamps, attributes, etc.
                    }
                }
                let names = names.ok_or_else(|| String::from("7z FilesInfo missing kName"))?;
                let mut pi = 0usize;
                let mut total_bytes = 0u64;
                for (i, raw_name) in names.into_iter().enumerate() {
                    let (is_dir, size) = if empty_stream[i] {
                        if empty_file[i] {
                            (false, 0u64)
                        } else {
                            (true, 0u64)
                        }
                    } else {
                        let sz = *pack_sizes
                            .get(pi)
                            .ok_or_else(|| String::from("7z file count exceeds pack sizes"))?;
                        pi += 1;
                        (false, sz)
                    };
                    if size > limits.max_entry_bytes {
                        return Err(format!("7z entry {raw_name} exceeds single-file cap"));
                    }
                    total_bytes = total_bytes
                        .checked_add(size)
                        .ok_or_else(|| String::from("7z total size overflow"))?;
                    if total_bytes > limits.max_total_bytes {
                        return Err(String::from("7z archive exceeds total extraction limit"));
                    }

                    let norm = if let Some(prefix) = strip_prefix {
                        if raw_name == prefix.trim_end_matches('/') {
                            continue;
                        }
                        match raw_name.strip_prefix(prefix) {
                            Some(rest) => rest,
                            None => raw_name.as_str(),
                        }
                    } else {
                        raw_name.as_str()
                    };
                    let Some(clean) = sanitize_archive_path(norm)? else {
                        continue;
                    };
                    raw_entries.push(SevenZEntry {
                        rel_path: clean,
                        is_dir,
                        size,
                    });
                }
                if pi != pack_sizes.len() {
                    return Err(format!(
                        "7z pack stream count mismatch: used {pi} of {}",
                        pack_sizes.len()
                    ));
                }
            }
            other => return Err(format!("unexpected 7z Header nid {other:#x}")),
        }
    }

    Ok((pack_pos, raw_entries))
}

/// Streams a Copy-only 7z archive starting at byte `base` inside `reader` straight into `sink`.
pub fn extract_copy_7z_at<R, S, F>(
    reader: &mut R,
    base: u64,
    strip_prefix: Option<&str>,
    sink: &mut S,
    limits: ExtractLimits,
    mut on_entry: F,
) -> Result<ExtractReport, String>
where
    R: ReadSeek,
    S: ExtractSink,
    F: FnMut(&str, u32, u32),
{
    let mut sig = [0u8; 32];
    reader.read_exact_at(base, &mut sig)?;
    if sig[0..6] != SEVENZ_MAGIC {
        return Err(String::from("invalid 7z signature magic"));
    }
    let start_crc = read_u32_le(&sig, 8);
    if crc32(&sig[12..32]) != start_crc {
        return Err(String::from("7z StartHeader CRC-32 mismatch"));
    }
    let next_off = read_u64_le(&sig, 12);
    let next_sz = read_u64_le(&sig, 20);
    let next_crc = read_u32_le(&sig, 28);
    if next_sz == 0 || next_sz > MAX_HEADER_BYTES as u64 {
        return Err(format!("invalid 7z NextHeader size {next_sz}"));
    }
    let nh_pos = base
        .checked_add(32)
        .and_then(|v| v.checked_add(next_off))
        .ok_or_else(|| String::from("7z NextHeader offset overflow"))?;
    let mut nh = vec![0u8; next_sz as usize];
    reader.read_exact_at(nh_pos, &mut nh)?;
    if crc32(&nh) != next_crc {
        return Err(String::from("7z NextHeader CRC-32 mismatch"));
    }

    let hdr = match nh.first().copied() {
        Some(K_HEADER) => nh,
        Some(K_ENCODED_HEADER) => decode_encoded_header(reader, base, &nh)?,
        other => return Err(format!("unexpected 7z NextHeader type {other:?}")),
    };

    let (pack_pos, entries) = parse_copy_7z_header(&hdr, strip_prefix, limits)?;
    let total_entries = entries.len() as u32;
    let mut data_off = base
        .checked_add(32)
        .and_then(|v| v.checked_add(pack_pos))
        .ok_or_else(|| String::from("7z data offset overflow"))?;

    let mut report = ExtractReport::default();
    let mut copy_buf = vec![0u8; 512 * 1024];

    for (idx, ent) in entries.iter().enumerate() {
        on_entry(&ent.rel_path, idx as u32 + 1, total_entries);
        if ent.is_dir {
            sink.ensure_dir(&ent.rel_path)?;
            report.dirs_created = report.dirs_created.saturating_add(1);
            continue;
        }
        let fh = sink.create_file(&ent.rel_path)?;
        let mut left = ent.size;
        while left > 0 {
            let take = (left as usize).min(copy_buf.len());
            reader.read_exact_at(data_off, &mut copy_buf[..take])?;
            sink.write_file_chunk(fh, &copy_buf[..take])?;
            data_off = data_off.saturating_add(take as u64);
            left -= take as u64;
        }
        sink.close_file(fh)?;
        report.files_extracted = report.files_extracted.saturating_add(1);
        report.total_bytes = report.total_bytes.saturating_add(ent.size);
    }

    Ok(report)
}

#[cfg(test)]
pub mod test_builders {
    use super::*;

    fn push_7z_u64(out: &mut Vec<u8>, v: u64) {
        if v < 0x80 {
            out.push(v as u8);
        } else if v < 0x4000 {
            out.push(0x80 | ((v >> 8) as u8));
            out.push((v & 0xFF) as u8);
        } else {
            out.push(0xC0 | ((v >> 16) as u8));
            out.push((v & 0xFF) as u8);
            out.push(((v >> 8) & 0xFF) as u8);
        }
    }

    /// Builds a valid standard Copy-only 7z archive (`kHeader`, uncompressed) for unit tests.
    pub fn build_copy_7z(dirs: &[&str], files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut payload = Vec::new();
        for &(_, data) in files {
            payload.extend_from_slice(data);
        }

        let mut hdr = Vec::new();
        hdr.push(K_HEADER);
        // kMainStreamsInfo
        hdr.push(K_MAIN_STREAMS_INFO);
        hdr.push(K_PACK_INFO);
        push_7z_u64(&mut hdr, 0); // pack_pos
        push_7z_u64(&mut hdr, files.len() as u64);
        hdr.push(K_SIZE);
        for &(_, data) in files {
            push_7z_u64(&mut hdr, data.len() as u64);
        }
        hdr.push(K_END);
        hdr.push(K_UNPACK_INFO);
        hdr.push(K_FOLDER);
        push_7z_u64(&mut hdr, files.len() as u64);
        hdr.push(0); // external = 0
        for _ in files {
            hdr.push(1); // 1 coder
            hdr.push(1); // id_len=1, simple Copy
            hdr.push(0x00); // Copy codec ID
        }
        hdr.push(K_CODERS_UNPACK_SIZE);
        for &(_, data) in files {
            push_7z_u64(&mut hdr, data.len() as u64);
        }
        hdr.push(K_END);
        hdr.push(K_END); // end MainStreamsInfo

        // kFilesInfo
        let total = dirs.len() + files.len();
        hdr.push(K_FILES_INFO);
        push_7z_u64(&mut hdr, total as u64);
        if !dirs.is_empty() {
            let mut mask = vec![0u8; total.div_ceil(8)];
            for i in 0..dirs.len() {
                mask[i >> 3] |= 0x80 >> (i & 7);
            }
            hdr.push(K_EMPTY_STREAM);
            push_7z_u64(&mut hdr, mask.len() as u64);
            hdr.extend_from_slice(&mask);
        }
        let mut name_buf = vec![0u8]; // external=0
        for &d in dirs {
            for u in d.encode_utf16() {
                name_buf.extend_from_slice(&u.to_le_bytes());
            }
            name_buf.extend_from_slice(&0u16.to_le_bytes());
        }
        for &(f, _) in files {
            for u in f.encode_utf16() {
                name_buf.extend_from_slice(&u.to_le_bytes());
            }
            name_buf.extend_from_slice(&0u16.to_le_bytes());
        }
        hdr.push(K_NAME);
        push_7z_u64(&mut hdr, name_buf.len() as u64);
        hdr.extend_from_slice(&name_buf);
        hdr.push(K_END); // end FilesInfo
        hdr.push(K_END); // end Header

        let next_off = payload.len() as u64;
        let next_sz = hdr.len() as u64;
        let next_crc = crc32(&hdr);
        let mut start_hdr = [0u8; 20];
        start_hdr[0..8].copy_from_slice(&next_off.to_le_bytes());
        start_hdr[8..16].copy_from_slice(&next_sz.to_le_bytes());
        start_hdr[16..20].copy_from_slice(&next_crc.to_le_bytes());
        let start_crc = crc32(&start_hdr);

        let mut out = Vec::with_capacity(32 + payload.len() + hdr.len());
        out.extend_from_slice(&SEVENZ_MAGIC);
        out.push(0);
        out.push(4);
        out.extend_from_slice(&start_crc.to_le_bytes());
        out.extend_from_slice(&start_hdr);
        out.extend_from_slice(&payload);
        out.extend_from_slice(&hdr);
        out
    }
}
