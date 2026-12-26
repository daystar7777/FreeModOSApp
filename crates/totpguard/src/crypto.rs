//! TotpGuard — Pure integer Rust `no_std + alloc` cryptography primitives:
//! - Volatile zeroization & constant-time comparison
//! - SHA-1 (FIPS 180-4) & HMAC-SHA1 (RFC 2104)
//! - SHA-256 (FIPS 180-4) & HMAC-SHA256 (RFC 2104)
//! - PBKDF2-HMAC-SHA256 (RFC 2898)
//! - ChaCha20 (RFC 8439)
//! - Authenticated `TGV1` vault encryption (ChaCha20 + Encrypt-then-MAC HMAC-SHA256)

use alloc::{string::String, vec, vec::Vec};
use core::ptr::write_volatile;
use core::sync::atomic::{compiler_fence, Ordering};

/// Volatile-zeroize a byte slice so secrets are scrubbed from memory without dead-store elimination.
#[inline(never)]
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned, exclusively-borrowed mutable reference.
        unsafe {
            write_volatile(b as *mut u8, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

/// Volatile-zeroize the backing buffer of a `Vec<u8>` and clear it.
#[inline(never)]
pub fn zeroize_vec(v: &mut Vec<u8>) {
    zeroize_bytes(v.as_mut_slice());
    v.clear();
}

/// Volatile-zeroize the backing UTF-8 buffer of a `String` and clear it.
#[inline(never)]
pub fn zeroize_string(s: &mut String) {
    // SAFETY: We immediately clear `s` after writing zeros (and 0x00 is valid UTF-8 anyway).
    unsafe {
        zeroize_bytes(s.as_bytes_mut());
    }
    s.clear();
}

/// Constant-time equality check to prevent timing leaks on MAC tags.
#[inline(never)]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    compiler_fence(Ordering::SeqCst);
    diff == 0
}

// ============================================================================
// SHA-1 (FIPS 180-4)
// ============================================================================

pub struct Sha1 {
    state: [u32; 5],
    block: [u8; 64],
    block_len: usize,
    total_bits: u64,
}

impl Sha1 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6745_2301,
                0xEFCD_AB89,
                0x98BA_DCFE,
                0x1032_5476,
                0xC3D2_E1F0,
            ],
            block: [0u8; 64],
            block_len: 0,
            total_bits: 0,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) << 3);
        let mut idx = 0;
        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            idx += take;
            if self.block_len == 64 {
                let blk = self.block;
                self.compress(&blk);
                self.block_len = 0;
            }
        }
        while idx + 64 <= data.len() {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[idx..idx + 64]);
            self.compress(&blk);
            idx += 64;
        }
        if idx < data.len() {
            let rem = data.len() - idx;
            self.block[..rem].copy_from_slice(&data[idx..]);
            self.block_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 20] {
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            for b in &mut self.block[self.block_len..64] {
                *b = 0;
            }
            let blk = self.block;
            self.compress(&blk);
            self.block_len = 0;
        }
        for b in &mut self.block[self.block_len..56] {
            *b = 0;
        }
        self.block[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let blk = self.block;
        self.compress(&blk);

        let mut out = [0u8; 20];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        zeroize_bytes(&mut self.block);
        out
    }

    fn compress(&mut self, blk: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                blk[i * 4],
                blk[i * 4 + 1],
                blk[i * 4 + 2],
                blk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];

        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC_u32),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h = Sha1::new();
    h.update(data);
    h.finalize()
}

