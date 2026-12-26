//! Constant-RAM streaming ZIP & TAR.GZ extractor, SHA-256, IEEE CRC-32, and path security guards.
//!
//! Pure `no_std + alloc`, zero-float (`#![deny(clippy::float_arithmetic)]`).
//! Designed for 64 KiB bare-metal stacks and multi-hundred-MiB archives without OOM:
//! - Streams Central Directory + Local payloads directly from disk via `ReadSeek`
//! - Uses a single heap-boxed `miniz_oxide::inflate::stream::InflateState` (~36 KiB)
//! - Streams GZIP header -> raw DEFLATE -> POSIX USTAR / GNU LongName / PAX TAR -> `ExtractSink`
//! - Rejects `..` path traversal, absolute paths, drive prefixes, NUL bytes, and zip-bombs!

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};

const ZIP_LOCAL_SIG: u32 = 0x0403_4B50;
const ZIP_CENTRAL_SIG: u32 = 0x0201_4B50;
const ZIP_EOCD_SIG: u32 = 0x0605_4B50;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4B50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4B50;
const ZIP_METHOD_STORE: u16 = 0;
const ZIP_METHOD_DEFLATE: u16 = 8;

/// Conservative safety limits defending against zip-bombs while still allowing large real apps
/// (e.g. Blender 405 MiB, VS Code, Ollama).
#[derive(Debug, Clone, Copy)]
pub struct ExtractLimits {
    pub max_entries: u32,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: 65_536,
            max_entry_bytes: 1024 * 1024 * 1024, // 1 GiB single file cap
            max_total_bytes: 3 * 1024 * 1024 * 1024, // 3 GiB total extracted cap
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractReport {
    pub files_extracted: u32,
    pub dirs_created: u32,
    pub total_bytes: u64,
}

/// Random-access reader abstraction (disk FD on FreeModOS, byte slice in host unit tests).
pub trait ReadSeek {
    fn file_len(&self) -> u64;
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, String>;

    fn read_exact_at(&mut self, mut offset: u64, mut buf: &mut [u8]) -> Result<(), String> {
        while !buf.is_empty() {
            let n = self.read_at(offset, buf)?;
            if n == 0 {
                return Err(String::from("unexpected EOF while reading archive"));
            }
            offset = offset.saturating_add(n as u64);
            buf = &mut buf[n..];
        }
        Ok(())
    }
}

/// Streaming file output sink (disk files via `write_file_bulk` on FreeModOS, `MemorySink` in tests).
pub trait ExtractSink {
    fn ensure_dir(&mut self, rel_dir: &str) -> Result<(), String>;
    fn create_file(&mut self, rel_path: &str) -> Result<u32, String>;
    fn write_file_chunk(&mut self, handle: u32, data: &[u8]) -> Result<(), String>;
    fn close_file(&mut self, handle: u32) -> Result<(), String>;
}

/// In-memory `ReadSeek` for host tests and verification.
#[cfg(test)]
pub struct SliceReader<'a> {
    data: &'a [u8],
}

#[cfg(test)]
impl<'a> SliceReader<'a> {
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data }
    }
}

#[cfg(test)]
impl<'a> ReadSeek for SliceReader<'a> {
    fn file_len(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, String> {
        let off = usize::try_from(offset).unwrap_or(usize::MAX);
        if off >= self.data.len() {
            return Ok(0);
        }
        let avail = self.data.len() - off;
        let take = avail.min(buf.len());
        buf[..take].copy_from_slice(&self.data[off..off + take]);
        Ok(take)
    }
}

/// In-memory `ExtractSink` for host tests.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct MemorySink {
    pub dirs: Vec<String>,
    pub files: Vec<(String, Vec<u8>)>,
    open_idx: Option<usize>,
}

#[cfg(test)]
impl MemorySink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_file(&self, path: &str) -> Option<&[u8]> {
        self.files
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, d)| d.as_slice())
    }
}

#[cfg(test)]
impl ExtractSink for MemorySink {
    fn ensure_dir(&mut self, rel_dir: &str) -> Result<(), String> {
        if !rel_dir.is_empty() && !self.dirs.iter().any(|d| d == rel_dir) {
            self.dirs.push(String::from(rel_dir));
        }
        Ok(())
    }

    fn create_file(&mut self, rel_path: &str) -> Result<u32, String> {
        if let Some(pos) = rel_path.rfind('/') {
            let _ = self.ensure_dir(&rel_path[..pos]);
        }
        if let Some(idx) = self.files.iter().position(|(p, _)| p == rel_path) {
            self.files[idx].1.clear();
            self.open_idx = Some(idx);
            return Ok(idx as u32 + 1);
        }
        let idx = self.files.len();
        self.files.push((String::from(rel_path), Vec::new()));
        self.open_idx = Some(idx);
        Ok(idx as u32 + 1)
    }

    fn write_file_chunk(&mut self, handle: u32, data: &[u8]) -> Result<(), String> {
        let idx = handle.checked_sub(1).ok_or_else(|| String::from("bad handle"))? as usize;
        let Some((_, buf)) = self.files.get_mut(idx) else {
            return Err(String::from("unknown handle"));
        };
        buf.extend_from_slice(data);
        Ok(())
    }

    fn close_file(&mut self, _handle: u32) -> Result<(), String> {
        self.open_idx = None;
        Ok(())
    }
}

// ============================================================================
// Safe archive path sanitizer (blocks zip-slip / tar-slip attacks)
// ============================================================================

