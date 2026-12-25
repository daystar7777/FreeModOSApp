#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! Pure `no_std + alloc` authenticated cryptography & password generator for KeyVault.
//!
//! Primitives (100% original MIT Rust):
//! - SHA-256 (FIPS 180-4)
//! - HMAC-SHA256 (RFC 2104)
//! - PBKDF2-HMAC-SHA256 (RFC 2898)
//! - ChaCha20 stream cipher (RFC 8439)
//! - Encrypt-then-MAC `KVLT0001` authenticated binary vault format
//! - Unbiased rejection-sampled CSPRNG password generator + pure-integer entropy estimator

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ptr;

pub const VAULT_MAGIC: &[u8; 8] = b"KVLT0001";
pub const HEADER_LEN: usize = 8 + 4 + 16 + 12 + 4; // 44 bytes
pub const MAC_LEN: usize = 32;
pub const DEFAULT_PBKDF2_ITERS: u32 = 4_096;
pub const MIN_PBKDF2_ITERS: u32 = 1;
pub const MAX_PBKDF2_ITERS: u32 = 500_000;
pub const MAX_VAULT_PLAINTEXT: usize = 512 * 1024;

pub const MIN_GEN_LEN: usize = 12;
pub const MAX_GEN_LEN: usize = 32;

const CHARSET_UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const CHARSET_LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const CHARSET_DIGITS: &[u8] = b"0123456789";
const CHARSET_SYMBOLS: &[u8] = b"!@#$%^&*()-_=+[]{}?~";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoError {
    InvalidMagic,
    Truncated,
    InvalidHeader,
    InvalidIterations,
    AuthFailed,
    TooLarge,
}

/// Best-effort volatile zeroization of sensitive byte slices.
#[inline(never)]
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned mutable reference to a single byte.
        unsafe {
            ptr::write_volatile(b as *mut u8, 0);
        }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// Best-effort volatile zeroization of a sensitive `String`, leaving it empty.
pub fn zeroize_string(s: &mut String) {
    // SAFETY: We immediately zero the bytes (0x00 is valid UTF-8) and clear length to 0.
    unsafe {
        let vec = s.as_mut_vec();
        zeroize_bytes(vec.as_mut_slice());
        vec.clear();
    }
}

/// Constant-time equality comparison for MAC tags.
#[inline(never)]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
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

const SHA256_H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: SHA256_H0,
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64).wrapping_mul(8));

        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }

        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.state, &block);
            data = &data[64..];
        }

        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;

        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            Self::compress(&mut self.state, &block);
            self.buf_len = 0;
        }

        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.state, &block);

        let mut out = [0u8; 32];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        zeroize_bytes(&mut self.buf);
        out
    }

    #[inline]
    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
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
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

// ---------------------------------------------------------------------------
// HMAC-SHA256 (RFC 2104)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct HmacSha256Precomputed {
    ipad_ctx: Sha256,
    opad_ctx: Sha256,
}

impl HmacSha256Precomputed {
    fn new(key: &[u8]) -> Self {
        let mut k_block = [0u8; 64];
        if key.len() > 64 {
            let hashed = sha256(key);
            k_block[..32].copy_from_slice(&hashed);
        } else {
            k_block[..key.len()].copy_from_slice(key);
        }

        let mut ipad = [0x36u8; 64];
        let mut opad = [0x5cu8; 64];
        for i in 0..64 {
            ipad[i] ^= k_block[i];
            opad[i] ^= k_block[i];
        }

        let mut ipad_ctx = Sha256::new();
        ipad_ctx.update(&ipad);
        let mut opad_ctx = Sha256::new();
        opad_ctx.update(&opad);

        zeroize_bytes(&mut k_block);
        zeroize_bytes(&mut ipad);
        zeroize_bytes(&mut opad);

        Self { ipad_ctx, opad_ctx }
    }

    #[inline]
    fn mac(&self, data: &[u8]) -> [u8; 32] {
        let mut inner = self.ipad_ctx.clone();
        inner.update(data);
        let inner_hash = inner.finalize();

        let mut outer = self.opad_ctx.clone();
        outer.update(&inner_hash);
        outer.finalize()
    }

