//! Pure `no_std + alloc` archive engine for ArcBox Archive Manager.
//!
//! 100% original MIT-licensed implementation covering:
//! - Exact IEEE 802.3 CRC-32 (`0xEDB88320`)
//! - Exact FIPS 180-4 SHA-256
//! - Safe extraction path sanitizer (rejects traversal, absolute paths, NULs, drive letters)
//! - ZIP reader & writer (Store method 0 + raw Deflate method 8 via `miniz_oxide`)
//! - TAR (POSIX USTAR 512-byte header) reader & writer with checksum validation
//! - FreeModOS `.fmp` (`FMPK` v1) container inspector & builder with per-file SHA-256 checks

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

/// Upper bound on a single decompressed entry to guard against zip bombs on bare-metal RAM.
pub const MAX_DECOMPRESS_BYTES: usize = 8 * 1024 * 1024;
/// Upper bound on `.fmp` manifest size (matches `fmpkg.py`).
pub const FMP_MAX_MANIFEST: usize = 4096;
/// Upper bound on `.fmp` file count (matches `fmpkg.py`).
pub const FMP_MAX_FILES: usize = 256;
/// Upper bound on `.fmp` entry path length (matches `fmpkg.py`).
pub const FMP_MAX_PATH: usize = 128;

const ZIP_LOCAL_SIG: u32 = 0x0403_4b50;
const ZIP_CENTRAL_SIG: u32 = 0x0201_4b50;
const ZIP_EOCD_SIG: u32 = 0x0605_4b50;
const ZIP_METHOD_STORE: u16 = 0;
const ZIP_METHOD_DEFLATE: u16 = 8;
const ZIP_FLAG_UTF8: u16 = 1 << 11;

const FMP_MAGIC: &[u8; 4] = b"FMPK";
const FMP_FORMAT_V1: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveError {
    pub message: String,
}

impl ArchiveError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    Tar,
    Fmp,
}

impl ArchiveFormat {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::Tar => "TAR",
            Self::Fmp => "FMPK",
        }
    }

    pub const fn integrity_algo(self) -> &'static str {
        match self {
            Self::Zip => "CRC32",
            Self::Tar => "USTAR",
            Self::Fmp => "SHA-256",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionMethod {
    Store,
    Deflate,
    TarUstar,
    FmpRaw,
    Unknown(u16),
}

impl CompressionMethod {
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Store => "STR",
            Self::Deflate => "DEF",
            Self::TarUstar => "TAR",
            Self::FmpRaw => "FMP",
            Self::Unknown(_) => "UNK",
        }
    }

    pub const fn full_label(self) -> &'static str {
        match self {
            Self::Store => "Store (0)",
            Self::Deflate => "Deflate (8)",
            Self::TarUstar => "USTAR",
            Self::FmpRaw => "FMPK Raw",
            Self::Unknown(_) => "Unsupported",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipMethod {
    Auto,
    Store,
    Deflate,
}

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub name: String,
    pub is_dir: bool,
    pub raw_size: u64,
    pub packed_size: u64,
    pub method: CompressionMethod,
    pub crc32: u32,
    pub expected_crc32: Option<u32>,
    pub sha256: [u8; 32],
    pub expected_sha256: Option<[u8; 32]>,
    pub integrity_ok: bool,
    pub path_safe: bool,
    pub data: Vec<u8>,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct FmpManifest {
    pub id: String,
    pub version: String,
    pub name: String,
    pub summary: String,
    pub kind: String,
    pub abi: String,
    pub entry: String,
    pub caps: String,
}

#[derive(Debug, Clone)]
pub struct ParsedArchive {
    pub name: String,
    pub source_path: Option<String>,
    pub format: ArchiveFormat,
    pub entries: Vec<ArchiveEntry>,
    pub manifest: Option<FmpManifest>,
    pub archive_sha256: [u8; 32],
    pub warnings: Vec<String>,
}

impl ParsedArchive {
    pub fn file_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.is_dir).count()
    }

    pub fn dir_count(&self) -> usize {
        self.entries.iter().filter(|e| e.is_dir).count()
    }

    pub fn total_raw_bytes(&self) -> u64 {
        self.entries
            .iter()
            .fold(0u64, |acc, e| acc.saturating_add(e.raw_size))
    }

    pub fn total_packed_bytes(&self) -> u64 {
        self.entries
            .iter()
            .fold(0u64, |acc, e| acc.saturating_add(e.packed_size))
    }

    pub fn saved_ratio_pct(&self) -> u32 {
        calc_ratio_saved_pct(self.total_raw_bytes(), self.total_packed_bytes())
    }
}

// ============================================================================
// Exact IEEE 802.3 CRC-32 (reflected polynomial 0xEDB88320)
// ============================================================================

const fn build_crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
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
        table[i] = crc;
        i += 1;
    }
    table
}

static CRC32_TABLE: [u32; 256] = build_crc32_table();

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        let idx = ((crc ^ (b as u32)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[idx];
    }
    !crc
}

// ============================================================================
// Exact FIPS 180-4 SHA-256 (pure no_std)
// ============================================================================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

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
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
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

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let mut chunks = data.chunks_exact(64);
    for chunk in &mut chunks {
        let mut block = [0u8; 64];
        block.copy_from_slice(chunk);
        sha256_compress(&mut state, &block);
    }

    let rem = chunks.remainder();
    let mut last = [0u8; 64];
    last[..rem.len()].copy_from_slice(rem);
    last[rem.len()] = 0x80;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    if rem.len() >= 56 {
        sha256_compress(&mut state, &last);
        last = [0u8; 64];
    }
    last[56..64].copy_from_slice(&bit_len.to_be_bytes());
    sha256_compress(&mut state, &last);

    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn sha256_hex(digest: &[u8; 32]) -> String {
    bytes_to_hex(digest)
}