/// Validates and normalizes an archive entry path.
/// Returns:
/// - `Ok(Some(clean_rel_path))` for valid safe relative file/dir path
/// - `Ok(None)` for benign root/dot-only entries (`.` or `./`)
/// - `Err(reason)` if path contains `..`, leading `/` or `\`, NUL bytes, or Windows drive letters!
pub fn sanitize_archive_path(raw: &str) -> Result<Option<String>, String> {
    if raw.is_empty() {
        return Ok(None);
    }
    if raw.bytes().any(|b| b == 0) {
        return Err(String::from("archive path contains NUL byte"));
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(format!("unsafe absolute archive path: {raw}"));
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("unsafe drive-prefixed archive path: {raw}"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split(|c| c == '/' || c == '\\') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("unsafe path traversal '..' in archive: {raw}"));
        }
        if seg.contains(':') {
            return Err(format!("unsafe ':' in archive segment: {raw}"));
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let joined = parts.join("/");
    if joined.len() > 512 {
        return Err(String::from("archive path exceeds 512 bytes"));
    }
    Ok(Some(joined))
}

// ============================================================================
// Exact IEEE 802.3 CRC-32 (reflected polynomial 0xEDB88320)
// ============================================================================

const fn build_crc32_tables() -> [[u32; 256]; 4] {
    let mut t = [[0u32; 256]; 4];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        t[0][i] = crc;
        i += 1;
    }
    let mut j = 0usize;
    while j < 256 {
        let mut c = t[0][j];
        let mut k = 1usize;
        while k < 4 {
            c = t[0][(c & 0xFF) as usize] ^ (c >> 8);
            t[k][j] = c;
            k += 1;
        }
        j += 1;
    }
    t
}

static CRC32_TABLES: [[u32; 256]; 4] = build_crc32_tables();

#[derive(Debug, Clone, Copy)]
pub struct Crc32Hasher {
    state: u32,
}

impl Crc32Hasher {
    pub const fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    pub fn update(&mut self, data: &[u8]) {
        let mut crc = self.state;
        let mut chunks = data.chunks_exact(4);
        for ch in &mut chunks {
            let word = u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
            crc ^= word;
            crc = CRC32_TABLES[3][(crc & 0xFF) as usize]
                ^ CRC32_TABLES[2][((crc >> 8) & 0xFF) as usize]
                ^ CRC32_TABLES[1][((crc >> 16) & 0xFF) as usize]
                ^ CRC32_TABLES[0][(crc >> 24) as usize];
        }
        for &b in chunks.remainder() {
            let idx = ((crc ^ (b as u32)) & 0xFF) as usize;
            crc = (crc >> 8) ^ CRC32_TABLES[0][idx];
        }
        self.state = crc;
    }

    pub const fn finalize(self) -> u32 {
        !self.state
    }
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut h = Crc32Hasher::new();
    h.update(data);
    h.finalize()
}

// ============================================================================
// Pure no_std FIPS 180-4 SHA-256 (host tests; bare-metal uses fetch::FastSha256)
// ============================================================================

#[cfg(test)]
const SHA256_INIT: [u32; 8] = [
    0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
    0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
];

#[cfg(test)]
const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

#[cfg(test)]
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

#[cfg(test)]
impl Sha256 {
    pub const fn new() -> Self {
        Self {
            state: SHA256_INIT,
            block: [0u8; 64],
            block_len: 0,
            total_bytes: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                sha256_compress(&mut self.state, &self.block);
                self.block_len = 0;
            }
        }
        let chunks = data.chunks_exact(64);
        let rem = chunks.remainder();
        for blk in chunks {
            let arr: &[u8; 64] = blk.try_into().unwrap();
            sha256_compress(&mut self.state, arr);
        }
        if !rem.is_empty() {
            self.block[..rem.len()].copy_from_slice(rem);
            self.block_len = rem.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let total_bits = self.total_bytes.wrapping_mul(8);
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            self.block[self.block_len..64].fill(0);
            sha256_compress(&mut self.state, &self.block);
            self.block_len = 0;
        }
        self.block[self.block_len..56].fill(0);
        self.block[56..64].copy_from_slice(&total_bits.to_be_bytes());
        sha256_compress(&mut self.state, &self.block);

        let mut out = [0u8; 32];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    pub fn finalize_hex(self) -> String {
        digest_to_hex(&self.finalize())
    }
}

pub fn digest_to_hex(digest: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(64);
    for &b in digest {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0F) as usize] as char);
    }
    s
}