    #[inline]
    fn mac_two(&self, part1: &[u8], part2: &[u8]) -> [u8; 32] {
        let mut inner = self.ipad_ctx.clone();
        inner.update(part1);
        inner.update(part2);
        let inner_hash = inner.finalize();

        let mut outer = self.opad_ctx.clone();
        outer.update(&inner_hash);
        outer.finalize()
    }

    /// Fast single-block HMAC-SHA256 for exact 32-byte messages (PBKDF2 inner loop).
    /// Both ipad and opad contexts already hashed exactly 64 bytes (512 bits); appending
    /// 32 bytes (256 bits) always yields a single 64-byte padded SHA-256 block (768 bits total).
    #[inline]
    fn mac_32(&self, msg: &[u8; 32], block: &mut [u8; 64]) -> [u8; 32] {
        block[..32].copy_from_slice(msg);
        block[32] = 0x80;
        block[33..56].fill(0);
        // 96 bytes = 768 bits = 0x0300 big-endian
        block[56..64].copy_from_slice(&768u64.to_be_bytes());

        let mut inner_state = self.ipad_ctx.state;
        Sha256::compress(&mut inner_state, block);

        for (i, &w) in inner_state.iter().enumerate() {
            block[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        block[32] = 0x80;
        block[33..56].fill(0);
        block[56..64].copy_from_slice(&768u64.to_be_bytes());

        let mut outer_state = self.opad_ctx.state;
        Sha256::compress(&mut outer_state, block);

        let mut out = [0u8; 32];
        for (i, &w) in outer_state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    HmacSha256Precomputed::new(key).mac(data)
}

// ---------------------------------------------------------------------------
// PBKDF2-HMAC-SHA256 (RFC 2898)
// ---------------------------------------------------------------------------

pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    if out.is_empty() || iterations == 0 {
        return;
    }
    let prf = HmacSha256Precomputed::new(password);
    let mut block_index: u32 = 1;
    let mut offset = 0usize;
    let mut scratch_block = [0u8; 64];

    while offset < out.len() {
        let idx_be = block_index.to_be_bytes();
        let mut u = prf.mac_two(salt, &idx_be);
        let mut t = u;

        for _ in 1..iterations {
            u = prf.mac_32(&u, &mut scratch_block);
            for j in 0..32 {
                t[j] ^= u[j];
            }
        }

        let take = (out.len() - offset).min(32);
        out[offset..offset + take].copy_from_slice(&t[..take]);
        zeroize_bytes(&mut u);
        zeroize_bytes(&mut t);

        offset += take;
        block_index = block_index.wrapping_add(1);
    }
    zeroize_bytes(&mut scratch_block);
}

// ---------------------------------------------------------------------------
// ChaCha20 Stream Cipher (RFC 8439)
// ---------------------------------------------------------------------------

#[inline]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(16);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(12);

    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(8);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(7);
}

pub fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut state = [0u32; 16];
    state[0] = 0x61707865; // "expa"
    state[1] = 0x3320646e; // "nd 3"
    state[2] = 0x79622d32; // "2-by"
    state[3] = 0x6b206574; // "te k"
    for i in 0..8 {
        state[4 + i] = u32::from_le_bytes([
            key[i * 4],
            key[i * 4 + 1],
            key[i * 4 + 2],
            key[i * 4 + 3],
        ]);
    }
    state[12] = counter;
    for i in 0..3 {
        state[13 + i] = u32::from_le_bytes([
            nonce[i * 4],
            nonce[i * 4 + 1],
            nonce[i * 4 + 2],
            nonce[i * 4 + 3],
        ]);
    }

    let mut working = state;
    for _ in 0..10 {
        // Column rounds
        quarter_round(&mut working, 0, 4, 8, 12);
        quarter_round(&mut working, 1, 5, 9, 13);
        quarter_round(&mut working, 2, 6, 10, 14);
        quarter_round(&mut working, 3, 7, 11, 15);
        // Diagonal rounds
        quarter_round(&mut working, 0, 5, 10, 15);
        quarter_round(&mut working, 1, 6, 11, 12);
        quarter_round(&mut working, 2, 7, 8, 13);
        quarter_round(&mut working, 3, 4, 9, 14);
    }