pub fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let kh = sha1(key);
        k_block[..20].copy_from_slice(&kh);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha1::new();
    inner.update(&ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha1::new();
    outer.update(&opad);
    outer.update(&inner_hash);
    let mac = outer.finalize();

    zeroize_bytes(&mut k_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    mac
}

// ============================================================================
// SHA-256 (FIPS 180-4)
// ============================================================================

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

pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bits: u64,
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
                0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
            ],
            block: [0u8; 64],
            block_len: 0,
            total_bits: 0,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) << 3);
        let mut idx = 0;
        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            idx += take;
            if self.block_len == 64 {
                let blk = self.block;
                self.compress(&blk);
                self.block_len = 0;
            }
        }
        while idx + 64 <= data.len() {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[idx..idx + 64]);
            self.compress(&blk);
            idx += 64;
        }
        if idx < data.len() {
            let rem = data.len() - idx;
            self.block[..rem].copy_from_slice(&data[idx..]);
            self.block_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        self.block[self.block_len] = 0x80;
        self.block_len += 1;
        if self.block_len > 56 {
            for b in &mut self.block[self.block_len..64] {
                *b = 0;
            }
            let blk = self.block;
            self.compress(&blk);
            self.block_len = 0;
        }
        for b in &mut self.block[self.block_len..56] {
            *b = 0;
        }
        self.block[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let blk = self.block;
        self.compress(&blk);

        let mut out = [0u8; 32];
        for (i, &w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        zeroize_bytes(&mut self.block);
        out
    }

    fn compress(&mut self, blk: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                blk[i * 4],
                blk[i * 4 + 1],
                blk[i * 4 + 2],
                blk[i * 4 + 3],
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

        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];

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

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let kh = sha256(key);
        k_block[..32].copy_from_slice(&kh);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(&ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(&opad);
    outer.update(&inner_hash);
    let mac = outer.finalize();

    zeroize_bytes(&mut k_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    mac
}

/// PBKDF2-HMAC-SHA256 (RFC 2898) producing 64 bytes (32B cipher key + 32B MAC key).
pub fn pbkdf2_hmac_sha256_64(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 64] {
    let iters = iterations.max(1);
    let mut out = [0u8; 64];
    let mut salt_blk = Vec::with_capacity(salt.len() + 4);
    for block_idx in 1u32..=2u32 {
        salt_blk.clear();
        salt_blk.extend_from_slice(salt);
        salt_blk.extend_from_slice(&block_idx.to_be_bytes());
        let mut u = hmac_sha256(password, &salt_blk);
        let mut acc = u;
        for _ in 1..iters {
            u = hmac_sha256(password, &u);
            for (a, &b) in acc.iter_mut().zip(u.iter()) {
                *a ^= b;
            }
        }
        let dst_off = ((block_idx - 1) as usize) * 32;
        out[dst_off..dst_off + 32].copy_from_slice(&acc);
        zeroize_bytes(&mut u);
        zeroize_bytes(&mut acc);
    }
    zeroize_vec(&mut salt_blk);
    out
}

// ============================================================================
// ChaCha20 (RFC 8439)
// ============================================================================

#[inline]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]);
    s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_left(7);
}

pub fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut state = [0u32; 16];
    state[0] = 0x6170_7865; // "expa"
    state[1] = 0x3320_646e; // "nd 3"
    state[2] = 0x7962_2d32; // "2-by"
    state[3] = 0x6b20_6574; // "te k"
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
        let w = working[i].wrapping_add(state[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

pub fn chacha20_xor(key: &[u8; 32], initial_counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    let mut counter = initial_counter;
    for chunk in data.chunks_mut(64) {
        let mut ks = chacha20_block(key, counter, nonce);
        for (b, &k) in chunk.iter_mut().zip(ks.iter()) {
            *b ^= k;
        }
        zeroize_bytes(&mut ks);
        counter = counter.wrapping_add(1);
    }
}

// ============================================================================
// Authenticated Vault Container (`TGV1`: ChaCha20 + HMAC-SHA256)
// ============================================================================

pub const VAULT_MAGIC: [u8; 4] = *b"TGV1";
pub const VAULT_FLAG_CUSTOM_PASS: u8 = 1 << 0;
pub const DEFAULT_KDF_ITERS: u32 = 1024;
const HEADER_LEN: usize = 4 + 1 + 3 + 16 + 12 + 4 + 4; // 44 bytes
const TAG_LEN: usize = 32;

/// Encrypt plaintext vault bytes using ChaCha20 + Encrypt-then-MAC HMAC-SHA256.
pub fn encrypt_vault_bytes(
    plaintext: &[u8],
    passphrase: &[u8],
    salt: [u8; 16],
    nonce: [u8; 12],
    flags: u8,
    iterations: u32,
) -> Vec<u8> {
    let mut derived = pbkdf2_hmac_sha256_64(passphrase, &salt, iterations);
    let mut enc_key = [0u8; 32];
    let mut mac_key = [0u8; 32];
    enc_key.copy_from_slice(&derived[..32]);
    mac_key.copy_from_slice(&derived[32..64]);
    zeroize_bytes(&mut derived);

    let mut ciphertext = plaintext.to_vec();
    chacha20_xor(&enc_key, 1, &nonce, &mut ciphertext);

    let mut out = Vec::with_capacity(HEADER_LEN + ciphertext.len() + TAG_LEN);
    out.extend_from_slice(&VAULT_MAGIC);
    out.push(flags);
    out.extend_from_slice(&[0u8; 3]);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&iterations.to_le_bytes());
    out.extend_from_slice(&(ciphertext.len() as u32).to_le_bytes());
    out.extend_from_slice(&ciphertext);

    let tag = hmac_sha256(&mac_key, &out);
    out.extend_from_slice(&tag);

    zeroize_bytes(&mut enc_key);
    zeroize_bytes(&mut mac_key);
    out
}

/// Authenticate and decrypt a `TGV1` encrypted vault container.
/// Returns `(plaintext, flags)` or an error string on corruption, truncation, or wrong passphrase.
pub fn decrypt_vault_bytes(blob: &[u8], passphrase: &[u8]) -> Result<(Vec<u8>, u8), &'static str> {
    if blob.len() < HEADER_LEN + TAG_LEN {
        return Err("Vault file truncated or invalid");
    }
    if blob[0..4] != VAULT_MAGIC {
        return Err("Not a TotpGuard TGV1 vault file");
    }
    let flags = blob[4];
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&blob[8..24]);
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&blob[24..36]);
    let iterations = u32::from_le_bytes([blob[36], blob[37], blob[38], blob[39]]);
    let ct_len = u32::from_le_bytes([blob[40], blob[41], blob[42], blob[43]]) as usize;

    if iterations == 0 || iterations > 200_000 {
        return Err("Unsupported vault KDF iteration count");
    }
    if HEADER_LEN.saturating_add(ct_len).saturating_add(TAG_LEN) != blob.len() {
        return Err("Vault payload length mismatch");
    }

    let authed_slice = &blob[..HEADER_LEN + ct_len];
    let stored_tag = &blob[HEADER_LEN + ct_len..];

    let mut derived = pbkdf2_hmac_sha256_64(passphrase, &salt, iterations);
    let mut enc_key = [0u8; 32];
    let mut mac_key = [0u8; 32];
    enc_key.copy_from_slice(&derived[..32]);
    mac_key.copy_from_slice(&derived[32..64]);
    zeroize_bytes(&mut derived);

    let expected_tag = hmac_sha256(&mac_key, authed_slice);
    zeroize_bytes(&mut mac_key);

    if !ct_eq(&expected_tag, stored_tag) {
        zeroize_bytes(&mut enc_key);
        return Err("Authentication failed (wrong passphrase or tampered vault)");
    }

    let mut plaintext = vec![0u8; ct_len];
    plaintext.copy_from_slice(&blob[HEADER_LEN..HEADER_LEN + ct_len]);
    chacha20_xor(&enc_key, 1, &nonce, &mut plaintext);
    zeroize_bytes(&mut enc_key);

    Ok((plaintext, flags))
}

/// Deterministic non-cryptographic entropy mixer for salt/nonce/seed generation in offline `no_std`.
pub fn derive_entropy_bytes(seed_a: u64, seed_b: u64, domain: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"TotpGuard-Entropy-v1:");
    h.update(domain);
    h.update(&seed_a.to_le_bytes());
    h.update(&seed_b.to_le_bytes());
    h.finalize()
}