#[cfg(test)]
#[inline(never)]
fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        let j = i * 4;
        w[i] = u32::from_be_bytes([block[j], block[j + 1], block[j + 2], block[j + 3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

// ============================================================================
// Little-endian helpers
// ============================================================================

#[inline]
fn u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn u64_le(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

// ============================================================================
// Streaming ZIP Extractor (Store + Deflate, ZIP64-aware, constant ~160 KiB RAM)
// ============================================================================

struct ZipCdEntry {
    name: String,
    is_dir: bool,
    method: u16,
    crc32: u32,
    comp_size: u64,
    uncomp_size: u64,
    local_offset: u64,
}

fn parse_zip64_extra(
    extra: &[u8],
    uncomp_size: &mut u64,
    comp_size: &mut u64,
    local_offset: &mut u64,
) {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let id = u16_le(extra, pos).unwrap_or(0);
        let sz = u16_le(extra, pos + 2).unwrap_or(0) as usize;
        pos += 4;
        if pos + sz > extra.len() {
            break;
        }
        if id == 0x0001 {
            let field = &extra[pos..pos + sz];
            let mut fpos = 0usize;
            if *uncomp_size == 0xFFFF_FFFF && fpos + 8 <= field.len() {
                *uncomp_size = u64_le(field, fpos).unwrap_or(0);
                fpos += 8;
            }
            if *comp_size == 0xFFFF_FFFF && fpos + 8 <= field.len() {
                *comp_size = u64_le(field, fpos).unwrap_or(0);
                fpos += 8;
            }
            if *local_offset == 0xFFFF_FFFF && fpos + 8 <= field.len() {
                *local_offset = u64_le(field, fpos).unwrap_or(0);
            }
            break;
        }
        pos += sz;
    }
}

pub fn extract_zip_streaming<R: ReadSeek, S: ExtractSink>(
    reader: &mut R,
    sink: &mut S,
    limits: ExtractLimits,
    mut on_progress: impl FnMut(&str, u32, u32),
) -> Result<ExtractReport, String> {
    let file_len = reader.file_len();
    if file_len < 22 {
        return Err(String::from("ZIP archive too short (< 22 bytes)"));
    }

    // 1. Locate End of Central Directory (scan up to last 65_557 bytes)
    let tail_len = (file_len.min(65_557)) as usize;
    let tail_start = file_len - tail_len as u64;
    let mut tail = vec![0u8; tail_len];
    reader.read_exact_at(tail_start, &mut tail)?;

    let mut eocd_rel = None;
    let mut pos = tail_len - 22;
    loop {
        if u32_le(&tail, pos) == Some(ZIP_EOCD_SIG) {
            let comment_len = u16_le(&tail, pos + 20).unwrap_or(0) as usize;
            if pos + 22 + comment_len == tail_len {
                eocd_rel = Some(pos);
                break;
            }
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }
    let eocd_rel = eocd_rel.ok_or_else(|| String::from("ZIP EOCD signature not found"))?;
    let eocd_abs = tail_start + eocd_rel as u64;

    let mut total_entries = u16_le(&tail, eocd_rel + 10).unwrap_or(0) as u64;
    let mut cd_size = u32_le(&tail, eocd_rel + 12).unwrap_or(0) as u64;
    let mut cd_offset = u32_le(&tail, eocd_rel + 16).unwrap_or(0) as u64;

    // ZIP64 EOCD Locator (20 bytes immediately preceding EOCD)
    if (total_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF)
        && eocd_abs >= 20
    {
        let mut loc = [0u8; 20];
        reader.read_exact_at(eocd_abs - 20, &mut loc)?;
        if u32_le(&loc, 0) == Some(ZIP64_LOCATOR_SIG) {
            let z64_off = u64_le(&loc, 8).unwrap_or(0);
            if z64_off + 56 <= file_len {
                let mut z64 = [0u8; 56];
                reader.read_exact_at(z64_off, &mut z64)?;
                if u32_le(&z64, 0) == Some(ZIP64_EOCD_SIG) {
                    total_entries = u64_le(&z64, 32).unwrap_or(total_entries);
                    cd_size = u64_le(&z64, 40).unwrap_or(cd_size);
                    cd_offset = u64_le(&z64, 48).unwrap_or(cd_offset);
                }
            }
        }
    }
    drop(tail);

    if total_entries > limits.max_entries as u64 {
        return Err(format!(
            "ZIP exceeds entry limit ({total_entries} > {})",
            limits.max_entries
        ));
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| String::from("ZIP central directory overflow"))?;
    if cd_end > file_len {
        return Err(String::from("ZIP central directory out of bounds"));
    }

    // 2. Reusable heap buffers (constant ~420 KiB total RAM)
    let mut inflate_state = InflateState::new_boxed(DataFormat::Raw);
    let mut in_buf = vec![0u8; 128 * 1024];
    let mut out_buf = vec![0u8; 256 * 1024];
    let mut report = ExtractReport::default();

    // 3. Walk Central Directory record-by-record directly from disk
    let mut cd_pos = cd_offset;
    let total_u32 = total_entries as u32;
    let mut rec_buf = [0u8; 46];
    let mut lfh_buf = [0u8; 30];

    for idx in 0..total_u32 {
        if cd_pos + 46 > cd_end {
            break;
        }
        reader.read_exact_at(cd_pos, &mut rec_buf)?;
        if u32_le(&rec_buf, 0) != Some(ZIP_CENTRAL_SIG) {
            return Err(format!("ZIP bad central directory signature at entry {idx}"));
        }
        let method = u16_le(&rec_buf, 10).unwrap_or(0);
        let expected_crc = u32_le(&rec_buf, 16).unwrap_or(0);
        let mut comp_size = u32_le(&rec_buf, 20).unwrap_or(0) as u64;
        let mut uncomp_size = u32_le(&rec_buf, 24).unwrap_or(0) as u64;
        let name_len = u16_le(&rec_buf, 28).unwrap_or(0) as usize;
        let extra_len = u16_le(&rec_buf, 30).unwrap_or(0) as usize;
        let comment_len = u16_le(&rec_buf, 32).unwrap_or(0) as usize;
        let mut local_offset = u32_le(&rec_buf, 42).unwrap_or(0) as u64;

        let var_len = name_len + extra_len;
        let next_cd_pos = cd_pos
            .checked_add(46 + (var_len + comment_len) as u64)
            .ok_or_else(|| String::from("ZIP CD offset overflow"))?;
        if next_cd_pos > cd_end {
            return Err(String::from("ZIP truncated central directory record"));
        }

        let mut var_bytes = vec![0u8; var_len];
        if var_len > 0 {
            reader.read_exact_at(cd_pos + 46, &mut var_bytes)?;
        }
        cd_pos = next_cd_pos;

        let raw_name = core::str::from_utf8(&var_bytes[..name_len])
            .map_err(|_| String::from("ZIP entry filename is not valid UTF-8"))?;
        let is_dir = raw_name.ends_with('/') || raw_name.ends_with('\\');
        if extra_len > 0 {
            parse_zip64_extra(
                &var_bytes[name_len..],
                &mut uncomp_size,
                &mut comp_size,
                &mut local_offset,
            );
        }

        let Some(clean_name) = sanitize_archive_path(raw_name)? else {
            continue;
        };

        let entry = ZipCdEntry {
            name: clean_name,
            is_dir,
            method,
            crc32: expected_crc,
            comp_size,
            uncomp_size,
            local_offset,
        };

        if entry.is_dir {
            sink.ensure_dir(&entry.name)?;
            report.dirs_created += 1;
            continue;
        }

        if entry.uncomp_size > limits.max_entry_bytes {
            return Err(format!(
                "ZIP entry '{}' exceeds max entry size ({} bytes)",
                entry.name, entry.uncomp_size
            ));
        }
        if report.total_bytes.saturating_add(entry.uncomp_size) > limits.max_total_bytes {
            return Err(format!(
                "ZIP total extracted size exceeds safety limit at '{}'",
                entry.name
            ));
        }

        // Read Local File Header to compute exact payload offset
        if entry.local_offset + 30 > file_len {
            return Err(format!("ZIP bad local header offset for '{}'", entry.name));
        }
        reader.read_exact_at(entry.local_offset, &mut lfh_buf)?;
        if u32_le(&lfh_buf, 0) != Some(ZIP_LOCAL_SIG) {
            return Err(format!("ZIP bad local header signature for '{}'", entry.name));
        }
        let l_name_len = u16_le(&lfh_buf, 26).unwrap_or(0) as u64;
        let l_extra_len = u16_le(&lfh_buf, 28).unwrap_or(0) as u64;
        let data_start = entry.local_offset + 30 + l_name_len + l_extra_len;
        let data_end = data_start
            .checked_add(entry.comp_size)
            .ok_or_else(|| String::from("ZIP payload overflow"))?;
        if data_end > file_len {
            return Err(format!("ZIP truncated payload for '{}'", entry.name));
        }

        let handle = sink.create_file(&entry.name)?;
        let mut crc = Crc32Hasher::new();
        let mut written_entry = 0u64;

        let extract_res: Result<(), String> = match entry.method {
            ZIP_METHOD_STORE => {
                let mut cur = data_start;
                let mut rem = entry.comp_size;
                while rem > 0 {
                    let want = (rem as usize).min(out_buf.len());
                    reader.read_exact_at(cur, &mut out_buf[..want])?;
                    cur += want as u64;
                    rem -= want as u64;
                    written_entry = written_entry.saturating_add(want as u64);
                    if written_entry > limits.max_entry_bytes
                        || report.total_bytes.saturating_add(written_entry) > limits.max_total_bytes
                    {
                        break;
                    }
                    crc.update(&out_buf[..want]);
                    sink.write_file_chunk(handle, &out_buf[..want])?;
                }
                if written_entry > limits.max_entry_bytes
                    || report.total_bytes.saturating_add(written_entry) > limits.max_total_bytes
                {
                    Err(format!("ZIP bomb limit exceeded on '{}'", entry.name))
                } else {
                    Ok(())
                }
            }
            ZIP_METHOD_DEFLATE => {
                inflate_state.reset(DataFormat::Raw);
                let mut cur = data_start;
                let mut rem = entry.comp_size;
                let mut in_valid = 0usize;
                let mut in_pos = 0usize;
                let mut stream_done = false;

                loop {
                    if in_pos == in_valid && rem > 0 {
                        let want = (rem as usize).min(in_buf.len());
                        reader.read_exact_at(cur, &mut in_buf[..want])?;
                        cur += want as u64;
                        rem -= want as u64;
                        in_pos = 0;
                        in_valid = want;
                    }
                    let flush = if rem == 0 && in_pos == in_valid {
                        MZFlush::Finish
                    } else {
                        MZFlush::None
                    };
                    let sr = inflate(
                        &mut inflate_state,
                        &in_buf[in_pos..in_valid],
                        &mut out_buf,
                        flush,
                    );
                    in_pos += sr.bytes_consumed;
                    if sr.bytes_written > 0 {
                        written_entry = written_entry.saturating_add(sr.bytes_written as u64);
                        if written_entry > limits.max_entry_bytes
                            || report.total_bytes.saturating_add(written_entry)
                                > limits.max_total_bytes
                        {
                            break;
                        }
                        let chunk = &out_buf[..sr.bytes_written];
                        crc.update(chunk);
                        sink.write_file_chunk(handle, chunk)?;
                    }
                    match sr.status {
                        Ok(MZStatus::StreamEnd) => {
                            stream_done = true;
                            break;
                        }
                        Ok(MZStatus::Ok) | Ok(MZStatus::NeedDict) => {
                            if sr.bytes_consumed == 0 && sr.bytes_written == 0 && rem == 0 {
                                break;
                            }
                        }
                        Err(e) => {
                            break_err_res(format!("DEFLATE error in '{}': {:?}", entry.name, e))?;
                        }
                    }
                }
                if written_entry > limits.max_entry_bytes
                    || report.total_bytes.saturating_add(written_entry) > limits.max_total_bytes
                {
                    Err(format!("ZIP bomb limit exceeded on '{}'", entry.name))
                } else if !stream_done {
                    Err(format!("ZIP truncated DEFLATE stream in '{}'", entry.name))
                } else {
                    Ok(())
                }
            }
            other => Err(format!(
                "ZIP unsupported compression method {other} for '{}'",
                entry.name
            )),
        };

        let close_res = sink.close_file(handle);
        extract_res?;
        close_res?;

        let actual_crc = crc.finalize();
        if entry.crc32 != 0 && actual_crc != entry.crc32 {
            return Err(format!(
                "ZIP CRC-32 mismatch on '{}' (expected {:08x}, got {:08x})",
                entry.name, entry.crc32, actual_crc
            ));
        }

        report.files_extracted += 1;
        report.total_bytes = report.total_bytes.saturating_add(written_entry);
        on_progress(&entry.name, idx + 1, total_u32);
    }

    Ok(report)
}

#[inline]
fn break_err_res(msg: String) -> Result<(), String> {
    Err(msg)
}

// ============================================================================
// Streaming TAR.GZ Extractor (RFC 1952 GZIP + POSIX USTAR / PAX / GNU LongName)
// ============================================================================

fn parse_octal_u64(field: &[u8]) -> Result<u64, String> {
    // Handle GNU base-256 binary encoding (high bit set on first byte)
    if let Some(&first) = field.first() {
        if (first & 0x80) != 0 {
            let mut val = (first & 0x7F) as u64;
            for &b in &field[1..] {
                val = (val << 8) | (b as u64);
            }
            return Ok(val);
        }
    }
    let mut start = 0usize;
    while start < field.len() && (field[start] == b' ' || field[start] == 0) {
        start += 1;
    }
    let mut end = field.len();
    while end > start && (field[end - 1] == b' ' || field[end - 1] == 0) {
        end -= 1;
    }
    if start == end {
        return Ok(0);
    }
    let mut val = 0u64;
    for &b in &field[start..end] {
        if !(b'0'..=b'7').contains(&b) {
            return Err(String::from("invalid octal digit in TAR header"));
        }
        val = val
            .checked_mul(8)
            .and_then(|v| v.checked_add((b - b'0') as u64))
            .ok_or_else(|| String::from("TAR octal field overflow"))?;
    }
    Ok(val)
}

fn cstr_trim(field: &[u8]) -> &str {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    core::str::from_utf8(&field[..end]).unwrap_or("")
}

fn verify_tar_checksum(hdr: &[u8; 512]) -> bool {
    let Ok(expected) = parse_octal_u64(&hdr[148..156]) else {
        return false;
    };
    let mut unsigned_sum = 0u64;
    let mut signed_sum = 0i64;
    for (i, &b) in hdr.iter().enumerate() {
        let v = if (148..156).contains(&i) { b' ' } else { b };
        unsigned_sum += v as u64;
        signed_sum += (v as i8) as i64;
    }
    unsigned_sum == expected || (signed_sum >= 0 && (signed_sum as u64) == expected)
}

fn parse_pax_path(data: &[u8]) -> Option<String> {
    let mut pos = 0usize;
    while pos < data.len() {
        let Some(sp) = data[pos..].iter().position(|&b| b == b' ') else {
            break;
        };
        let len_str = core::str::from_utf8(&data[pos..pos + sp]).ok()?;
        let rec_len: usize = len_str.parse().ok()?;
        if rec_len == 0 || pos + rec_len > data.len() {
            break;
        }
        let rec = &data[pos + sp + 1..pos + rec_len];
        let trimmed = rec.strip_suffix(b"\n").unwrap_or(rec);
        if let Some(val) = trimmed.strip_prefix(b"path=") {
            if let Ok(s) = core::str::from_utf8(val) {
                return Some(String::from(s));
            }
        }
        pos += rec_len;
    }
    None
}

enum TarPhase {
    Header { buf: [u8; 512], filled: usize },
    FileData { handle: u32, rem: u64, pad: usize },
    MetaData { kind: u8, buf: Vec<u8>, rem: usize, pad: usize },
    SkipData { rem: u64, pad: usize },
    Done,
}

struct TarStreamExtractor {
    phase: TarPhase,
    zero_blocks: u8,
    pending_gnu_longname: Option<String>,
    pending_pax_path: Option<String>,
    limits: ExtractLimits,
    report: ExtractReport,
}

impl TarStreamExtractor {
    fn new(limits: ExtractLimits) -> Self {
        Self {
            phase: TarPhase::Header {
                buf: [0u8; 512],
                filled: 0,
            },
            zero_blocks: 0,
            pending_gnu_longname: None,
            pending_pax_path: None,
            limits,
            report: ExtractReport::default(),
        }
    }

    fn feed<S: ExtractSink>(
        &mut self,
        mut input: &[u8],
        sink: &mut S,
        on_entry: &mut dyn FnMut(&str, u32),
    ) -> Result<(), String> {
        while !input.is_empty() {
            match &mut self.phase {
                TarPhase::Done => break,
                TarPhase::Header { buf, filled } => {
                    let take = (512 - *filled).min(input.len());
                    buf[*filled..*filled + take].copy_from_slice(&input[..take]);
                    *filled += take;
                    input = &input[take..];
                    if *filled == 512 {
                        let hdr = *buf;
                        self.process_header(&hdr, sink, on_entry)?;
                    }
                }
                TarPhase::FileData { handle, rem, pad } => {
                    if *rem > 0 {
                        let take = (*rem as usize).min(input.len());
                        let h = *handle;
                        sink.write_file_chunk(h, &input[..take])?;
                        *rem -= take as u64;
                        self.report.total_bytes =
                            self.report.total_bytes.saturating_add(take as u64);
                        input = &input[take..];
                        if *rem == 0 {
                            sink.close_file(h)?;
                            self.report.files_extracted += 1;
                            if *pad == 0 {
                                self.phase = TarPhase::Header {
                                    buf: [0u8; 512],
                                    filled: 0,
                                };
                            }
                        }
                    } else if *pad > 0 {
                        let take = (*pad).min(input.len());
                        *pad -= take;
                        input = &input[take..];
                        if *pad == 0 {
                            self.phase = TarPhase::Header {
                                buf: [0u8; 512],
                                filled: 0,
                            };
                        }
                    }
                }
                TarPhase::MetaData { kind, buf, rem, pad } => {
                    if *rem > 0 {
                        let take = (*rem).min(input.len());
                        buf.extend_from_slice(&input[..take]);
                        *rem -= take;
                        input = &input[take..];
                    } else if *pad > 0 {
                        let take = (*pad).min(input.len());
                        *pad -= take;
                        input = &input[take..];
                    }
                    if *rem == 0 && *pad == 0 {
                        let meta_kind = *kind;
                        let meta_bytes = core::mem::take(buf);
                        if meta_kind == b'L' {
                            let end = meta_bytes
                                .iter()
                                .position(|&b| b == 0)
                                .unwrap_or(meta_bytes.len());
                            if let Ok(s) = core::str::from_utf8(&meta_bytes[..end]) {
                                self.pending_gnu_longname = Some(String::from(s));
                            }
                        } else if meta_kind == b'x' {
                            if let Some(p) = parse_pax_path(&meta_bytes) {
                                self.pending_pax_path = Some(p);
                            }
                        }
                        self.phase = TarPhase::Header {
                            buf: [0u8; 512],
                            filled: 0,
                        };
                    }
                }
                TarPhase::SkipData { rem, pad } => {
                    if *rem > 0 {
                        let take = (*rem as usize).min(input.len());
                        *rem -= take as u64;
                        input = &input[take..];
                    } else if *pad > 0 {
                        let take = (*pad).min(input.len());
                        *pad -= take;
                        input = &input[take..];
                    }
                    if *rem == 0 && *pad == 0 {
                        self.phase = TarPhase::Header {
                            buf: [0u8; 512],
                            filled: 0,
                        };
                    }
                }
            }
        }
        Ok(())
    }

    fn process_header<S: ExtractSink>(
        &mut self,
        hdr: &[u8; 512],
        sink: &mut S,
        on_entry: &mut dyn FnMut(&str, u32),
    ) -> Result<(), String> {
        if hdr.iter().all(|&b| b == 0) {
            self.zero_blocks = self.zero_blocks.saturating_add(1);
            if self.zero_blocks >= 2 {
                self.phase = TarPhase::Done;
            } else {
                self.phase = TarPhase::Header {
                    buf: [0u8; 512],
                    filled: 0,
                };
            }
            return Ok(());
        }
        self.zero_blocks = 0;

        if !verify_tar_checksum(hdr) {
            return Err(String::from("TAR header checksum mismatch"));
        }

        let size = parse_octal_u64(&hdr[124..136])?;
        let pad = ((512 - (size % 512)) % 512) as usize;
        let typeflag = hdr[156];

        // GNU LongName ('L') or PAX extended header ('x')
        if typeflag == b'L' || typeflag == b'x' {
            if size > 64 * 1024 {
                return Err(String::from("TAR extended metadata header too large"));
            }
            self.phase = TarPhase::MetaData {
                kind: typeflag,
                buf: Vec::with_capacity(size as usize),
                rem: size as usize,
                pad,
            };
            return Ok(());
        }

        // Resolve full entry path (PAX > GNU LongName > USTAR prefix+name)
        let raw_path = if let Some(p) = self.pending_pax_path.take() {
            self.pending_gnu_longname = None;
            p
        } else if let Some(p) = self.pending_gnu_longname.take() {
            p
        } else {
            let name = cstr_trim(&hdr[0..100]);
            let prefix = cstr_trim(&hdr[345..500]);
            if prefix.is_empty() {
                String::from(name)
            } else {
                format!("{prefix}/{name}")
            }
        };

        // Ignore global PAX header ('g') or symlinks/hardlinks/special files safely
        if !matches!(typeflag, 0 | b'0' | b'5') {
            self.phase = if size == 0 && pad == 0 {
                TarPhase::Header {
                    buf: [0u8; 512],
                    filled: 0,
                }
            } else {
                TarPhase::SkipData { rem: size, pad }
            };
            return Ok(());
        }

        let Some(clean_path) = sanitize_archive_path(&raw_path)? else {
            self.phase = if size == 0 && pad == 0 {
                TarPhase::Header {
                    buf: [0u8; 512],
                    filled: 0,
                }
            } else {
                TarPhase::SkipData { rem: size, pad }
            };
            return Ok(());
        };

        if self.report.files_extracted + self.report.dirs_created >= self.limits.max_entries {
            return Err(String::from("TAR exceeds max entry limit"));
        }

        if typeflag == b'5' || raw_path.ends_with('/') {
            sink.ensure_dir(&clean_path)?;
            self.report.dirs_created += 1;
            self.phase = if size == 0 && pad == 0 {
                TarPhase::Header {
                    buf: [0u8; 512],
                    filled: 0,
                }
            } else {
                TarPhase::SkipData { rem: size, pad }
            };
            return Ok(());
        }

        // Regular file
        if size > self.limits.max_entry_bytes {
            return Err(format!(
                "TAR entry '{}' exceeds max entry size ({size} bytes)",
                clean_path
            ));
        }
        if self.report.total_bytes.saturating_add(size) > self.limits.max_total_bytes {
            return Err(format!(
                "TAR total extracted size exceeds safety limit at '{clean_path}'"
            ));
        }

        on_entry(&clean_path, self.report.files_extracted + 1);
        let handle = sink.create_file(&clean_path)?;
        if size == 0 {
            sink.close_file(handle)?;
            self.report.files_extracted += 1;
            self.phase = TarPhase::Header {
                buf: [0u8; 512],
                filled: 0,
            };
        } else {
            self.phase = TarPhase::FileData {
                handle,
                rem: size,
                pad,
            };
        }
        Ok(())
    }

    fn finish(self) -> Result<ExtractReport, String> {
        match self.phase {
            TarPhase::Done => Ok(self.report),
            TarPhase::Header { filled: 0, .. } => Ok(self.report),
            _ => Err(String::from("TAR stream ended mid-entry (truncated archive)")),
        }
    }
}

/// Parses an RFC 1952 GZIP header at offset 0 and returns the byte offset where the raw DEFLATE
/// stream starts.
fn parse_gzip_header<R: ReadSeek>(reader: &mut R) -> Result<u64, String> {
    let file_len = reader.file_len();
    if file_len < 18 {
        return Err(String::from("GZIP file too short (< 18 bytes)"));
    }
    let mut hdr = [0u8; 10];
    reader.read_exact_at(0, &mut hdr)?;
    if hdr[0] != 0x1F || hdr[1] != 0x8B {
        return Err(String::from("invalid GZIP magic bytes"));
    }
    if hdr[2] != 8 {
        return Err(format!("unsupported GZIP method {}", hdr[2]));
    }
    let flg = hdr[3];
    let mut off = 10u64;

    // FEXTRA
    if (flg & 0x04) != 0 {
        let mut xlen_b = [0u8; 2];
        reader.read_exact_at(off, &mut xlen_b)?;
        off += 2 + u16::from_le_bytes(xlen_b) as u64;
    }
    // FNAME (NUL-terminated)
    if (flg & 0x08) != 0 {
        off = skip_cstr_at(reader, off, file_len)?;
    }
    // FCOMMENT (NUL-terminated)
    if (flg & 0x10) != 0 {
        off = skip_cstr_at(reader, off, file_len)?;
    }
    // FHCRC
    if (flg & 0x02) != 0 {
        off += 2;
    }
    if off + 8 > file_len {
        return Err(String::from("truncated GZIP header"));
    }
    Ok(off)
}

fn skip_cstr_at<R: ReadSeek>(reader: &mut R, mut off: u64, file_len: u64) -> Result<u64, String> {
    let mut b = [0u8; 64];
    let limit = off.saturating_add(4096).min(file_len);
    while off < limit {
        let want = (limit - off).min(64) as usize;
        let n = reader.read_at(off, &mut b[..want])?;
        if n == 0 {
            return Err(String::from("truncated GZIP header string"));
        }
        if let Some(pos) = b[..n].iter().position(|&c| c == 0) {
            return Ok(off + pos as u64 + 1);
        }
        off += n as u64;
    }
    Err(String::from("unterminated GZIP header string"))
}

pub fn extract_targz_streaming<R: ReadSeek, S: ExtractSink>(
    reader: &mut R,
    sink: &mut S,
    limits: ExtractLimits,
    mut on_entry: impl FnMut(&str, u32),
) -> Result<ExtractReport, String> {
    let file_len = reader.file_len();
    let deflate_start = parse_gzip_header(reader)?;
    let deflate_end = file_len - 8;

    let mut inflate_state = InflateState::new_boxed(DataFormat::Raw);
    let mut in_buf = vec![0u8; 32 * 1024];
    let mut out_buf = vec![0u8; 64 * 1024];
    let mut crc = Crc32Hasher::new();
    let mut isize_acc = 0u32;
    let mut tar = TarStreamExtractor::new(limits);

    let mut cur = deflate_start;
    let mut rem = deflate_end - deflate_start;
    let mut in_pos = 0usize;
    let mut in_valid = 0usize;
    let mut stream_done = false;

    loop {
        if in_pos == in_valid && rem > 0 {
            let want = (rem as usize).min(in_buf.len());
            reader.read_exact_at(cur, &mut in_buf[..want])?;
            cur += want as u64;
            rem -= want as u64;
            in_pos = 0;
            in_valid = want;
        }
        let flush = if rem == 0 && in_pos == in_valid {
            MZFlush::Finish
        } else {
            MZFlush::None
        };
        let sr = inflate(
            &mut inflate_state,
            &in_buf[in_pos..in_valid],
            &mut out_buf,
            flush,
        );
        in_pos += sr.bytes_consumed;
        if sr.bytes_written > 0 {
            let chunk = &out_buf[..sr.bytes_written];
            crc.update(chunk);
            isize_acc = isize_acc.wrapping_add(sr.bytes_written as u32);
            tar.feed(chunk, sink, &mut on_entry)?;
        }
        match sr.status {
            Ok(MZStatus::StreamEnd) => {
                stream_done = true;
                break;
            }
            Ok(MZStatus::Ok) | Ok(MZStatus::NeedDict) => {
                if sr.bytes_consumed == 0 && sr.bytes_written == 0 && rem == 0 {
                    break;
                }
            }
            Err(e) => {
                return Err(format!("GZIP DEFLATE error: {e:?}"));
            }
        }
    }

    if !stream_done {
        return Err(String::from("truncated GZIP DEFLATE stream"));
    }

    // Verify RFC 1952 8-byte trailer (CRC-32 + ISIZE mod 2^32)
    let mut trailer = [0u8; 8];
    reader.read_exact_at(file_len - 8, &mut trailer)?;
    let expected_crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let expected_isize = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    let actual_crc = crc.finalize();
    if actual_crc != expected_crc {
        return Err(format!(
            "GZIP CRC-32 mismatch (expected {:08x}, got {:08x})",
            expected_crc, actual_crc
        ));
    }
    if isize_acc != expected_isize {
        return Err(format!(
            "GZIP ISIZE mismatch (expected {expected_isize}, got {isize_acc})"
        ));
    }

    tar.finish()
}

/// Sub-slice `ReadSeek` view starting at a fixed byte offset (used for CRX3 -> embedded ZIP).
pub struct OffsetReader<'a, R: ReadSeek> {
    inner: &'a mut R,
    base: u64,
    len: u64,
}

impl<'a, R: ReadSeek> OffsetReader<'a, R> {
    pub fn new(inner: &'a mut R, base: u64) -> Result<Self, String> {
        let total = inner.file_len();
        if base >= total {
            return Err(String::from("CRX3 header exceeds archive length"));
        }
        Ok(Self {
            inner,
            base,
            len: total - base,
        })
    }
}

impl<'a, R: ReadSeek> ReadSeek for OffsetReader<'a, R> {
    fn file_len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, String> {
        if offset >= self.len {
            return Ok(0);
        }
        let avail = (self.len - offset).min(buf.len() as u64) as usize;
        self.inner.read_at(self.base + offset, &mut buf[..avail])
    }
}

/// Constant-RAM streaming CRX3 extractor (validates `Cr24` v3 header, then streams embedded ZIP).
pub fn extract_crx3_streaming<R, S, F>(
    reader: &mut R,
    sink: &mut S,
    limits: ExtractLimits,
    on_entry: F,
) -> Result<ExtractReport, String>
where
    R: ReadSeek,
    S: ExtractSink,
    F: FnMut(&str, u32, u32),
{
    let mut hdr = [0u8; 12];
    reader.read_exact_at(0, &mut hdr)?;
    if &hdr[0..4] != b"Cr24" {
        return Err(String::from("invalid CRX3 magic (expected Cr24)"));
    }
    let ver = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
    if ver != 3 {
        return Err(format!("unsupported CRX version {ver} (expected 3)"));
    }
    let hdr_len = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
    if hdr_len == 0 || hdr_len > 16 * 1024 * 1024 {
        return Err(format!("invalid CRX3 header length {hdr_len}"));
    }
    let zip_base = 12u64 + hdr_len as u64;
    let mut sub = OffsetReader::new(reader, zip_base)?;
    extract_zip_streaming(&mut sub, sink, limits, on_entry)
}

/// Validates file magic bytes when a rolling vendor release has no pinned SHA-256.
pub fn validate_magic(kind: crate::catalog::PackageKind, header: &[u8]) -> Result<(), String> {
    use crate::catalog::PackageKind;
    match kind {
        PackageKind::Zip => {
            if header.len() >= 4 && &header[0..4] == b"PK\x03\x04" {
                Ok(())
            } else {
                Err(String::from("downloaded file is not a valid ZIP (missing PK header)"))
            }
        }
        PackageKind::SevenZ => {
            if header.len() >= 6 && header[0..6] == crate::sevenz::SEVENZ_MAGIC {
                Ok(())
            } else {
                Err(String::from("downloaded file is not a valid 7z archive (missing 7z header)"))
            }
        }
        PackageKind::TarGz => {
            if header.len() >= 2 && header[0] == 0x1F && header[1] == 0x8B {
                Ok(())
            } else {
                Err(String::from("downloaded file is not a valid GZIP (.tar.gz)"))
            }
        }
        PackageKind::Crx3 | PackageKind::Omaha4Crx3 => {
            if header.len() >= 8
                && &header[0..4] == b"Cr24"
                && u32::from_le_bytes([header[4], header[5], header[6], header[7]]) == 3
            {
                Ok(())
            } else {
                Err(String::from("downloaded file is not a valid CRX3 archive (missing Cr24 v3 header)"))
            }
        }
        PackageKind::Exe | PackageKind::LocalOrPortal => {
            if header.len() >= 2 && &header[0..2] == b"MZ" {
                Ok(())
            } else {
                Err(String::from("downloaded file is not a valid Win64 PE executable (missing MZ)"))
            }
        }
        PackageKind::Msi => {
            const OLE_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
            if header.len() >= 8 && header[0..8] == OLE_MAGIC {
                Ok(())
            } else {
                Err(String::from("downloaded file is not a valid Windows MSI (missing OLE CFBF header)"))
            }
        }
    }
}

// ============================================================================
// Test & Interop Archive Builders (ZIP Store/Deflate + GZIP-TAR)
// ============================================================================

#[cfg(test)]
pub mod test_builders {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec;

    pub fn build_crx3(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let zip = build_zip(entries);
        let dummy_proto = b"CRX3-UPGET-TEST-HEADER-PROTOBUF";
        let mut out = Vec::with_capacity(12 + dummy_proto.len() + zip.len());
        out.extend_from_slice(b"Cr24");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&(dummy_proto.len() as u32).to_le_bytes());
        out.extend_from_slice(dummy_proto);
        out.extend_from_slice(&zip);
        out
    }

    pub fn build_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, raw, use_deflate) in entries {
            let local_off = out.len() as u32;
            let crc = crc32(raw);
            let (method, payload) = if use_deflate {
                (ZIP_METHOD_DEFLATE, compress_to_vec(raw, 6))
            } else {
                (ZIP_METHOD_STORE, raw.to_vec())
            };
            let nb = name.as_bytes();
            out.extend_from_slice(&ZIP_LOCAL_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&(1u16 << 11).to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(nb);
            out.extend_from_slice(&payload);

            cd.extend_from_slice(&ZIP_CENTRAL_SIG.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&(1u16 << 11).to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(nb);
        }
        let cd_off = out.len() as u32;
        let cd_len = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    pub fn build_targz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for &(name, data) in entries {
            let mut hdr = [0u8; 512];
            let nb = name.as_bytes();
            let copy_len = nb.len().min(100);
            hdr[..copy_len].copy_from_slice(&nb[..copy_len]);
            hdr[100..108].copy_from_slice(b"0000644\0");
            hdr[108..116].copy_from_slice(b"0000000\0");
            hdr[116..124].copy_from_slice(b"0000000\0");
            let sz_oct = format!("{:011o}\0", data.len());
            hdr[124..136].copy_from_slice(sz_oct.as_bytes());
            hdr[136..148].copy_from_slice(b"00000000000\0");
            hdr[148..156].fill(b' ');
            hdr[156] = b'0';
            hdr[257..263].copy_from_slice(b"ustar\0");
            hdr[263..265].copy_from_slice(b"00");
            let sum: u32 = hdr.iter().map(|&b| b as u32).sum();
            let chk = format!("{:06o}\0 ", sum);
            hdr[148..156].copy_from_slice(chk.as_bytes());
            tar.extend_from_slice(&hdr);
            tar.extend_from_slice(data);
            let pad = (512 - (data.len() % 512)) % 512;
            tar.resize(tar.len() + pad, 0);
        }
        tar.resize(tar.len() + 1024, 0);

        let deflated = compress_to_vec(&tar, 6);
        let c = crc32(&tar);
        let isz = tar.len() as u32;
        let mut gz = Vec::with_capacity(10 + deflated.len() + 8);
        gz.extend_from_slice(&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3]);
        gz.extend_from_slice(&deflated);
        gz.extend_from_slice(&c.to_le_bytes());
        gz.extend_from_slice(&isz.to_le_bytes());
        gz
    }
}