    let mut out = [0u8; 64];
    for i in 0..16 {
        let word = working[i].wrapping_add(state[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

pub fn chacha20_xor(key: &[u8; 32], start_counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    let mut counter = start_counter;
    let mut offset = 0usize;
    while offset < data.len() {
        let mut block = chacha20_block(key, counter, nonce);
        let chunk = (data.len() - offset).min(64);
        for i in 0..chunk {
            data[offset + i] ^= block[i];
        }
        zeroize_bytes(&mut block);
        offset += chunk;
        counter = counter.wrapping_add(1);
    }
}

// ---------------------------------------------------------------------------
// Authenticated Vault Container: KVLT0001 (PBKDF2-SHA256 + ChaCha20 + HMAC-SHA256)
// ---------------------------------------------------------------------------
//
// Binary layout:
//   [0..8]            Magic "KVLT0001"
//   [8..12]           iterations: u32 LE
//   [12..28]          salt: [u8; 16]
//   [28..40]          nonce: [u8; 12]
//   [40..44]          ciphertext_len: u32 LE
//   [44..44+N]        ciphertext (ChaCha20, initial block counter = 1)
//   [44+N..76+N]      mac = HMAC-SHA256(mac_key, blob[0..44+N])

/// Derive independent 32-byte ChaCha20 encryption and HMAC-SHA256 authentication keys
/// from a single 32-byte PBKDF2-HMAC-SHA256 master key via domain-separated HMAC expansion.
pub fn derive_vault_keys(
    passphrase: &[u8],
    salt: &[u8; 16],
    iterations: u32,
) -> ([u8; 32], [u8; 32]) {
    let mut master_key = [0u8; 32];
    pbkdf2_hmac_sha256(passphrase, salt, iterations, &mut master_key);
    let enc_key = hmac_sha256(&master_key, b"kvlt-enc");
    let mac_key = hmac_sha256(&master_key, b"kvlt-mac");
    zeroize_bytes(&mut master_key);
    (enc_key, mac_key)
}

pub fn encrypt_vault(
    plaintext: &[u8],
    passphrase: &[u8],
    salt: [u8; 16],
    nonce: [u8; 12],
    iterations: u32,
) -> Result<Vec<u8>, CryptoError> {
    if plaintext.len() > MAX_VAULT_PLAINTEXT {
        return Err(CryptoError::TooLarge);
    }
    if !(MIN_PBKDF2_ITERS..=MAX_PBKDF2_ITERS).contains(&iterations) {
        return Err(CryptoError::InvalidIterations);
    }

    let (mut enc_key, mut mac_key) = derive_vault_keys(passphrase, &salt, iterations);

    let mut out = Vec::with_capacity(HEADER_LEN + plaintext.len() + MAC_LEN);
    out.extend_from_slice(VAULT_MAGIC);
    out.extend_from_slice(&iterations.to_le_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&(plaintext.len() as u32).to_le_bytes());

    let ct_start = out.len();
    out.extend_from_slice(plaintext);
    chacha20_xor(&enc_key, 1, &nonce, &mut out[ct_start..]);

    let mac = hmac_sha256(&mac_key, &out);
    out.extend_from_slice(&mac);

    zeroize_bytes(&mut enc_key);
    zeroize_bytes(&mut mac_key);
    Ok(out)
}

pub fn decrypt_vault(blob: &[u8], passphrase: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if blob.len() < HEADER_LEN + MAC_LEN {
        return Err(CryptoError::Truncated);
    }
    if &blob[0..8] != VAULT_MAGIC {
        return Err(CryptoError::InvalidMagic);
    }
    let iterations = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]);
    if !(MIN_PBKDF2_ITERS..=MAX_PBKDF2_ITERS).contains(&iterations) {
        return Err(CryptoError::InvalidIterations);
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&blob[12..28]);
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&blob[28..40]);
    let ct_len = u32::from_le_bytes([blob[40], blob[41], blob[42], blob[43]]) as usize;
    if ct_len > MAX_VAULT_PLAINTEXT {
        return Err(CryptoError::TooLarge);
    }
    let expected_total = HEADER_LEN
        .checked_add(ct_len)
        .and_then(|v| v.checked_add(MAC_LEN))
        .ok_or(CryptoError::InvalidHeader)?;
    if blob.len() != expected_total {
        return Err(CryptoError::InvalidHeader);
    }

    let (mut enc_key, mut mac_key) = derive_vault_keys(passphrase, &salt, iterations);

    let mac_offset = HEADER_LEN + ct_len;
    let expected_mac = hmac_sha256(&mac_key, &blob[..mac_offset]);
    let stored_mac = &blob[mac_offset..mac_offset + MAC_LEN];
    let ok = ct_eq(&expected_mac, stored_mac);
    zeroize_bytes(&mut mac_key);

    if !ok {
        zeroize_bytes(&mut enc_key);
        return Err(CryptoError::AuthFailed);
    }

    let mut plaintext = blob[HEADER_LEN..mac_offset].to_vec();
    chacha20_xor(&enc_key, 1, &nonce, &mut plaintext);
    zeroize_bytes(&mut enc_key);
    Ok(plaintext)
}

/// Read header metadata (iterations, payload_len) without decrypting.
pub fn inspect_vault_header(blob: &[u8]) -> Option<(u32, usize)> {
    if blob.len() < HEADER_LEN + MAC_LEN || &blob[0..8] != VAULT_MAGIC {
        return None;
    }
    let iters = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]);
    let ct_len = u32::from_le_bytes([blob[40], blob[41], blob[42], blob[43]]) as usize;
    if blob.len() != HEADER_LEN.saturating_add(ct_len).saturating_add(MAC_LEN) {
        return None;
    }
    Some((iters, ct_len))
}