pub fn sha256_short(digest: &[u8; 32]) -> String {
    bytes_to_hex(&digest[..6])
}

// ============================================================================
// Safe Extraction Path Sanitizer
// ============================================================================

/// Validates and normalizes an archive entry path for safe extraction under a base directory.
///
/// Rejects:
/// - Empty paths or whitespace-only paths
/// - NUL bytes (`\0`) or ASCII control characters (`< 0x20`, `0x7F`)
/// - Absolute paths (leading `/` or `\`)
/// - Backslashes (`\`) and drive prefixes (`:`)
/// - Path traversal components (`.` or `..`)
/// - Trailing dots on segments (FAT32 aliasing safety)
/// - Excessive path depth (> 16) or length (> 220 bytes)
pub fn sanitize_extract_path(raw: &str) -> Result<String, ArchiveError> {
    if raw.is_empty() {
        return Err(ArchiveError::new("Empty entry path"));
    }
    if raw.len() > 220 {
        return Err(ArchiveError::new("Entry path exceeds 220-byte safety limit"));
    }
    for b in raw.bytes() {
        if b == 0 {
            return Err(ArchiveError::new("Rejected path containing NUL byte"));
        }
        if b < 0x20 || b == 0x7F {
            return Err(ArchiveError::new("Rejected path containing control character"));
        }
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(ArchiveError::new("Rejected absolute path"));
    }
    if raw.contains('\\') {
        return Err(ArchiveError::new("Rejected backslash in archive path"));
    }
    if raw.contains(':') {
        return Err(ArchiveError::new("Rejected drive or colon prefix in path"));
    }

    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(ArchiveError::new("Rejected root/empty path"));
    }

    let mut clean_parts: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            return Err(ArchiveError::new("Rejected empty path segment"));
        }
        if seg == "." || seg == ".." {
            return Err(ArchiveError::new("Rejected path traversal component ('..' or '.')"));
        }
        if seg.ends_with('.') {
            return Err(ArchiveError::new("Rejected trailing dot in filename (FAT32 safety)"));
        }
        if clean_parts.len() >= 16 {
            return Err(ArchiveError::new("Rejected path exceeding max nesting depth"));
        }
        clean_parts.push(seg);
    }

    if clean_parts.is_empty() {
        return Err(ArchiveError::new("No valid path components"));
    }
    Ok(clean_parts.join("/"))
}

// ============================================================================
// Safe Binary Readers (zero panic)
// ============================================================================

