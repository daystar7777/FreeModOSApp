//! Pure `no_std + alloc` cryptographic hashes, codecs, hex dump, URL parsing, and UUID v4 generator.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

pub fn bytes_to_hex(bytes: &[u8], uppercase: bool) -> String {
    let table = if uppercase { HEX_UPPER } else { HEX_LOWER };
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(table[(b >> 4) as usize] as char);
        out.push(table[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn bytes_to_hex_spaced(bytes: &[u8], uppercase: bool) -> String {
    let table = if uppercase { HEX_UPPER } else { HEX_LOWER };
    let mut out = String::with_capacity(bytes.len() * 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push(table[(b >> 4) as usize] as char);
        out.push(table[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn hex_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut nibbles: Vec<u8> = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        // Skip optional 0x / 0X prefixes
        if b == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
            if nibbles.len() % 2 == 0 {
                i += 2;
                continue;
            }
        }
        match b {
            b' ' | b'\t' | b'\r' | b'\n' | b':' | b'-' | b',' | b'_' => {}
            b'0'..=b'9' => nibbles.push(b - b'0'),
            b'a'..=b'f' => nibbles.push(b - b'a' + 10),
            b'A'..=b'F' => nibbles.push(b - b'A' + 10),
            _ => {
                return Err(format!(
                    "Invalid hex character '{}' (0x{:02X}) at byte {}",
                    if b.is_ascii_graphic() { b as char } else { '?' },
                    b,
                    i + 1
                ));
            }
        }
        i += 1;
    }
    if nibbles.len() % 2 != 0 {
        return Err(format!(
            "Odd number of hex digits ({}): expected pairs of hex nibbles",
            nibbles.len()
        ));
    }
    let mut out = Vec::with_capacity(nibbles.len() / 2);
    for pair in nibbles.chunks_exact(2) {
        out.push((pair[0] << 4) | pair[1]);
    }
    Ok(out)
}

/// Classic 16-byte offset + hex + ASCII preview dump.
pub fn format_hex_dump(bytes: &[u8], uppercase: bool) -> String {
    if bytes.is_empty() {
        return String::from("(empty — 0 bytes)");
    }
    let table = if uppercase { HEX_UPPER } else { HEX_LOWER };
    let mut out = String::new();
    for (row_idx, chunk) in bytes.chunks(16).enumerate() {
        if row_idx > 0 {
            out.push('\n');
        }
        let offset = row_idx * 16;
        out.push_str(&format!("{:04X}  ", offset));
        for col in 0..16 {
            if col == 8 {
                out.push(' ');
            }
            if let Some(&b) = chunk.get(col) {
                out.push(table[(b >> 4) as usize] as char);
                out.push(table[(b & 0x0F) as usize] as char);
                out.push(' ');
            } else {
                out.push_str("   ");
            }
        }
        out.push(' ');
        out.push('|');
        for &b in chunk {
            if (0x20..=0x7E).contains(&b) {
                out.push(b as char);
            } else {
                out.push('.');
            }
        }
        out.push('|');
    }
    out
}

// ---------------------------------------------------------------------------
// Base64 (RFC 4648 Standard & URL-safe)
// ---------------------------------------------------------------------------

const B64_STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64_encode(data: &[u8], url_safe: bool, pad: bool) -> String {
    let alpha = if url_safe { B64_URL } else { B64_STD };
    let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | (data[i + 2] as u32);
        out.push(alpha[((n >> 18) & 63) as usize] as char);
        out.push(alpha[((n >> 12) & 63) as usize] as char);
        out.push(alpha[((n >> 6) & 63) as usize] as char);
        out.push(alpha[(n & 63) as usize] as char);
        i += 3;
    }
    let rem = data.len() - i;
    if rem == 1 {
        let n = (data[i] as u32) << 16;
        out.push(alpha[((n >> 18) & 63) as usize] as char);
        out.push(alpha[((n >> 12) & 63) as usize] as char);
        if pad {
            out.push('=');
            out.push('=');
        }
    } else if rem == 2 {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
        out.push(alpha[((n >> 18) & 63) as usize] as char);
        out.push(alpha[((n >> 12) & 63) as usize] as char);
        out.push(alpha[((n >> 6) & 63) as usize] as char);
        if pad {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    let mut pad_seen = false;
    for (idx, b) in input.bytes().enumerate() {
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            b'=' => {
                pad_seen = true;
                continue;
            }
            _ if pad_seen => {
                return Err(format!("Unexpected data after '=' padding at byte {}", idx + 1));
            }
            b'A'..=b'Z' => vals.push(b - b'A'),
            b'a'..=b'z' => vals.push(b - b'a' + 26),
            b'0'..=b'9' => vals.push(b - b'0' + 52),
            b'+' | b'-' => vals.push(62),
            b'/' | b'_' => vals.push(63),
            _ => {
                return Err(format!(
                    "Invalid Base64 char '{}' (0x{:02X}) at byte {}",
                    if b.is_ascii_graphic() { b as char } else { '?' },
                    b,
                    idx + 1
                ));
            }
        }
    }
    if vals.len() % 4 == 1 {
        return Err(String::from("Invalid Base64 length (mod 4 == 1)"));
    }
    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    let mut i = 0;
    while i + 4 <= vals.len() {
        let n = ((vals[i] as u32) << 18)
            | ((vals[i + 1] as u32) << 12)
            | ((vals[i + 2] as u32) << 6)
            | (vals[i + 3] as u32);
        out.push(((n >> 16) & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
        out.push((n & 0xFF) as u8);
        i += 4;
    }
    let rem = vals.len() - i;
    if rem == 2 {
        let n = ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12);
        out.push(((n >> 16) & 0xFF) as u8);
    } else if rem == 3 {
        let n = ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12) | ((vals[i + 2] as u32) << 6);
        out.push(((n >> 16) & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// URL Percent-Encoding & Query Parser
// ---------------------------------------------------------------------------

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 4);
    for b in input.bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX_UPPER[(b >> 4) as usize] as char);
            out.push(HEX_UPPER[(b & 0x0F) as usize] as char);
        }
    }
    out
}

pub fn url_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return Err(format!("Truncated percent-escape at byte {}", i + 1));
                }
                let hi = hex_nibble(bytes[i + 1]).ok_or_else(|| {
                    format!("Invalid percent hex escape at byte {}", i + 2)
                })?;
                let lo = hex_nibble(bytes[i + 2]).ok_or_else(|| {
                    format!("Invalid percent hex escape at byte {}", i + 3)
                })?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn parse_url_query_params(input: &str) -> Vec<(String, String)> {
    let trimmed = input.trim();
    let query = match trimmed.find('?') {
        Some(pos) => &trimmed[pos + 1..],
        None if trimmed.contains('=') => trimmed,
        None => return Vec::new(),
    };
    let query = query.split('#').next().unwrap_or(query);
    let mut out = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.find('=') {
            Some(eq) => (&pair[..eq], &pair[eq + 1..]),
            None => (pair, ""),
        };
        let dk = url_decode(k).unwrap_or_else(|_| String::from(k));
        let dv = url_decode(v).unwrap_or_else(|_| String::from(v));
        out.push((dk, dv));
    }
    out
}

// ---------------------------------------------------------------------------
// SHA-256 (FIPS 180-4)
// ---------------------------------------------------------------------------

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

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// SHA-1 (FIPS 180-4)
// ---------------------------------------------------------------------------

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in padded.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// CRC32 (IEEE 802.3), FNV-1a 64/32, Adler-32
// ---------------------------------------------------------------------------

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn fnv1a_32(data: &[u8]) -> u32 {
    let mut h = 0x811c_9dc5u32;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashBundle {
    pub sha256: String,
    pub sha1: String,
    pub crc32: String,
    pub fnv1a_64: String,
    pub fnv1a_32: String,
    pub adler32: String,
}

impl HashBundle {
    pub fn compute(data: &[u8], uppercase: bool) -> Self {
        Self {
            sha256: bytes_to_hex(&sha256(data), uppercase),
            sha1: bytes_to_hex(&sha1(data), uppercase),
            crc32: bytes_to_hex(&crc32(data).to_be_bytes(), uppercase),
            fnv1a_64: bytes_to_hex(&fnv1a_64(data).to_be_bytes(), uppercase),
            fnv1a_32: bytes_to_hex(&fnv1a_32(data).to_be_bytes(), uppercase),
            adler32: bytes_to_hex(&adler32(data).to_be_bytes(), uppercase),
        }
    }

    pub fn rows(&self) -> [(&'static str, &'static str, &str); 6] {
        [
            ("SHA-256", "256-bit", self.sha256.as_str()),
            ("SHA-1", "160-bit", self.sha1.as_str()),
            ("CRC32", "IEEE 802.3", self.crc32.as_str()),
            ("FNV-1a 64", "64-bit", self.fnv1a_64.as_str()),
            ("FNV-1a 32", "32-bit", self.fnv1a_32.as_str()),
            ("Adler-32", "zlib", self.adler32.as_str()),
        ]
    }

    pub fn match_expected(&self, expected: &str) -> Option<&'static str> {
        let needle: String = expected
            .bytes()
            .filter(|b| b.is_ascii_hexdigit())
            .map(|b| (b as char).to_ascii_lowercase())
            .collect();
        if needle.is_empty() {
            return None;
        }
        for (name, _, val) in self.rows() {
            if val.eq_ignore_ascii_case(&needle) {
                return Some(name);
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Xoshiro256** PRNG + RFC 4122 UUID v4
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Rng256 {
    s: [u64; 4],
}

impl Rng256 {
    pub fn from_seed(seed: [u8; 32]) -> Self {
        let mut s = [0u64; 4];
        for i in 0..4 {
            s[i] = u64::from_le_bytes([
                seed[i * 8],
                seed[i * 8 + 1],
                seed[i * 8 + 2],
                seed[i * 8 + 3],
                seed[i * 8 + 4],
                seed[i * 8 + 5],
                seed[i * 8 + 6],
                seed[i * 8 + 7],
            ]);
        }
        if s == [0, 0, 0, 0] {
            s = [
                0x9E37_79B9_7F4A_7C15,
                0xBF58_476D_1CE4_E5B9,
                0x94D0_49BB_1331_11EB,
                0xD6E8_FEB8_6659_FD93,
            ];
        }
        Self { s }
    }

    pub fn mix_entropy(&mut self, extra: [u8; 32]) {
        for i in 0..4 {
            let v = u64::from_le_bytes([
                extra[i * 8],
                extra[i * 8 + 1],
                extra[i * 8 + 2],
                extra[i * 8 + 3],
                extra[i * 8 + 4],
                extra[i * 8 + 5],
                extra[i * 8 + 6],
                extra[i * 8 + 7],
            ]);
            self.s[i] ^= v.wrapping_add(0x9E37_79B9_7F4A_7C15);
        }
        if self.s == [0, 0, 0, 0] {
            self.s[0] = 0x243F_6A88_85A3_08D3;
        }
        let _ = self.next_u64();
    }

    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    pub fn next_uuid_v4_bytes(&mut self) -> [u8; 16] {
        let a = self.next_u64().to_le_bytes();
        let b = self.next_u64().to_le_bytes();
        let mut out = [0u8; 16];
        out[0..8].copy_from_slice(&a);
        out[8..16].copy_from_slice(&b);
        // RFC 4122 version 4 and variant 10xx
        out[6] = (out[6] & 0x0F) | 0x40;
        out[8] = (out[8] & 0x3F) | 0x80;
        out
    }
}

pub fn format_uuid(bytes: &[u8; 16], hyphens: bool, uppercase: bool, braces: bool) -> String {
    let table = if uppercase { HEX_UPPER } else { HEX_LOWER };
    let mut out = String::with_capacity(38);
    if braces {
        out.push('{');
    }
    for (i, &b) in bytes.iter().enumerate() {
        if hyphens && matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(table[(b >> 4) as usize] as char);
        out.push(table[(b & 0x0F) as usize] as char);
    }
    if braces {
        out.push('}');
    }
    out
}

pub fn describe_uuid(bytes: &[u8; 16]) -> (u8, &'static str, u16) {
    let version = (bytes[6] >> 4) & 0x0F;
    let variant_bits = bytes[8];
    let variant = if (variant_bits & 0x80) == 0 {
        "NCS (0xxx)"
    } else if (variant_bits & 0xC0) == 0x80 {
        "RFC 4122 (10xx)"
    } else if (variant_bits & 0xE0) == 0xC0 {
        "Microsoft (110x)"
    } else {
        "Reserved (111x)"
    };
    let clock_seq = u16::from_be_bytes([bytes[8] & 0x3F, bytes[9]]);
    (version, variant, clock_seq)
}