// ---------------------------------------------------------------------------
// Password Generator & Pure-Integer Entropy Estimator
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenConfig {
    pub length: usize,
    pub uppercase: bool,
    pub lowercase: bool,
    pub digits: bool,
    pub symbols: bool,
}

impl Default for GenConfig {
    fn default() -> Self {
        Self {
            length: 20,
            uppercase: true,
            lowercase: true,
            digits: true,
            symbols: true,
        }
    }
}

impl GenConfig {
    pub fn pool_size(&self) -> usize {
        let mut n = 0usize;
        if self.uppercase {
            n += CHARSET_UPPER.len();
        }
        if self.lowercase {
            n += CHARSET_LOWER.len();
        }
        if self.digits {
            n += CHARSET_DIGITS.len();
        }
        if self.symbols {
            n += CHARSET_SYMBOLS.len();
        }
        n
    }

    pub fn enabled_class_count(&self) -> usize {
        (self.uppercase as usize)
            + (self.lowercase as usize)
            + (self.digits as usize)
            + (self.symbols as usize)
    }

    pub fn entropy_bits(&self) -> u32 {
        estimate_entropy_bits(self.length.clamp(MIN_GEN_LEN, MAX_GEN_LEN), self.pool_size())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    Weak,
    Fair,
    Strong,
    VeryStrong,
}

impl Strength {
    pub const fn from_bits(bits: u32) -> Self {
        if bits < 50 {
            Self::Weak
        } else if bits < 75 {
            Self::Fair
        } else if bits < 105 {
            Self::Strong
        } else {
            Self::VeryStrong
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Weak => "Weak",
            Self::Fair => "Fair",
            Self::Strong => "Strong",
            Self::VeryStrong => "Very Strong",
        }
    }

