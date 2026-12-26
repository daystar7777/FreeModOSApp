//! Pure-integer (`no_std + alloc`) cryptographic primitives for FileCrypt:
//! - FIPS 180-4 SHA-256 and SHA-512/256
//! - RFC 2104 HMAC-SHA256
//! - RFC 8018 / RFC 6070 PBKDF2-HMAC-SHA256 (precomputed HMAC key-state optimization)
//! - RFC 8439 ChaCha20 stream cipher, Poly1305 MAC, and ChaCha20-Poly1305 AEAD
//! - `.fmcrypt` (`FMCR1`) authenticated encrypted container format (40-byte AAD header + ciphertext + 16-byte Poly1305 tag)
//! - Volatile secret zeroization, constant-time tag comparison, and integer passphrase strength scoring.

use alloc::{format, string::String, vec::Vec};
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{compiler_fence, Ordering};

pub const FMCRYPT_MAGIC: &[u8; 5] = b"FMCR1";
pub const FMCRYPT_ALG_CHACHA20_POLY1305: u8 = 0x01;
pub const FMCRYPT_HEADER_LEN: usize = 40;
pub const FMCRYPT_TAG_LEN: usize = 16;
pub const FMCRYPT_MIN_LEN: usize = FMCRYPT_HEADER_LEN + FMCRYPT_TAG_LEN;
pub const KDF_ITER_FAST: u32 = 1024;
pub const KDF_ITER_HIGH: u32 = 4096;
pub const KDF_ITER_MIN: u32 = 1;
pub const KDF_ITER_MAX: u32 = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoError {
    EmptyPassphrase,
    TooShort,
    InvalidMagic,
    UnsupportedAlgorithm,
    InvalidIterations,
    AuthFailed,
    MessageTooLarge,
}

impl CryptoError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EmptyPassphrase => "Passphrase must not be empty",
            Self::TooShort => "Container truncated (< 56 bytes)",
            Self::InvalidMagic => "Invalid magic (expected FMCR1)",
            Self::UnsupportedAlgorithm => "Unsupported FMCR1 cipher/KDF flag",
            Self::InvalidIterations => "Invalid PBKDF2 iteration count",
            Self::AuthFailed => "Poly1305 authentication failed (wrong passphrase or tampered data)",
            Self::MessageTooLarge => "Payload exceeds maximum supported size",
        }
    }
}