#[inline]
fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let s = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let s = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn read_u64_le(buf: &[u8], off: usize) -> Option<u64> {
    let s = buf.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

// ============================================================================
// ZIP Writer & Reader (Store method 0 + Deflate method 8)
// ============================================================================

struct ZipCentralRec {
    name: Vec<u8>,
    method: u16,
    crc: u32,
    comp_size: u32,
    raw_size: u32,
    local_offset: u32,
}

/// Stack-safe RFC 1951 raw Deflate compressor (LZ77 + Fixed Huffman).
///
/// Uses only heap `Vec` buffers (~16 KiB hash table on heap, <512 B stack) so it
/// never overflows FreeModOS's 64 KiB bare-metal user stack, while producing
/// standard RFC 1951 streams readable by `miniz_oxide`, unzip, and 7-Zip.
fn deflate_raw_heap(input: &[u8]) -> Vec<u8> {
    struct BitWriter {
        out: Vec<u8>,
        acc: u32,
        bits: u8,
    }
    impl BitWriter {
        fn new(cap: usize) -> Self {
            Self {
                out: Vec::with_capacity(cap),
                acc: 0,
                bits: 0,
            }
        }
        fn push_lsb(&mut self, val: u32, count: u8) {
            self.acc |= (val & ((1u32 << count) - 1)) << self.bits;
            self.bits += count;
            while self.bits >= 8 {
                self.out.push((self.acc & 0xFF) as u8);
                self.acc >>= 8;
                self.bits -= 8;
            }
        }
        fn push_huff(&mut self, code: u16, len: u8) {
            let mut rev = 0u32;
            for i in 0..len {
                if (code >> (len - 1 - i)) & 1 != 0 {
                    rev |= 1u32 << i;
                }
            }
            self.push_lsb(rev, len);
        }
        fn emit_lit(&mut self, sym: u16) {
            if sym <= 143 {
                self.push_huff(0x30 + sym, 8);
            } else if sym <= 255 {
                self.push_huff(0x190 + (sym - 144), 9);
            } else if sym <= 279 {
                self.push_huff(sym - 256, 7);
            } else {
                self.push_huff(0xC0 + (sym - 280), 8);
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.bits > 0 {
                self.out.push((self.acc & 0xFF) as u8);
            }
            self.out
        }
    }

    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    let mut bw = BitWriter::new(input.len() / 2 + 16);
    bw.push_lsb(1, 1); // BFINAL = 1
    bw.push_lsb(1, 2); // BTYPE = 01 (Fixed Huffman)

    let mut head: Vec<u32> = vec![u32::MAX; 4096];
    let n = input.len();
    let mut pos = 0usize;

    let hash3 = |buf: &[u8], i: usize| -> usize {
        let v = ((buf[i] as u32) << 16) ^ ((buf[i + 1] as u32) << 8) ^ (buf[i + 2] as u32);
        ((v.wrapping_mul(0x1E35_A7BD)) >> 20) as usize & 0x0FFF
    };

    while pos < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if pos + 3 <= n {
            let h = hash3(input, pos);
            let prev = head[h];
            head[h] = pos as u32;
            if prev != u32::MAX {
                let p = prev as usize;
                let dist = pos - p;
                if dist > 0 && dist <= 32_768 {
                    let max_l = (n - pos).min(258);
                    let mut l = 0usize;
                    while l < max_l && input[p + l] == input[pos + l] {
                        l += 1;
                    }
                    if l >= 3 {
                        best_len = l;
                        best_dist = dist;
                    }
                }
            }
        }
        if best_len >= 3 {
            let mut li = 28usize;
            while li > 0 && (best_len as u16) < LEN_BASE[li] {
                li -= 1;
            }
            bw.emit_lit(257 + li as u16);
            if LEN_EXTRA[li] > 0 {
                bw.push_lsb((best_len as u16 - LEN_BASE[li]) as u32, LEN_EXTRA[li]);
            }
            let mut di = 29usize;
            while di > 0 && (best_dist as u16) < DIST_BASE[di] {
                di -= 1;
            }
            bw.push_huff(di as u16, 5);
            if DIST_EXTRA[di] > 0 {
                bw.push_lsb((best_dist as u16 - DIST_BASE[di]) as u32, DIST_EXTRA[di]);
            }
            let end = (pos + best_len).min(n.saturating_sub(2));
            for k in (pos + 1)..end {
                let h = hash3(input, k);
                head[h] = k as u32;
            }
            pos += best_len;
        } else {
            bw.emit_lit(input[pos] as u16);
            pos += 1;
        }
    }

    bw.emit_lit(256); // EOB
    bw.finish()
}

/// Encode entries into a standards-compliant ZIP archive (Local File Headers +
/// Central Directory + EOCD) using IEEE CRC32 and Store (0) / Deflate (8).
pub fn write_zip(entries: &[(&str, &[u8], ZipMethod)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<ZipCentralRec> = Vec::with_capacity(entries.len());

    // Fixed reproducible DOS timestamp: 2026-01-01 00:00:00
    let dos_time: u16 = 0x0000;
    let dos_date: u16 = ((2026 - 1980) << 9) | (1 << 5) | 1;

    for &(name, raw, req_method) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32(raw);

        let (method, payload): (u16, Vec<u8>) = match req_method {
            ZipMethod::Store => (ZIP_METHOD_STORE, raw.to_vec()),
            ZipMethod::Deflate => {
                let comp = deflate_raw_heap(raw);
                (ZIP_METHOD_DEFLATE, comp)
            }
            ZipMethod::Auto => {
                if raw.len() >= 16 {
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

        // Local File Header (30 bytes + name)
        out.extend_from_slice(&ZIP_LOCAL_SIG.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed: 2.0
        out.extend_from_slice(&ZIP_FLAG_UTF8.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&raw_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        central.push(ZipCentralRec {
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
        // Central Directory File Header (46 bytes + name)
        out.extend_from_slice(&ZIP_CENTRAL_SIG.to_le_bytes());
        out.extend_from_slice(&((3u16 << 8) | 20u16).to_le_bytes()); // Unix + 2.0
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&ZIP_FLAG_UTF8.to_le_bytes());
        out.extend_from_slice(&rec.method.to_le_bytes());
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&rec.crc.to_le_bytes());
        out.extend_from_slice(&rec.comp_size.to_le_bytes());
        out.extend_from_slice(&rec.raw_size.to_le_bytes());
        out.extend_from_slice(&(rec.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        out.extend_from_slice(&0u16.to_le_bytes()); // disk start
        out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        out.extend_from_slice(&(0o100644u32 << 16).to_le_bytes()); // external attrs
        out.extend_from_slice(&rec.local_offset.to_le_bytes());
        out.extend_from_slice(&rec.name);
    }
    let cd_size = (out.len() as u32).saturating_sub(cd_offset);

    // End of Central Directory Record (22 bytes)
    let count = central.len().min(u16::MAX as usize) as u16;
    out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    out
}

fn find_zip_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let min_pos = bytes.len().saturating_sub(22 + 65535);
    let mut pos = bytes.len() - 22;
    loop {
        if read_u32_le(bytes, pos) == Some(ZIP_EOCD_SIG) {
            let comment_len = read_u16_le(bytes, pos + 20)? as usize;
            if pos + 22 + comment_len == bytes.len() {
                return Some(pos);
            }
        }
        if pos == min_pos {
            break;
        }
        pos -= 1;
    }
    None
}

/// Parse a ZIP archive safely from bytes (supports Store 0 & Deflate 8, validates CRC32).
pub fn parse_zip(
    name: &str,
    source_path: Option<String>,
    bytes: &[u8],
) -> Result<ParsedArchive, ArchiveError> {
    let eocd_off =
        find_zip_eocd(bytes).ok_or_else(|| ArchiveError::new("ZIP EOCD record not found"))?;

    let entry_count = read_u16_le(bytes, eocd_off + 10)
        .ok_or_else(|| ArchiveError::new("Truncated ZIP EOCD"))? as usize;
    let cd_size = read_u32_le(bytes, eocd_off + 12)
        .ok_or_else(|| ArchiveError::new("Truncated ZIP CD size"))? as usize;
    let cd_offset = read_u32_le(bytes, eocd_off + 16)
        .ok_or_else(|| ArchiveError::new("Truncated ZIP CD offset"))? as usize;

    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| ArchiveError::new("ZIP Central Directory overflow"))?;
    if cd_end > bytes.len() {
        return Err(ArchiveError::new("ZIP Central Directory exceeds file bounds"));
    }

    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    let mut pos = cd_offset;

    for idx in 0..entry_count.min(4096) {
        if pos >= cd_end {
            warnings.push(format!("Central directory ended early at entry {idx}"));
            break;
        }
        if read_u32_le(bytes, pos) != Some(ZIP_CENTRAL_SIG) {
            return Err(ArchiveError::new(format!(
                "Invalid ZIP Central Directory signature at offset {pos}"
            )));
        }
        let method_raw = read_u16_le(bytes, pos + 10)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP CD method"))?;
        let exp_crc = read_u32_le(bytes, pos + 16)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP CD CRC32"))?;
        let comp_size = read_u32_le(bytes, pos + 20)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP CD compressed size"))?;
        let raw_size = read_u32_le(bytes, pos + 24)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP CD uncompressed size"))?;
        let name_len = read_u16_le(bytes, pos + 28)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP CD name len"))?
            as usize;
        let extra_len = read_u16_le(bytes, pos + 30)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP CD extra len"))?
            as usize;
        let comment_len = read_u16_le(bytes, pos + 32)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP CD comment len"))?
            as usize;
        let local_off = read_u32_le(bytes, pos + 42)
            .ok_or_else(|| ArchiveError::new("Truncated ZIP local header offset"))?
            as usize;

        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| ArchiveError::new("ZIP name length overflow"))?;
        let next_pos = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or_else(|| ArchiveError::new("ZIP CD record overflow"))?;
        if next_pos > cd_end {
            return Err(ArchiveError::new("ZIP CD entry truncated"));
        }

        let entry_name = String::from_utf8_lossy(&bytes[name_start..name_end]).into_owned();
        let is_dir = entry_name.ends_with('/');
        let path_safe = sanitize_extract_path(&entry_name).is_ok();
        if !path_safe {
            warnings.push(format!("Unsafe path blocked: {entry_name}"));
        }

        // Inspect Local File Header
        let mut note = String::new();
        let mut data = Vec::new();
        let mut integrity_ok = false;
        let method = match method_raw {
            ZIP_METHOD_STORE => CompressionMethod::Store,
            ZIP_METHOD_DEFLATE => CompressionMethod::Deflate,
            other => CompressionMethod::Unknown(other),
        };

        if read_u32_le(bytes, local_off) != Some(ZIP_LOCAL_SIG) {
            note = String::from("Missing local file header");
        } else {
            let l_name_len = read_u16_le(bytes, local_off + 26).unwrap_or(0) as usize;
            let l_extra_len = read_u16_le(bytes, local_off + 28).unwrap_or(0) as usize;
            let data_start = local_off
                .saturating_add(30)
                .saturating_add(l_name_len)
                .saturating_add(l_extra_len);
            let data_end = data_start.saturating_add(comp_size as usize);

            if data_end > bytes.len() {
                note = String::from("Truncated compressed payload");
            } else {
                let comp_slice = &bytes[data_start..data_end];
                match method {
                    CompressionMethod::Store => {
                        if comp_slice.len() > MAX_DECOMPRESS_BYTES {
                            note = String::from("Entry exceeds 8 MiB memory cap");
                        } else {
                            data = comp_slice.to_vec();
                            let got_crc = crc32(&data);
                            integrity_ok = got_crc == exp_crc && data.len() as u32 == raw_size;
                            if !integrity_ok {
                                note = format!(
                                    "CRC32 mismatch: got {:08X}, expected {:08X}",
                                    got_crc, exp_crc
                                );
                            }
                        }
                    }
                    CompressionMethod::Deflate => {
                        match miniz_oxide::inflate::decompress_to_vec_with_limit(
                            comp_slice,
                            MAX_DECOMPRESS_BYTES,
                        ) {
                            Ok(decompressed) => {
                                let got_crc = crc32(&decompressed);
                                integrity_ok =
                                    got_crc == exp_crc && decompressed.len() as u32 == raw_size;
                                if !integrity_ok {
                                    note = format!(
                                        "CRC32 mismatch: got {:08X}, expected {:08X}",
                                        got_crc, exp_crc
                                    );
                                }
                                data = decompressed;
                            }
                            Err(_) => {
                                note = String::from("Deflate stream corrupted or too large");
                            }
                        }
                    }
                    CompressionMethod::Unknown(m) => {
                        note = format!("Unsupported ZIP compression method {m}");
                    }
                    _ => {}
                }
            }
        }

        let got_crc = crc32(&data);
        let digest = sha256(&data);

        entries.push(ArchiveEntry {
            name: entry_name,
            is_dir,
            raw_size: raw_size as u64,
            packed_size: comp_size as u64,
            method,
            crc32: got_crc,
            expected_crc32: Some(exp_crc),
            sha256: digest,
            expected_sha256: None,
            integrity_ok,
            path_safe,
            data,
            note,
        });

        pos = next_pos;
    }

    Ok(ParsedArchive {
        name: String::from(name),
        source_path,
        format: ArchiveFormat::Zip,
        entries,
        manifest: None,
        archive_sha256: sha256(bytes),
        warnings,
    })
}

// ============================================================================
// TAR (POSIX USTAR 512-byte Header) Writer & Reader
// ============================================================================

fn write_tar_octal(field: &mut [u8], value: u64) {
    if field.is_empty() {
        return;
    }
    let digits = field.len() - 1;
    let mut v = value;
    for i in (0..digits).rev() {
        field[i] = b'0' + ((v & 7) as u8);
        v >>= 3;
    }
    field[digits] = 0;
}

fn parse_tar_octal(field: &[u8]) -> Option<u64> {
    // Handle GNU base-256 extension (high bit set on first byte) safely
    if let Some(&first) = field.first() {
        if (first & 0x80) != 0 {
            let mut val = (first & 0x7F) as u64;
            for &b in &field[1..] {
                val = val.checked_shl(8)?.checked_add(b as u64)?;
            }
            return Some(val);
        }
    }
    let mut val = 0u64;
    let mut seen_digit = false;
    for &b in field {
        if b == 0 || b == b' ' {
            if seen_digit {
                break;
            }
            continue;
        }
        if !(b'0'..=b'7').contains(&b) {
            return None;
        }
        seen_digit = true;
        val = val.checked_mul(8)?.checked_add((b - b'0') as u64)?;
    }
    Some(val)
}

fn tar_header_checksums(block: &[u8; 512]) -> (u32, i32) {
    let mut unsigned_sum: u32 = 0;
    let mut signed_sum: i32 = 0;
    for (i, &b) in block.iter().enumerate() {
        let v = if (148..156).contains(&i) { b' ' } else { b };
        unsigned_sum = unsigned_sum.wrapping_add(v as u32);
        signed_sum = signed_sum.wrapping_add((v as i8) as i32);
    }
    (unsigned_sum, signed_sum)
}

fn cstr_slice(field: &[u8]) -> &[u8] {
    match field.iter().position(|&b| b == 0) {
        Some(end) => &field[..end],
        None => field,
    }
}

/// Encode entries into a POSIX USTAR 512-byte TAR archive with valid header checksums.
pub fn write_tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let fixed_mtime: u64 = 1_767_225_600; // 2026-01-01 00:00:00 UTC

    for &(raw_name, data) in entries {
        let mut hdr = [0u8; 512];
        let is_dir = raw_name.ends_with('/');

        // Split into USTAR prefix (155B) + name (100B) if needed
        let name_bytes = raw_name.as_bytes();
        if name_bytes.len() <= 100 {
            hdr[..name_bytes.len()].copy_from_slice(name_bytes);
        } else if let Some(split) = raw_name.rfind('/') {
            let prefix = &name_bytes[..split];
            let leaf = &name_bytes[split + 1..];
            let p_len = prefix.len().min(155);
            let l_len = leaf.len().min(100);
            hdr[..l_len].copy_from_slice(&leaf[..l_len]);
            hdr[345..345 + p_len].copy_from_slice(&prefix[..p_len]);
        } else {
            hdr[..100].copy_from_slice(&name_bytes[..100]);
        }

        write_tar_octal(&mut hdr[100..108], if is_dir { 0o755 } else { 0o644 });
        write_tar_octal(&mut hdr[108..116], 0);
        write_tar_octal(&mut hdr[116..124], 0);
        write_tar_octal(&mut hdr[124..136], if is_dir { 0 } else { data.len() as u64 });
        write_tar_octal(&mut hdr[136..148], fixed_mtime);

        // Checksum placeholder (8 spaces)
        hdr[148..156].fill(b' ');
        hdr[156] = if is_dir { b'5' } else { b'0' };
        // USTAR magic + version
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        hdr[265..272].copy_from_slice(b"freemod");
        hdr[297..304].copy_from_slice(b"freemod");

        let (sum, _) = tar_header_checksums(&hdr);
        write_tar_octal(&mut hdr[148..155], sum as u64);
        hdr[155] = b' ';

        out.extend_from_slice(&hdr);
        if !is_dir && !data.is_empty() {
            out.extend_from_slice(data);
            let rem = data.len() % 512;
            if rem != 0 {
                out.resize(out.len() + (512 - rem), 0);
            }
        }
    }

    // Standard TAR end-of-archive marker: two 512-byte zero blocks
    out.resize(out.len() + 1024, 0);
    out
}

/// Parse a POSIX USTAR TAR archive safely from bytes with strict header checksum verification.
pub fn parse_tar(
    name: &str,
    source_path: Option<String>,
    bytes: &[u8],
) -> Result<ParsedArchive, ArchiveError> {
    if bytes.len() < 512 {
        return Err(ArchiveError::new("TAR archive smaller than 512-byte header block"));
    }

    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    let mut offset = 0usize;
    let mut zero_blocks = 0usize;

    while offset + 512 <= bytes.len() && entries.len() < 4096 {
        let mut block = [0u8; 512];
        block.copy_from_slice(&bytes[offset..offset + 512]);
        offset += 512;

        if block.iter().all(|&b| b == 0) {
            zero_blocks += 1;
            if zero_blocks >= 2 {
                break;
            }
            continue;
        }
        zero_blocks = 0;

        let stored_sum = parse_tar_octal(&block[148..156]);
        let (calc_u, calc_s) = tar_header_checksums(&block);
        let checksum_ok = stored_sum
            .map(|s| s == calc_u as u64 || (calc_s >= 0 && s == calc_s as u64))
            .unwrap_or(false);

        if !checksum_ok && entries.is_empty() {
            return Err(ArchiveError::new("Invalid TAR header checksum"));
        }

        let size = parse_tar_octal(&block[124..136])
            .ok_or_else(|| ArchiveError::new("Invalid TAR entry size field"))?;
        let typeflag = block[156];
        let is_dir = typeflag == b'5';

        let raw_name = String::from_utf8_lossy(cstr_slice(&block[0..100])).into_owned();
        let prefix_bytes = cstr_slice(&block[345..500]);
        let full_name = if !prefix_bytes.is_empty() && &block[257..262] == b"ustar" {
            let prefix = String::from_utf8_lossy(prefix_bytes);
            format!("{prefix}/{raw_name}")
        } else {
            raw_name
        };

        let size_usize = usize::try_from(size)
            .map_err(|_| ArchiveError::new("TAR entry size overflows address space"))?;
        let padded = size_usize
            .checked_add(511)
            .map(|v| v & !511)
            .ok_or_else(|| ArchiveError::new("TAR padded size overflow"))?;

        let mut note = String::new();
        let mut integrity_ok = checksum_ok;
        if !checksum_ok {
            note = String::from("TAR USTAR header checksum mismatch");
            warnings.push(format!("Checksum mismatch on {full_name}"));
        }

        let data = if is_dir {
            Vec::new()
        } else if offset.checked_add(size_usize).is_none_or(|end| end > bytes.len()) {
            integrity_ok = false;
            note = String::from("Truncated TAR entry payload");
            let avail = bytes.len().saturating_sub(offset);
            let slice = bytes[offset..offset + avail.min(MAX_DECOMPRESS_BYTES)].to_vec();
            offset = bytes.len();
            slice
        } else if size_usize > MAX_DECOMPRESS_BYTES {
            integrity_ok = false;
            note = String::from("Entry exceeds 8 MiB memory cap");
            offset = offset.saturating_add(padded);
            Vec::new()
        } else {
            let payload = bytes[offset..offset + size_usize].to_vec();
            offset = offset.saturating_add(padded);
            payload
        };

        // Only expose regular files ('0' / '\0') and directories ('5'); skip PAX metadata
        if typeflag != b'0' && typeflag != 0 && typeflag != b'5' {
            continue;
        }

        let path_safe = sanitize_extract_path(&full_name).is_ok();
        if !path_safe {
            warnings.push(format!("Unsafe path blocked: {full_name}"));
        }
        let crc = crc32(&data);
        let digest = sha256(&data);

        entries.push(ArchiveEntry {
            name: full_name,
            is_dir,
            raw_size: size,
            packed_size: size,
            method: CompressionMethod::TarUstar,
            crc32: crc,
            expected_crc32: Some(crc),
            sha256: digest,
            expected_sha256: None,
            integrity_ok,
            path_safe,
            data,
            note,
        });
    }

    Ok(ParsedArchive {
        name: String::from(name),
        source_path,
        format: ArchiveFormat::Tar,
        entries,
        manifest: None,
        archive_sha256: sha256(bytes),
        warnings,
    })
}

// ============================================================================
// FreeModOS `.fmp` (`FMPK` v1) Package Inspector & Builder
// ============================================================================

fn parse_fmp_manifest(text: &str) -> FmpManifest {
    let mut m = FmpManifest::default();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once(' ') {
            let val = v.trim();
            match k {
                "id" => m.id = val.to_string(),
                "version" => m.version = val.to_string(),
                "name" => m.name = val.to_string(),
                "summary" => m.summary = val.to_string(),
                "kind" => m.kind = val.to_string(),
                "abi" => m.abi = val.to_string(),
                "entry" => m.entry = val.to_string(),
                "caps" => m.caps = val.to_string(),
                _ => {}
            }
        }
    }
    m
}

/// Build a valid FreeModOS `.fmp` (`FMPK` v1) binary container matching `fmpkg.py`.
pub fn build_fmp(manifest_text: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest_bytes = manifest_text.as_bytes();
    let count = files.len().min(FMP_MAX_FILES) as u16;
    let mut out = Vec::new();
    out.extend_from_slice(FMP_MAGIC);
    out.extend_from_slice(&FMP_FORMAT_V1.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(manifest_bytes);

    for &(path, payload) in files.iter().take(count as usize) {
        let pbytes = path.as_bytes();
        let digest = sha256(payload);
        out.extend_from_slice(&(pbytes.len() as u16).to_le_bytes());
        out.extend_from_slice(pbytes);
        out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        out.extend_from_slice(&digest);
    }

    for &(_, payload) in files.iter().take(count as usize) {
        out.extend_from_slice(payload);
    }
    out
}

/// Parse and verify a FreeModOS `.fmp` (`FMPK` v1) package container with per-file SHA-256.
pub fn parse_fmp(
    name: &str,
    source_path: Option<String>,
    bytes: &[u8],
) -> Result<ParsedArchive, ArchiveError> {
    if bytes.len() < 12 || &bytes[0..4] != FMP_MAGIC {
        return Err(ArchiveError::new("Not a FreeModOS .fmp package (missing FMPK magic)"));
    }
    let fmt = read_u16_le(bytes, 4).ok_or_else(|| ArchiveError::new("Truncated FMP header"))?;
    let count =
        read_u16_le(bytes, 6).ok_or_else(|| ArchiveError::new("Truncated FMP count"))? as usize;
    let mlen = read_u32_le(bytes, 8)
        .ok_or_else(|| ArchiveError::new("Truncated FMP manifest len"))? as usize;

    if fmt != FMP_FORMAT_V1 {
        return Err(ArchiveError::new(format!("Unsupported FMPK format version {fmt}")));
    }
    if count == 0 || count > FMP_MAX_FILES {
        return Err(ArchiveError::new(format!("Invalid FMPK file count {count}")));
    }
    if mlen > FMP_MAX_MANIFEST {
        return Err(ArchiveError::new("FMPK manifest exceeds 4 KiB limit"));
    }

    let mut at = 12usize
        .checked_add(mlen)
        .ok_or_else(|| ArchiveError::new("FMPK manifest overflow"))?;
    if at > bytes.len() {
        return Err(ArchiveError::new("Truncated FMPK manifest"));
    }

    let manifest_str = core::str::from_utf8(&bytes[12..at])
        .map_err(|_| ArchiveError::new("FMPK manifest is not valid UTF-8"))?;
    let manifest = parse_fmp_manifest(manifest_str);

    let mut table: Vec<(String, u64, [u8; 32])> = Vec::with_capacity(count);
    for _ in 0..count {
        let plen = read_u16_le(bytes, at)
            .ok_or_else(|| ArchiveError::new("Truncated FMPK file table"))?
            as usize;
        if plen == 0 || plen > FMP_MAX_PATH {
            return Err(ArchiveError::new("Invalid FMPK entry path length"));
        }
        let rec_end = at
            .checked_add(2)
            .and_then(|v| v.checked_add(plen))
            .and_then(|v| v.checked_add(40))
            .ok_or_else(|| ArchiveError::new("FMPK table overflow"))?;
        if rec_end > bytes.len() {
            return Err(ArchiveError::new("Truncated FMPK file table entry"));
        }
        let path = core::str::from_utf8(&bytes[at + 2..at + 2 + plen])
            .map_err(|_| ArchiveError::new("FMPK file path is not valid UTF-8"))?
            .to_string();
        let meta_off = at + 2 + plen;
        let size = read_u64_le(bytes, meta_off)
            .ok_or_else(|| ArchiveError::new("Truncated FMPK file size"))?;
        let mut expected_sha = [0u8; 32];
        expected_sha.copy_from_slice(&bytes[meta_off + 8..meta_off + 40]);
        table.push((path, size, expected_sha));
        at = rec_end;
    }

    let mut entries = Vec::with_capacity(count);
    let mut warnings = Vec::new();

    for (path, size, expected_sha) in table {
        let size_usize = usize::try_from(size)
            .map_err(|_| ArchiveError::new("FMPK file size overflow"))?;
        let payload_end = at
            .checked_add(size_usize)
            .ok_or_else(|| ArchiveError::new("FMPK payload offset overflow"))?;
        if payload_end > bytes.len() {
            return Err(ArchiveError::new(format!(
                "FMPK payload truncated for {path}"
            )));
        }

        let payload = &bytes[at..payload_end];
        at = payload_end;

        let actual_sha = sha256(payload);
        let integrity_ok = actual_sha == expected_sha;
        let mut note = String::new();
        if !integrity_ok {
            note = format!(
                "SHA-256 mismatch: got {}, expected {}",
                sha256_short(&actual_sha),
                sha256_short(&expected_sha)
            );
            warnings.push(format!("SHA-256 mismatch on {path}"));
        }
        let path_safe = sanitize_extract_path(&path).is_ok();
        if !path_safe {
            warnings.push(format!("Unsafe FMPK path: {path}"));
        }
        let stored_data = if payload.len() <= MAX_DECOMPRESS_BYTES {
            payload.to_vec()
        } else {
            payload[..4096].to_vec()
        };

        entries.push(ArchiveEntry {
            name: path,
            is_dir: false,
            raw_size: size,
            packed_size: size,
            method: CompressionMethod::FmpRaw,
            crc32: crc32(payload),
            expected_crc32: None,
            sha256: actual_sha,
            expected_sha256: Some(expected_sha),
            integrity_ok,
            path_safe,
            data: stored_data,
            note,
        });
    }

    if at != bytes.len() {
        warnings.push(format!("{} trailing bytes after FMPK payload", bytes.len() - at));
    }

    Ok(ParsedArchive {
        name: String::from(name),
        source_path,
        format: ArchiveFormat::Fmp,
        entries,
        manifest: Some(manifest),
        archive_sha256: sha256(bytes),
        warnings,
    })
}

/// Auto-detect archive format from magic bytes or filename extension and parse safely.
pub fn detect_and_parse(
    name: &str,
    source_path: Option<String>,
    bytes: &[u8],
) -> Result<ParsedArchive, ArchiveError> {
    if bytes.len() >= 4 && &bytes[0..4] == FMP_MAGIC {
        return parse_fmp(name, source_path, bytes);
    }
    if bytes.len() >= 4
        && (&bytes[0..4] == b"PK\x03\x04" || &bytes[0..4] == b"PK\x05\x06")
    {
        return parse_zip(name, source_path, bytes);
    }
    if bytes.len() >= 512 && (&bytes[257..262] == b"ustar" || has_ext_ci(name, ".tar")) {
        return parse_tar(name, source_path, bytes);
    }
    if has_ext_ci(name, ".zip") {
        return parse_zip(name, source_path, bytes);
    }
    if has_ext_ci(name, ".fmp") {
        return parse_fmp(name, source_path, bytes);
    }
    if has_ext_ci(name, ".tar") {
        return parse_tar(name, source_path, bytes);
    }
    Err(ArchiveError::new(format!(
        "Unrecognized archive format for '{name}'"
    )))
}

// ============================================================================
// Built-in Demo Archives (100% Real Encoded ZIP, TAR, and FMPK)
// ============================================================================

pub const DEFAULT_SAMPLE_TXT: &[u8] = b"# /home/sample.txt - FreeModOS Sample Document\n\
Welcome to ArcBox Archive Manager on FreeModOS!\n\
This file mirrors /home/sample.txt and demonstrates real Deflate compression,\n\
exact IEEE CRC32 checksum verification, POSIX USTAR TAR packaging, and safe\n\
path-sanitized extraction under /home/arcbox_out/.\n\
\n\
Checksum notes:\n\
- ZIP entries verify CRC-32 (0xEDB88320) after raw Deflate inflation.\n\
- TAR entries verify 512-byte POSIX USTAR octal header checksums.\n\
- FMP packages verify per-file FIPS 180-4 SHA-256 digests.\n";

const DEMO_README_MD: &[u8] = b"# ArcBox Archive Manager (MIT)\n\
\n\
Native FreeModOS `uitk` Rust archive manager with zero third-party binaries.\n\
\n\
## Supported Formats\n\
- **ZIP**: Store (method 0) and Deflate (method 8) with IEEE CRC-32 verification.\n\
- **TAR**: POSIX USTAR 512-byte header reader & writer with checksum validation.\n\
- **FMP**: FreeModOS `FMPK` v1 package inspector with manifest & SHA-256 checks.\n\
\n\
## Security Guarantees\n\
- Rejects `..`, absolute paths (`/etc/passwd`), backslashes, and NUL bytes.\n\
- Bounds decompression memory to prevent zip-bomb exhaustion.\n";

const DEMO_CHANGELOG_TXT: &[u8] = b"ArcBox Archive Manager - Release Notes\n\
======================================\n\
\n\
v0.1.0 (Initial MIT Native FreeModOS Release)\n\
- Pure no_std + alloc ZIP (Store + Deflate) reader & writer\n\
- Pure no_std + alloc POSIX USTAR TAR reader & writer\n\
- Native FreeModOS .fmp (FMPK) manifest & per-file SHA-256 inspector\n\
- Safe extraction sanitizer & /home archive auto-scanner\n\
- Full OS-Native Semantic UI (OP_SEMANTIC_ACT) & Alt+F4 clean exit\n";

const DEMO_CONFIG_TOML: &[u8] = b"[arcbox]\n\
version = \"0.1.0\"\n\
license = \"MIT\"\n\
default_zip_method = \"deflate\"\n\
extract_root = \"/home/arcbox_out\"\n\
verify_on_open = true\n\
reject_path_traversal = true\n\
max_entry_mib = 8\n";

pub fn build_demo_zip(sample_override: Option<&[u8]>) -> ParsedArchive {
    let sample = sample_override.unwrap_or(DEFAULT_SAMPLE_TXT);
    let raw_zip = write_zip(&[
        ("sample.txt", sample, ZipMethod::Deflate),
        ("README.md", DEMO_README_MD, ZipMethod::Deflate),
        ("notes/changelog.txt", DEMO_CHANGELOG_TXT, ZipMethod::Deflate),
        ("config.toml", DEMO_CONFIG_TOML, ZipMethod::Store),
    ]);
    parse_zip("demo-workspace.zip", None, &raw_zip).unwrap_or_else(|_| ParsedArchive {
        name: String::from("demo-workspace.zip"),
        source_path: None,
        format: ArchiveFormat::Zip,
        entries: Vec::new(),
        manifest: None,
        archive_sha256: [0u8; 32],
        warnings: vec![String::from("Failed to initialize demo ZIP")],
    })
}

pub fn build_demo_tar(sample_override: Option<&[u8]>) -> ParsedArchive {
    let sample = sample_override.unwrap_or(DEFAULT_SAMPLE_TXT);
    let raw_tar = write_tar(&[
        ("sample.txt", sample),
        ("README.md", DEMO_README_MD),
        ("notes/changelog.txt", DEMO_CHANGELOG_TXT),
        ("config.toml", DEMO_CONFIG_TOML),
    ]);
    parse_tar("demo-backup.tar", None, &raw_tar).unwrap_or_else(|_| ParsedArchive {
        name: String::from("demo-backup.tar"),
        source_path: None,
        format: ArchiveFormat::Tar,
        entries: Vec::new(),
        manifest: None,
        archive_sha256: [0u8; 32],
        warnings: vec![String::from("Failed to initialize demo TAR")],
    })
}

pub fn build_demo_fmp() -> ParsedArchive {
    let manifest = "id arcbox-demo\n\
version 0.1.0\n\
name ArcBox Sample Package\n\
summary Sample FreeModOS FMPK v1 container for SHA-256 verification\n\
kind app\n\
abi 1\n\
entry bin/arcbox-demo.elf\n\
caps home-files\n";
    // Minimal synthetic ELF header header stub + text docs inside the demo FMPK
    let elf_stub: &[u8] = b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\
\x03\x00\x3e\x00\x01\x00\x00\x00FreeModOS-Demo-ELF-Stub-0.1.0";
    let raw_fmp = build_fmp(
        manifest,
        &[
            ("bin/arcbox-demo.elf", elf_stub),
            ("docs/readme.md", DEMO_README_MD),
            ("docs/changelog.txt", DEMO_CHANGELOG_TXT),
            ("config.toml", DEMO_CONFIG_TOML),
        ],
    );
    parse_fmp("arcbox-demo-0.1.0.fmp", None, &raw_fmp).unwrap_or_else(|_| ParsedArchive {
        name: String::from("arcbox-demo-0.1.0.fmp"),
        source_path: None,
        format: ArchiveFormat::Fmp,
        entries: Vec::new(),
        manifest: None,
        archive_sha256: [0u8; 32],
        warnings: vec![String::from("Failed to initialize demo FMP")],
    })
}

// ============================================================================
// Pure Integer Formatting Helpers (zero float!)
// ============================================================================

pub fn has_ext_ci(name: &str, ext: &str) -> bool {
    if name.len() < ext.len() {
        return false;
    }
    let tail = &name[name.len() - ext.len()..];
    tail.eq_ignore_ascii_case(ext)
}

pub fn is_supported_archive_name(name: &str) -> bool {
    has_ext_ci(name, ".zip") || has_ext_ci(name, ".tar") || has_ext_ci(name, ".fmp")
}

pub fn calc_ratio_saved_pct(raw: u64, packed: u64) -> u32 {
    if raw == 0 || packed >= raw {
        return 0;
    }
    let saved = raw - packed;
    let pct = saved.saturating_mul(100) / raw;
    pct.min(100) as u32
}

pub fn format_bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    if n < 1024 * 1024 {
        let tenths = n.saturating_mul(10) / 1024;
        return format!("{}.{} KiB", tenths / 10, tenths % 10);
    }
    let tenths = n.saturating_mul(10) / (1024 * 1024);
    format!("{}.{} MiB", tenths / 10, tenths % 10)
}

pub fn entry_type_label(name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "DIR";
    }
    if has_ext_ci(name, ".txt") {
        "TXT"
    } else if has_ext_ci(name, ".md") {
        "MD"
    } else if has_ext_ci(name, ".toml") {
        "TOML"
    } else if has_ext_ci(name, ".json") {
        "JSON"
    } else if has_ext_ci(name, ".rs") {
        "RUST"
    } else if has_ext_ci(name, ".elf") {
        "ELF"
    } else if has_ext_ci(name, ".zip") {
        "ZIP"
    } else if has_ext_ci(name, ".tar") {
        "TAR"
    } else if has_ext_ci(name, ".fmp") {
        "FMP"
    } else if has_ext_ci(name, ".cfg") || has_ext_ci(name, ".ini") {
        "CFG"
    } else if has_ext_ci(name, ".png") || has_ext_ci(name, ".bmp") {
        "IMG"
    } else {
        "BIN"
    }
}

pub fn is_likely_text(data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    let sample = &data[..data.len().min(512)];
    if core::str::from_utf8(sample).is_err() {
        return false;
    }
    let bad = sample
        .iter()
        .filter(|&&b| b == 0 || (b < 0x20 && b != b'\n' && b != b'\r' && b != b'\t'))
        .count();
    bad == 0
}