    /// Integer meter fill percentage (0..=100) for UI progress bars.
    pub const fn meter_percent(bits: u32) -> u32 {
        if bits >= 140 {
            100
        } else {
            (bits * 100) / 140
        }
    }
}

/// Pure-integer fixed-point `log2(n) * 100` for `n >= 1` using exact binary reduction.
/// Zero floating point! Accurate within <= 0.01 bits.
pub fn log2_x100(n: usize) -> u32 {
    if n <= 1 {
        return 0;
    }
    // Integer part floor(log2(n))
    let int_part = (usize::BITS - 1 - n.leading_zeros()) as u32;
    // Fractional part via repeated squaring in Q16 fixed-point: x = (n << 16) >> int_part in [1.0, 2.0)
    let mut x: u64 = ((n as u64) << 16) >> int_part;
    let mut frac_q16: u32 = 0;
    for bit in (0..16).rev() {
        x = (x * x) >> 16;
        if x >= (2u64 << 16) {
            x >>= 1;
            frac_q16 |= 1u32 << bit;
        }
    }
    int_part * 100 + ((frac_q16 as u64 * 100 + 32_768) >> 16) as u32
}

/// Estimate password entropy in integer bits: `floor(length * log2(pool_size))`.
pub fn estimate_entropy_bits(length: usize, pool_size: usize) -> u32 {
    if length == 0 || pool_size <= 1 {
        return 0;
    }
    ((length as u64 * log2_x100(pool_size) as u64) / 100) as u32
}

/// Estimate entropy of an arbitrary password from its observed character classes and length.
pub fn estimate_password_entropy(password: &str) -> u32 {
    let mut has_upper = false;
    let mut has_lower = false;
    let mut has_digit = false;
    let mut has_sym = false;
    let mut count = 0usize;
    for ch in password.chars() {
        count += 1;
        if ch.is_ascii_uppercase() {
            has_upper = true;
        } else if ch.is_ascii_lowercase() {
            has_lower = true;
        } else if ch.is_ascii_digit() {
            has_digit = true;
        } else {
            has_sym = true;
        }
    }
    let mut pool = 0usize;
    if has_upper {
        pool += 26;
    }
    if has_lower {
        pool += 26;
    }
    if has_digit {
        pool += 10;
    }
    if has_sym {
        pool += 32;
    }
    estimate_entropy_bits(count, pool)
}

/// ChaCha20-backed deterministic byte stream initialized from a 32-byte CSPRNG seed.
struct ChaChaRng {
    key: [u8; 32],
    nonce: [u8; 12],
    counter: u32,
    buf: [u8; 64],
    pos: usize,
}

impl ChaChaRng {
    fn from_seed(seed: &[u8; 32]) -> Self {
        let mut rng = Self {
            key: *seed,
            nonce: *b"KVLTGEN10000",
            counter: 1,
            buf: [0u8; 64],
            pos: 64,
        };
        rng.refill();
        rng
    }

    fn refill(&mut self) {
        self.buf = chacha20_block(&self.key, self.counter, &self.nonce);
        self.counter = self.counter.wrapping_add(1);
        self.pos = 0;
    }

    fn next_u8(&mut self) -> u8 {
        if self.pos >= 64 {
            self.refill();
        }
        let b = self.buf[self.pos];
        self.pos += 1;
        b
    }

    /// Unbiased rejection sampling in `0..bound` (bound in `1..=256`).
    fn next_bounded(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        let b = bound.min(256) as u16;
        let limit = (256u16 / b) * b;
        loop {
            let v = self.next_u8() as u16;
            if v < limit {
                return (v % b) as usize;
            }
        }
    }
}

impl Drop for ChaChaRng {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.key);
        zeroize_bytes(&mut self.buf);
    }
}