/// Volatile zeroization of sensitive byte buffers so the compiler cannot elide clearing.
#[inline(never)]
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid unique mutable reference to initialized `u8`.
        unsafe { write_volatile(b as *mut u8, 0u8) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Volatile zeroization of sensitive `u32` state arrays.
#[inline(never)]
pub fn zeroize_u32(buf: &mut [u32]) {
    for w in buf.iter_mut() {
        // SAFETY: `w` is a valid unique mutable reference to initialized `u32`.
        unsafe { write_volatile(w as *mut u32, 0u32) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Volatile zeroization of sensitive `u64` state arrays.
#[inline(never)]
pub fn zeroize_u64(buf: &mut [u64]) {
    for w in buf.iter_mut() {
        // SAFETY: `w` is a valid unique mutable reference to initialized `u64`.
        unsafe { write_volatile(w as *mut u64, 0u64) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Volatile zeroization of a `String` holding secret passphrase/key text.
#[inline(never)]
pub fn zeroize_string(s: &mut String) {
    // SAFETY: Writing all 0x00 bytes keeps the UTF-8 invariant valid before `clear()`.
    unsafe {
        zeroize_bytes(s.as_bytes_mut());
    }
    s.clear();
}

/// RAII wrapper for a 32-byte secret key that volatile-zeroizes on drop.
pub struct SecretKey([u8; 32]);

impl SecretKey {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}

/// Constant-time equality check for authentication tags and MAC digests.
#[inline(never)]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    // SAFETY: `diff` is a valid local initialized `u8`.
    let final_diff = unsafe { read_volatile(&diff) };
    final_diff == 0
}

// ============================================================================
// Hex Formatting & Parsing
// ============================================================================

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

pub fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_LOWER[(b >> 4) as usize] as char);
        out.push(HEX_LOWER[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn normalize_hex(input: &str) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        if ch.is_ascii_hexdigit() {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

#[cfg(test)]
pub fn from_hex(input: &str) -> Option<Vec<u8>> {
    let clean = normalize_hex(input);
    if clean.len() % 2 != 0 {
        return None;
    }
    let bytes = clean.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_nibble(bytes[i])?;
        let lo = hex_nibble(bytes[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

#[cfg(test)]
#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

// ============================================================================
// FIPS 180-4 SHA-256
// ============================================================================

const SHA256_IV: [u32; 8] = [
    0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
    0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5,
    0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3,
    0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc,
    0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
    0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13,
    0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3,
    0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5,
    0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208,
    0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Sha256 {
    pub const fn new() -> Self {
        Self {
            state: SHA256_IV,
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
                let blk = self.block;
                compress_sha256(&mut self.state, &blk);
                self.block_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[..64]);
            compress_sha256(&mut self.state, &blk);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            for b in &mut self.block[self.block_len..64] {
                *b = 0;
            }
            let blk = self.block;
            compress_sha256(&mut self.state, &blk);
            self.block_len = 0;
        }
        for b in &mut self.block[self.block_len..56] {
            *b = 0;
        }
        self.block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let blk = self.block;
        compress_sha256(&mut self.state, &blk);

        let mut out = [0u8; 32];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        zeroize_u32(&mut self.state);
        zeroize_bytes(&mut self.block);
    }
}

#[inline]
fn compress_sha256(state: &mut [u32; 8], block: &[u8; 64]) {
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

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

// ============================================================================
// FIPS 180-4 SHA-512/256
// ============================================================================

const SHA512_256_IV: [u64; 8] = [
    0x2231_2194_fc2b_f72c, 0x9f55_5fa3_c84c_64c2,
    0x2393_b86b_6f53_b151, 0x9638_7719_5940_eabd,
    0x9628_3ee2_a88e_ffe3, 0xbe5e_1e25_5386_3992,
    0x2b01_99fc_2c85_b8aa, 0x0eb7_2ddc_81c5_2ca2,
];

const SHA512_K: [u64; 80] = [
    0x428a_2f98_d728_ae22, 0x7137_4491_23ef_65cd, 0xb5c0_fbcf_ec4d_3b2f, 0xe9b5_dba5_8189_dbbc,
    0x3956_c25b_f348_b538, 0x59f1_11f1_b605_d019, 0x923f_82a4_af19_4f9b, 0xab1c_5ed5_da6d_8118,
    0xd807_aa98_a303_0242, 0x1283_5b01_4570_6fbe, 0x2431_85be_4ee4_b28c, 0x550c_7dc3_d5ff_b4e2,
    0x72be_5d74_f27b_896f, 0x80de_b1fe_3b16_96b1, 0x9bdc_06a7_25c7_1235, 0xc19b_f174_cf69_2694,
    0xe49b_69c1_9ef1_4ad2, 0xefbe_4786_384f_25e3, 0x0fc1_9dc6_8b8c_d5b5, 0x240c_a1cc_77ac_9c65,
    0x2de9_2c6f_592b_0275, 0x4a74_84aa_6ea6_e483, 0x5cb0_a9dc_bd41_fbd4, 0x76f9_88da_8311_53b5,
    0x983e_5152_ee66_dfab, 0xa831_c66d_2db4_3210, 0xb003_27c8_98fb_213f, 0xbf59_7fc7_beef_0ee4,
    0xc6e0_0bf3_3da8_8fc2, 0xd5a7_9147_930a_a725, 0x06ca_6351_e003_826f, 0x1429_2967_0a0e_6e70,
    0x27b7_0a85_46d2_2ffc, 0x2e1b_2138_5c26_c926, 0x4d2c_6dfc_5ac4_2aed, 0x5338_0d13_9d95_b3df,
    0x650a_7354_8baf_63de, 0x766a_0abb_3c77_b2a8, 0x81c2_c92e_47ed_aee6, 0x9272_2c85_1482_353b,
    0xa2bf_e8a1_4cf1_0364, 0xa81a_664b_bc42_3001, 0xc24b_8b70_d0f8_9791, 0xc76c_51a3_0654_be30,
    0xd192_e819_d6ef_5218, 0xd699_0624_5565_a910, 0xf40e_3585_5771_202a, 0x106a_a070_32bb_d1b8,
    0x19a4_c116_b8d2_d0c8, 0x1e37_6c08_5141_ab53, 0x2748_774c_df8e_eb99, 0x34b0_bcb5_e19b_48a8,
    0x391c_0cb3_c5c9_5a63, 0x4ed8_aa4a_e341_8acb, 0x5b9c_ca4f_7763_e373, 0x682e_6ff3_d6b2_b8a3,
    0x748f_82ee_5def_b2fc, 0x78a5_636f_4317_2f60, 0x84c8_7814_a1f0_ab72, 0x8cc7_0208_1a64_39ec,
    0x90be_fffa_2363_1e28, 0xa450_6ceb_de82_bde9, 0xbef9_a3f7_b2c6_7915, 0xc671_78f2_e372_532b,
    0xca27_3ece_ea26_619c, 0xd186_b8c7_21c0_c207, 0xeada_7dd6_cde0_eb1e, 0xf57d_4f7f_ee6e_d178,
    0x06f0_67aa_7217_6fba, 0x0a63_7dc5_a2c8_98a6, 0x113f_9804_bef9_0dae, 0x1b71_0b35_131c_471b,
    0x28db_77f5_2304_7d84, 0x32ca_ab7b_40c7_2493, 0x3c9e_be0a_15c9_bebc, 0x431d_67c4_9c10_0d4c,
    0x4cc5_d4be_cb3e_42b6, 0x597f_299c_fc65_7e2a, 0x5fcb_6fab_3ad6_faec, 0x6c44_198c_4a47_5817,
];

fn compress_sha512(state: &mut [u64; 8], block: &[u8; 128]) {
    let mut w = [0u64; 80];
    for i in 0..16 {
        w[i] = u64::from_be_bytes([
            block[i * 8],
            block[i * 8 + 1],
            block[i * 8 + 2],
            block[i * 8 + 3],
            block[i * 8 + 4],
            block[i * 8 + 5],
            block[i * 8 + 6],
            block[i * 8 + 7],
        ]);
    }
    for i in 16..80 {
        let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
        let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..80 {
        let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA512_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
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
    zeroize_u64(&mut w);
}

pub fn sha512_256(mut data: &[u8]) -> [u8; 32] {
    let mut state = SHA512_256_IV;
    let total_bits = (data.len() as u128).wrapping_mul(8);
    let mut block = [0u8; 128];

    while data.len() >= 128 {
        block.copy_from_slice(&data[..128]);
        compress_sha512(&mut state, &block);
        data = &data[128..];
    }

    let rem = data.len();
    block[..rem].copy_from_slice(data);
    block[rem] = 0x80;
    let mut pos = rem + 1;
    if pos > 112 {
        for b in &mut block[pos..128] {
            *b = 0;
        }
        compress_sha512(&mut state, &block);
        pos = 0;
    }
    for b in &mut block[pos..112] {
        *b = 0;
    }
    block[112..128].copy_from_slice(&total_bits.to_be_bytes());
    compress_sha512(&mut state, &block);

    let mut out = [0u8; 32];
    for i in 0..4 {
        out[i * 8..i * 8 + 8].copy_from_slice(&state[i].to_be_bytes());
    }
    zeroize_u64(&mut state);
    zeroize_bytes(&mut block);
    out
}

// ============================================================================
// RFC 2104 HMAC-SHA256 & RFC 8018 PBKDF2-HMAC-SHA256
// ============================================================================

pub struct HmacSha256 {
    inner_init: Sha256,
    outer_init: Sha256,
}

impl HmacSha256 {
    pub fn new(key: &[u8]) -> Self {
        let mut kblock = [0u8; 64];
        if key.len() > 64 {
            let hashed = sha256(key);
            kblock[..32].copy_from_slice(&hashed);
        } else {
            kblock[..key.len()].copy_from_slice(key);
        }

        let mut ipad = [0x36u8; 64];
        let mut opad = [0x5cu8; 64];
        for i in 0..64 {
            ipad[i] ^= kblock[i];
            opad[i] ^= kblock[i];
        }

        let mut inner_init = Sha256::new();
        inner_init.update(&ipad);
        let mut outer_init = Sha256::new();
        outer_init.update(&opad);

        zeroize_bytes(&mut kblock);
        zeroize_bytes(&mut ipad);
        zeroize_bytes(&mut opad);

        Self {
            inner_init,
            outer_init,
        }
    }

    pub fn mac(&self, data: &[u8]) -> [u8; 32] {
        let mut inner = self.inner_init.clone();
        inner.update(data);
        let inner_digest = inner.finalize();

        let mut outer = self.outer_init.clone();
        outer.update(&inner_digest);
        outer.finalize()
    }

    pub fn mac_two(&self, a: &[u8], b: &[u8]) -> [u8; 32] {
        let mut inner = self.inner_init.clone();
        inner.update(a);
        inner.update(b);
        let inner_digest = inner.finalize();

        let mut outer = self.outer_init.clone();
        outer.update(&inner_digest);
        outer.finalize()
    }
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    HmacSha256::new(key).mac(data)
}

pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    if out.is_empty() || iterations == 0 {
        return;
    }
    let prf = HmacSha256::new(password);
    let mut block_idx: u32 = 1;
    let mut offset = 0usize;

    while offset < out.len() {
        let mut u = prf.mac_two(salt, &block_idx.to_be_bytes());
        let mut t = u;
        for _ in 1..iterations {
            u = prf.mac(&u);
            for j in 0..32 {
                t[j] ^= u[j];
            }
        }
        let take = (out.len() - offset).min(32);
        out[offset..offset + take].copy_from_slice(&t[..take]);
        zeroize_bytes(&mut u);
        zeroize_bytes(&mut t);
        offset += take;
        block_idx = block_idx.wrapping_add(1);
    }
}

// ============================================================================
// RFC 8439 ChaCha20 Stream Cipher
// ============================================================================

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
    let mut initial = [0u32; 16];
    initial[0] = 0x6170_7865;
    initial[1] = 0x3320_646e;
    initial[2] = 0x7962_2d32;
    initial[3] = 0x6b20_6574;
    for i in 0..8 {
        initial[4 + i] = u32::from_le_bytes([
            key[i * 4],
            key[i * 4 + 1],
            key[i * 4 + 2],
            key[i * 4 + 3],
        ]);
    }
    initial[12] = counter;
    for i in 0..3 {
        initial[13 + i] = u32::from_le_bytes([
            nonce[i * 4],
            nonce[i * 4 + 1],
            nonce[i * 4 + 2],
            nonce[i * 4 + 3],
        ]);
    }

    let mut working = initial;
    for _ in 0..10 {
        quarter_round(&mut working, 0, 4, 8, 12);
        quarter_round(&mut working, 1, 5, 9, 13);
        quarter_round(&mut working, 2, 6, 10, 14);
        quarter_round(&mut working, 3, 7, 11, 15);
        quarter_round(&mut working, 0, 5, 10, 15);
        quarter_round(&mut working, 1, 6, 11, 12);
        quarter_round(&mut working, 2, 7, 8, 13);
        quarter_round(&mut working, 3, 4, 9, 14);
    }

    let mut out = [0u8; 64];
    for i in 0..16 {
        let sum = working[i].wrapping_add(initial[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&sum.to_le_bytes());
    }
    zeroize_u32(&mut initial);
    zeroize_u32(&mut working);
    out
}

pub fn chacha20_xor(key: &[u8; 32], initial_counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    let mut counter = initial_counter;
    let mut offset = 0usize;
    while offset < data.len() {
        let mut ks = chacha20_block(key, counter, nonce);
        let take = (data.len() - offset).min(64);
        for i in 0..take {
            data[offset + i] ^= ks[i];
        }
        zeroize_bytes(&mut ks);
        offset += take;
        counter = counter.wrapping_add(1);
    }
}

/// Deterministic ChaCha20 keystream fill (used for Secure Shred Pass 3 PRNG overwrite).
pub fn chacha20_fill_prng(key: &[u8; 32], nonce: &[u8; 12], out: &mut [u8]) {
    for b in out.iter_mut() {
        *b = 0;
    }
    chacha20_xor(key, 1, nonce, out);
}

// ============================================================================
// RFC 8439 Poly1305 Authenticator (Radix-2^26 Constant-Time Pure Integer)
// ============================================================================

pub struct Poly1305 {
    r: [u32; 5],
    h: [u32; 5],
    pad: [u32; 4],
    buf: [u8; 16],
    buf_len: usize,
}

impl Poly1305 {
    pub fn new(key: &[u8; 32]) -> Self {
        let t0 = u32::from_le_bytes([key[0], key[1], key[2], key[3]]);
        let t1 = u32::from_le_bytes([key[4], key[5], key[6], key[7]]);
        let t2 = u32::from_le_bytes([key[8], key[9], key[10], key[11]]);
        let t3 = u32::from_le_bytes([key[12], key[13], key[14], key[15]]);

        let r = [
            t0 & 0x03ff_ffff,
            ((t0 >> 26) | (t1 << 6)) & 0x03ff_ff03,
            ((t1 >> 20) | (t2 << 12)) & 0x03ff_c0ff,
            ((t2 >> 14) | (t3 << 18)) & 0x03f0_3fff,
            (t3 >> 8) & 0x000f_ffff,
        ];
        let pad = [
            u32::from_le_bytes([key[16], key[17], key[18], key[19]]),
            u32::from_le_bytes([key[20], key[21], key[22], key[23]]),
            u32::from_le_bytes([key[24], key[25], key[26], key[27]]),
            u32::from_le_bytes([key[28], key[29], key[30], key[31]]),
        ];
        Self {
            r,
            h: [0u32; 5],
            pad,
            buf: [0u8; 16],
            buf_len: 0,
        }
    }

    fn process_block(&mut self, block: &[u8; 16], hibit: u32) {
        let t0 = u32::from_le_bytes([block[0], block[1], block[2], block[3]]);
        let t1 = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
        let t2 = u32::from_le_bytes([block[8], block[9], block[10], block[11]]);
        let t3 = u32::from_le_bytes([block[12], block[13], block[14], block[15]]);

        let h0 = self.h[0] + (t0 & 0x03ff_ffff);
        let h1 = self.h[1] + (((t0 >> 26) | (t1 << 6)) & 0x03ff_ffff);
        let h2 = self.h[2] + (((t1 >> 20) | (t2 << 12)) & 0x03ff_ffff);
        let h3 = self.h[3] + (((t2 >> 14) | (t3 << 18)) & 0x03ff_ffff);
        let h4 = self.h[4] + ((t3 >> 8) | hibit);

        let r0 = self.r[0] as u64;
        let r1 = self.r[1] as u64;
        let r2 = self.r[2] as u64;
        let r3 = self.r[3] as u64;
        let r4 = self.r[4] as u64;

        let s1 = r1 * 5;
        let s2 = r2 * 5;
        let s3 = r3 * 5;
        let s4 = r4 * 5;

        let h0_64 = h0 as u64;
        let h1_64 = h1 as u64;
        let h2_64 = h2 as u64;
        let h3_64 = h3 as u64;
        let h4_64 = h4 as u64;

        let d0 = h0_64 * r0 + h1_64 * s4 + h2_64 * s3 + h3_64 * s2 + h4_64 * s1;
        let mut d1 = h0_64 * r1 + h1_64 * r0 + h2_64 * s4 + h3_64 * s3 + h4_64 * s2;
        let mut d2 = h0_64 * r2 + h1_64 * r1 + h2_64 * r0 + h3_64 * s4 + h4_64 * s3;
        let mut d3 = h0_64 * r3 + h1_64 * r2 + h2_64 * r1 + h3_64 * r0 + h4_64 * s4;
        let mut d4 = h0_64 * r4 + h1_64 * r3 + h2_64 * r2 + h3_64 * r1 + h4_64 * r0;

        let mut c = (d0 >> 26) as u32;
        let mut nh0 = (d0 as u32) & 0x03ff_ffff;
        d1 += c as u64;
        c = (d1 >> 26) as u32;
        let mut nh1 = (d1 as u32) & 0x03ff_ffff;
        d2 += c as u64;
        c = (d2 >> 26) as u32;
        let nh2 = (d2 as u32) & 0x03ff_ffff;
        d3 += c as u64;
        c = (d3 >> 26) as u32;
        let nh3 = (d3 as u32) & 0x03ff_ffff;
        d4 += c as u64;
        c = (d4 >> 26) as u32;
        let nh4 = (d4 as u32) & 0x03ff_ffff;

        nh0 += c * 5;
        c = nh0 >> 26;
        nh0 &= 0x03ff_ffff;
        nh1 += c;

        self.h = [nh0, nh1, nh2, nh3, nh4];
    }

    pub fn update(&mut self, mut data: &[u8]) {
        if self.buf_len > 0 {
            let take = (16 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 16 {
                let blk = self.buf;
                self.process_block(&blk, 1 << 24);
                self.buf_len = 0;
            }
        }
        while data.len() >= 16 {
            let mut blk = [0u8; 16];
            blk.copy_from_slice(&data[..16]);
            self.process_block(&blk, 1 << 24);
            data = &data[16..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 16] {
        if self.buf_len > 0 {
            let mut blk = [0u8; 16];
            blk[..self.buf_len].copy_from_slice(&self.buf[..self.buf_len]);
            blk[self.buf_len] = 1;
            self.process_block(&blk, 0);
        }

        let mut h0 = self.h[0];
        let mut h1 = self.h[1];
        let mut h2 = self.h[2];
        let mut h3 = self.h[3];
        let mut h4 = self.h[4];

        let mut c = h1 >> 26;
        h1 &= 0x03ff_ffff;
        h2 += c;
        c = h2 >> 26;
        h2 &= 0x03ff_ffff;
        h3 += c;
        c = h3 >> 26;
        h3 &= 0x03ff_ffff;
        h4 += c;
        c = h4 >> 26;
        h4 &= 0x03ff_ffff;
        h0 += c * 5;
        c = h0 >> 26;
        h0 &= 0x03ff_ffff;
        h1 += c;

        // Compute g = h + 5 - 2^130
        let mut g0 = h0.wrapping_add(5);
        c = g0 >> 26;
        g0 &= 0x03ff_ffff;
        let mut g1 = h1.wrapping_add(c);
        c = g1 >> 26;
        g1 &= 0x03ff_ffff;
        let mut g2 = h2.wrapping_add(c);
        c = g2 >> 26;
        g2 &= 0x03ff_ffff;
        let mut g3 = h3.wrapping_add(c);
        c = g3 >> 26;
        g3 &= 0x03ff_ffff;
        let g4 = h4.wrapping_add(c).wrapping_sub(1 << 26);

        // Select h if h < p (g4 high bit set), else g
        let mask = (g4 >> 31).wrapping_sub(1);
        g0 &= mask;
        g1 &= mask;
        g2 &= mask;
        g3 &= mask;
        let g4_sel = g4 & mask;
        let nmask = !mask;
        h0 = (h0 & nmask) | g0;
        h1 = (h1 & nmask) | g1;
        h2 = (h2 & nmask) | g2;
        h3 = (h3 & nmask) | g3;
        h4 = (h4 & nmask) | g4_sel;

        let f0 = ((h0 | (h1 << 26)) as u64) + (self.pad[0] as u64);
        let f1 = (((h1 >> 6) | (h2 << 20)) as u64) + (self.pad[1] as u64) + (f0 >> 32);
        let f2 = (((h2 >> 12) | (h3 << 14)) as u64) + (self.pad[2] as u64) + (f1 >> 32);
        let f3 = (((h3 >> 18) | (h4 << 8)) as u64) + (self.pad[3] as u64) + (f2 >> 32);

        let mut tag = [0u8; 16];
        tag[0..4].copy_from_slice(&(f0 as u32).to_le_bytes());
        tag[4..8].copy_from_slice(&(f1 as u32).to_le_bytes());
        tag[8..12].copy_from_slice(&(f2 as u32).to_le_bytes());
        tag[12..16].copy_from_slice(&(f3 as u32).to_le_bytes());
        tag
    }
}

impl Drop for Poly1305 {
    fn drop(&mut self) {
        zeroize_u32(&mut self.r);
        zeroize_u32(&mut self.h);
        zeroize_u32(&mut self.pad);
        zeroize_bytes(&mut self.buf);
    }
}

#[cfg(test)]
pub fn poly1305_mac(key: &[u8; 32], msg: &[u8]) -> [u8; 16] {
    let mut p = Poly1305::new(key);
    p.update(msg);
    p.finalize()
}

// ============================================================================
// RFC 8439 ChaCha20-Poly1305 AEAD
// ============================================================================

fn compute_aead_tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let mut otk_block = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&otk_block[..32]);
    zeroize_bytes(&mut otk_block);

    let mut poly = Poly1305::new(&otk);
    zeroize_bytes(&mut otk);

    let zeros = [0u8; 16];
    poly.update(aad);
    let aad_pad = (16 - (aad.len() % 16)) % 16;
    if aad_pad > 0 {
        poly.update(&zeros[..aad_pad]);
    }
    poly.update(ciphertext);
    let ct_pad = (16 - (ciphertext.len() % 16)) % 16;
    if ct_pad > 0 {
        poly.update(&zeros[..ct_pad]);
    }
    poly.update(&(aad.len() as u64).to_le_bytes());
    poly.update(&(ciphertext.len() as u64).to_le_bytes());
    poly.finalize()
}

pub fn aead_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let mut ciphertext = plaintext.to_vec();
    chacha20_xor(key, 1, nonce, &mut ciphertext);
    let tag = compute_aead_tag(key, nonce, aad, &ciphertext);
    (ciphertext, tag)
}

pub fn aead_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
) -> Result<Vec<u8>, CryptoError> {
    let expected = compute_aead_tag(key, nonce, aad, ciphertext);
    if !ct_eq(&expected, tag) {
        return Err(CryptoError::AuthFailed);
    }
    let mut plaintext = ciphertext.to_vec();
    chacha20_xor(key, 1, nonce, &mut plaintext);
    Ok(plaintext)
}

// ============================================================================
// `.fmcrypt` (FMCR1) Authenticated Encrypted File Container
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FmcryptHeader {
    pub alg: u8,
    pub flags: u16,
    pub iterations: u32,
    pub salt: [u8; 16],
    pub nonce: [u8; 12],
    pub ciphertext_len: usize,
    pub tag: [u8; 16],
}

impl FmcryptHeader {
    pub fn bind_aad(&self) -> bool {
        (self.flags & 0x0001) != 0
    }
}

pub fn is_fmcrypt_blob(data: &[u8]) -> bool {
    data.len() >= FMCRYPT_MIN_LEN && &data[0..5] == FMCRYPT_MAGIC
}

pub fn parse_fmcrypt_header(data: &[u8]) -> Result<FmcryptHeader, CryptoError> {
    if data.len() < FMCRYPT_MIN_LEN {
        return Err(CryptoError::TooShort);
    }
    if &data[0..5] != FMCRYPT_MAGIC {
        return Err(CryptoError::InvalidMagic);
    }
    let alg = data[5];
    if alg != FMCRYPT_ALG_CHACHA20_POLY1305 {
        return Err(CryptoError::UnsupportedAlgorithm);
    }
    let flags = u16::from_le_bytes([data[6], data[7]]);
    let iterations = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    if !(KDF_ITER_MIN..=KDF_ITER_MAX).contains(&iterations) {
        return Err(CryptoError::InvalidIterations);
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&data[12..28]);
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&data[28..40]);
    let ct_end = data.len() - FMCRYPT_TAG_LEN;
    let mut tag = [0u8; 16];
    tag.copy_from_slice(&data[ct_end..]);

    Ok(FmcryptHeader {
        alg,
        flags,
        iterations,
        salt,
        nonce,
        ciphertext_len: ct_end - FMCRYPT_HEADER_LEN,
        tag,
    })
}

pub fn encrypt_fmcrypt(
    plaintext: &[u8],
    passphrase: &[u8],
    iterations: u32,
    salt: [u8; 16],
    nonce: [u8; 12],
    bind_aad: bool,
) -> Result<(Vec<u8>, FmcryptHeader), CryptoError> {
    if passphrase.is_empty() {
        return Err(CryptoError::EmptyPassphrase);
    }
    if !(KDF_ITER_MIN..=KDF_ITER_MAX).contains(&iterations) {
        return Err(CryptoError::InvalidIterations);
    }
    if plaintext.len() > 16 * 1024 * 1024 {
        return Err(CryptoError::MessageTooLarge);
    }

    let mut raw_key = [0u8; 32];
    pbkdf2_hmac_sha256(passphrase, &salt, iterations, &mut raw_key);
    let key = SecretKey::new(raw_key);
    zeroize_bytes(&mut raw_key);

    let flags: u16 = if bind_aad { 0x0001 } else { 0x0000 };
    let mut header = [0u8; FMCRYPT_HEADER_LEN];
    header[0..5].copy_from_slice(FMCRYPT_MAGIC);
    header[5] = FMCRYPT_ALG_CHACHA20_POLY1305;
    header[6..8].copy_from_slice(&flags.to_le_bytes());
    header[8..12].copy_from_slice(&iterations.to_le_bytes());
    header[12..28].copy_from_slice(&salt);
    header[28..40].copy_from_slice(&nonce);

    let aad: &[u8] = if bind_aad { &header } else { &[] };
    let (ciphertext, tag) = aead_encrypt(key.as_bytes(), &nonce, aad, plaintext);

    let mut blob = Vec::with_capacity(FMCRYPT_HEADER_LEN + ciphertext.len() + FMCRYPT_TAG_LEN);
    blob.extend_from_slice(&header);
    blob.extend_from_slice(&ciphertext);
    blob.extend_from_slice(&tag);

    let parsed = FmcryptHeader {
        alg: FMCRYPT_ALG_CHACHA20_POLY1305,
        flags,
        iterations,
        salt,
        nonce,
        ciphertext_len: ciphertext.len(),
        tag,
    };
    Ok((blob, parsed))
}

pub fn decrypt_fmcrypt(
    blob: &[u8],
    passphrase: &[u8],
) -> Result<(Vec<u8>, FmcryptHeader), CryptoError> {
    if passphrase.is_empty() {
        return Err(CryptoError::EmptyPassphrase);
    }
    let hdr = parse_fmcrypt_header(blob)?;

    let mut raw_key = [0u8; 32];
    pbkdf2_hmac_sha256(passphrase, &hdr.salt, hdr.iterations, &mut raw_key);
    let key = SecretKey::new(raw_key);
    zeroize_bytes(&mut raw_key);

    let aad: &[u8] = if hdr.bind_aad() {
        &blob[0..FMCRYPT_HEADER_LEN]
    } else {
        &[]
    };
    let ciphertext = &blob[FMCRYPT_HEADER_LEN..blob.len() - FMCRYPT_TAG_LEN];
    let plaintext = aead_decrypt(key.as_bytes(), &hdr.nonce, aad, ciphertext, &hdr.tag)?;
    Ok((plaintext, hdr))
}

// ============================================================================
// Pure-Integer Passphrase Strength & Deterministic Entropy Stream
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassphraseStrength {
    pub score: u8,         // 0..=100
    pub entropy_bits: u16, // integer estimated bits
    pub label: &'static str,
}

/// Pure-integer passphrase strength estimator (ZERO floats, never stores or returns passphrase).
pub fn evaluate_passphrase_strength(pass: &str) -> PassphraseStrength {
    if pass.is_empty() {
        return PassphraseStrength {
            score: 0,
            entropy_bits: 0,
            label: "Empty",
        };
    }
    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_digit = false;
    let mut has_symbol = false;
    let mut char_count = 0u32;
    let mut unique_mask_ascii = [0u64; 2];
    let mut unique_non_ascii = 0u32;
    let mut prev_ch: Option<u32> = None;
    let mut repeat_penalty = 0u32;

    for ch in pass.chars() {
        char_count += 1;
        let code = ch as u32;
        if let Some(p) = prev_ch {
            if p == code || p + 1 == code || code + 1 == p {
                repeat_penalty += 2;
            }
        }
        prev_ch = Some(code);

        if ch.is_ascii_lowercase() {
            has_lower = true;
        } else if ch.is_ascii_uppercase() {
            has_upper = true;
        } else if ch.is_ascii_digit() {
            has_digit = true;
        } else {
            has_symbol = true;
        }

        if code < 128 {
            let idx = (code / 64) as usize;
            let bit = 1u64 << (code % 64);
            unique_mask_ascii[idx] |= bit;
        } else {
            unique_non_ascii += 1;
        }
    }

    let pool: u32 = (if has_lower { 26 } else { 0 })
        + (if has_upper { 26 } else { 0 })
        + (if has_digit { 10 } else { 0 })
        + (if has_symbol { 32 } else { 0 });

    // Integer log2(pool) * 10 approximation
    let bits_per_char_x10: u32 = match pool {
        0..=10 => 33,  // ~3.32 bits
        11..=26 => 47, // ~4.70 bits
        27..=36 => 51, // ~5.17 bits
        37..=52 => 57, // ~5.70 bits
        53..=62 => 59, // ~5.95 bits
        63..=84 => 63, // ~6.39 bits
        _ => 65,       // ~6.55 bits
    };

    let unique_cnt =
        unique_mask_ascii[0].count_ones() + unique_mask_ascii[1].count_ones() + unique_non_ascii;
    let effective_len = if unique_cnt * 2 < char_count {
        unique_cnt + (char_count - unique_cnt) / 3
    } else {
        char_count
    };

    let raw_bits = (effective_len.saturating_mul(bits_per_char_x10)) / 10;
    let bits = raw_bits.saturating_sub(repeat_penalty).min(256) as u16;
    let score = ((bits as u32 * 100) / 96).min(100) as u8;
    let label = match score {
        0 => "Empty",
        1..=34 => "Weak",
        35..=64 => "Fair",
        65..=84 => "Strong",
        _ => "Fortress",
    };

    PassphraseStrength {
        score,
        entropy_bits: bits,
        label,
    }
}

/// Generate a high-entropy passphrase using ChaCha20 driven by 32-byte seed material.
pub fn generate_passphrase_from_seed(seed: &[u8; 32], counter: u32) -> String {
    const CHARSET: &[u8] =
        b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_=+";
    let mut nonce = [0u8; 12];
    nonce[0..4].copy_from_slice(&counter.to_le_bytes());
    nonce[4..12].copy_from_slice(b"FMCRPASS");
    let mut block = chacha20_block(seed, 1, &nonce);

    let mut out = String::with_capacity(20);
    for i in 0..20 {
        let idx = (block[i] as usize) % CHARSET.len();
        out.push(CHARSET[idx] as char);
    }
    zeroize_bytes(&mut block);
    out
}

/// Format a detached HMAC-SHA256 `.mac` manifest file (clean, verifiable, zero secret leakage).
pub fn format_mac_file(target_name: &str, file_size: usize, mac_hex: &str) -> String {
    format!(
        "# FileCrypt HMAC-SHA256 Detached Signature\nALG=HMAC-SHA256\nFILE={target_name}\nBYTES={file_size}\nMAC={mac_hex}\n"
    )
}

/// Parse a `.mac` detached signature file, returning `(mac_hex, optional_filename)`.
pub fn parse_mac_file(text: &str) -> Option<(String, Option<String>)> {
    let mut mac_hex: Option<String> = None;
    let mut fname: Option<String> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("MAC=") {
            let norm = normalize_hex(rest);
            if norm.len() == 64 {
                mac_hex = Some(norm);
            }
        } else if let Some(rest) = line.strip_prefix("FILE=") {
            fname = Some(String::from(rest.trim()));
        } else if mac_hex.is_none() {
            // Also accept raw `<64-hex>  <filename>` format
            let mut parts = line.split_whitespace();
            if let Some(first) = parts.next() {
                let norm = normalize_hex(first);
                if norm.len() == 64 {
                    mac_hex = Some(norm);
                    if let Some(second) = parts.next() {
                        fname = Some(String::from(second.trim_start_matches('*')));
                    }
                }
            }
        }
    }
    mac_hex.map(|m| (m, fname))
}