/// Generate a strong, unbiased password matching `cfg` from 32 bytes of CSPRNG entropy.
/// Guarantees at least one character from each enabled character class, then shuffles.
pub fn generate_password(cfg: &GenConfig, seed: &[u8; 32]) -> String {
    let len = cfg.length.clamp(MIN_GEN_LEN, MAX_GEN_LEN);
    let mut classes: Vec<&'static [u8]> = Vec::with_capacity(4);
    if cfg.uppercase {
        classes.push(CHARSET_UPPER);
    }
    if cfg.lowercase {
        classes.push(CHARSET_LOWER);
    }
    if cfg.digits {
        classes.push(CHARSET_DIGITS);
    }
    if cfg.symbols {
        classes.push(CHARSET_SYMBOLS);
    }
    if classes.is_empty() {
        classes.push(CHARSET_LOWER);
    }

    let mut pool = Vec::with_capacity(96);
    for cls in &classes {
        pool.extend_from_slice(cls);
    }

    let mut rng = ChaChaRng::from_seed(seed);
    let mut out = vec![0u8; len];

    // Guarantee at least one character from each enabled class.
    let mut idx = 0usize;
    for cls in &classes {
        if idx < len {
            let pick = rng.next_bounded(cls.len());
            out[idx] = cls[pick];
            idx += 1;
        }
    }
    // Fill remaining positions from the full pool.
    while idx < len {
        let pick = rng.next_bounded(pool.len());
        out[idx] = pool[pick];
        idx += 1;
    }
    // Fisher-Yates shuffle.
    for i in (1..len).rev() {
        let j = rng.next_bounded(i + 1);
        out.swap(i, j);
    }

    String::from_utf8(out).unwrap_or_else(|_| String::from("KeyVaultFallback9!"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for &b in bytes {
            s.push(HEX[(b >> 4) as usize] as char);
            s.push(HEX[(b & 0x0f) as usize] as char);
        }
        s
    }

    #[test]
    fn sha256_nist_vectors() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn hmac_sha256_rfc4231_vector() {
        // RFC 4231 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex(&mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn pbkdf2_hmac_sha256_vector() {
        // Standard PBKDF2-HMAC-SHA256 vector: password="password", salt="salt", c=2, dkLen=32
        let mut dk = [0u8; 32];
        pbkdf2_hmac_sha256(b"password", b"salt", 2, &mut dk);
        assert_eq!(
            hex(&dk),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );

        // RFC 7914 / PBKDF2-HMAC-SHA256 vector: password="password", salt="salt", c=4096, dkLen=32
        let mut dk4096 = [0u8; 32];
        pbkdf2_hmac_sha256(b"password", b"salt", 4_096, &mut dk4096);
        assert_eq!(
            hex(&dk4096),
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
        );

        // Domain-separated enc_key & mac_key derivation from single-block master key
        assert_eq!(DEFAULT_PBKDF2_ITERS, 4_096);
        let (ek, mk) = derive_vault_keys(b"password", &[0xABu8; 16], 16);
        assert_ne!(ek, mk);
        let mut master = [0u8; 32];
        pbkdf2_hmac_sha256(b"password", &[0xABu8; 16], 16, &mut master);
        assert_eq!(ek, hmac_sha256(&master, b"kvlt-enc"));
        assert_eq!(mk, hmac_sha256(&master, b"kvlt-mac"));
    }

    #[test]
    fn chacha20_rfc8439_section_2_4_2_vector() {
        let mut key = [0u8; 32];
        for (i, b) in key.iter_mut().enumerate() {
            *b = i as u8;
        }
        let nonce: [u8; 12] = [0, 0, 0, 0, 0, 0, 0, 0x4a, 0, 0, 0, 0];
        let mut msg = *b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let expected: [u8; 114] = [
            0x6e, 0x2e, 0x35, 0x9a, 0x25, 0x68, 0xf9, 0x80, 0x41, 0xba, 0x07, 0x28, 0xdd, 0x0d,
            0x69, 0x81, 0xe9, 0x7e, 0x7a, 0xec, 0x1d, 0x43, 0x60, 0xc2, 0x0a, 0x27, 0xaf, 0xcc,
            0xfd, 0x9f, 0xae, 0x0b, 0xf9, 0x1b, 0x65, 0xc5, 0x52, 0x47, 0x33, 0xab, 0x8f, 0x59,
            0x3d, 0xab, 0xcd, 0x62, 0xb3, 0x57, 0x16, 0x39, 0xd6, 0x24, 0xe6, 0x51, 0x52, 0xab,
            0x8f, 0x53, 0x0c, 0x35, 0x9f, 0x08, 0x61, 0xd8, 0x07, 0xca, 0x0d, 0xbf, 0x50, 0x0d,
            0x6a, 0x61, 0x56, 0xa3, 0x8e, 0x08, 0x8a, 0x22, 0xb6, 0x5e, 0x52, 0xbc, 0x51, 0x4d,
            0x16, 0xcc, 0xf8, 0x06, 0x81, 0x8c, 0xe9, 0x1a, 0xb7, 0x79, 0x37, 0x36, 0x5a, 0xf9,
            0x0b, 0xbf, 0x74, 0xa3, 0x5b, 0xe6, 0xb4, 0x0b, 0x8e, 0xed, 0xf2, 0x78, 0x5e, 0x42,
            0x87, 0x4d,
        ];
        chacha20_xor(&key, 1, &nonce, &mut msg);
        assert_eq!(&msg[..], &expected[..]);
        // Decryption is symmetric
        chacha20_xor(&key, 1, &nonce, &mut msg);
        assert_eq!(
            &msg[..],
            b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it."
        );
    }

    #[test]
    fn kvlt0001_encrypt_decrypt_and_tamper_detection() {
        let plain = b"sensitive vault payload with utf8 credentials";
        let salt = [0x11u8; 16];
        let nonce = [0x22u8; 12];
        let blob = encrypt_vault(plain, b"freemodos", salt, nonce, DEFAULT_PBKDF2_ITERS).unwrap();
        assert_eq!(&blob[0..8], VAULT_MAGIC);
        assert_eq!(inspect_vault_header(&blob), Some((DEFAULT_PBKDF2_ITERS, plain.len())));

        let dec = decrypt_vault(&blob, b"freemodos").unwrap();
        assert_eq!(dec, plain);

        // Wrong passphrase must fail MAC verification.
        assert_eq!(
            decrypt_vault(&blob, b"wrongpass").unwrap_err(),
            CryptoError::AuthFailed
        );

        // Single bit flip in ciphertext must fail MAC verification.
        let mut tampered_ct = blob.clone();
        tampered_ct[HEADER_LEN + 3] ^= 0x01;
        assert_eq!(
            decrypt_vault(&tampered_ct, b"freemodos").unwrap_err(),
            CryptoError::AuthFailed
        );

        // Single bit flip in header salt/nonce must fail MAC verification.
        let mut tampered_hdr = blob.clone();
        tampered_hdr[14] ^= 0x80;
        assert_eq!(
            decrypt_vault(&tampered_hdr, b"freemodos").unwrap_err(),
            CryptoError::AuthFailed
        );

        // Truncated/malformed blobs fail cleanly without panic.
        assert_eq!(decrypt_vault(b"KVLT", b"freemodos").unwrap_err(), CryptoError::Truncated);
        let mut bad_magic = blob.clone();
        bad_magic[0] = b'X';
        assert_eq!(decrypt_vault(&bad_magic, b"freemodos").unwrap_err(), CryptoError::InvalidMagic);
    }

    #[test]
    fn generator_respects_length_classes_and_entropy() {
        let cfg = GenConfig {
            length: 24,
            uppercase: true,
            lowercase: true,
            digits: true,
            symbols: true,
        };
        let pw = generate_password(&cfg, &[0x5Au8; 32]);
        assert_eq!(pw.len(), 24);
        assert!(pw.chars().any(|c| c.is_ascii_uppercase()));
        assert!(pw.chars().any(|c| c.is_ascii_lowercase()));
        assert!(pw.chars().any(|c| c.is_ascii_digit()));
        assert!(pw.chars().any(|c| CHARSET_SYMBOLS.contains(&(c as u8))));
        assert!(cfg.entropy_bits() >= 140);

        let digits_only = GenConfig {
            length: 12,
            uppercase: false,
            lowercase: false,
            digits: true,
            symbols: false,
        };
        let pin = generate_password(&digits_only, &[0xA5u8; 32]);
        assert_eq!(pin.len(), 12);
        assert!(pin.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(digits_only.entropy_bits(), 39); // floor(12 * 3.32) = 39
    }
}
