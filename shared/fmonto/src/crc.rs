//! Pure-scalar CRC-32C (Castagnoli, `0x82F63B78`) and keyed polynomial checksum (`content_sum`)
//! over the Mersenne prime `2^61 - 1` (`FORMAT.ko.md` §2).
//!
//! No SIMD/SSE intrinsics and no 128-bit division are used, keeping `fmonto` compatible with
//! `no_std`, kernel SSE-free checks, and freestanding `x86_64-unknown-none` targets.

/// Mersenne prime `2^61 - 1` used by `content_sum`.
pub const PRIME: u64 = (1u64 << 61) - 1;

const POLY: u32 = 0x82F6_3B78;

const fn make_tables() -> [[u32; 256]; 4] {
    let mut tables = [[0u32; 256]; 4];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if (c & 1) != 0 {
                (c >> 1) ^ POLY
            } else {
                c >> 1
            };
            k += 1;
        }
        tables[0][i] = c;
        i += 1;
    }
    let mut t = 1usize;
    while t < 4 {
        let mut j = 0usize;
        while j < 256 {
            let prev = tables[t - 1][j];
            tables[t][j] = tables[0][(prev & 0xFF) as usize] ^ (prev >> 8);
            j += 1;
        }
        t += 1;
    }
    tables
}

static CRC_TABLES: [[u32; 256]; 4] = make_tables();

/// Streaming CRC-32C hasher (slice-by-4 scalar implementation).
#[derive(Clone, Copy, Debug)]
pub struct Crc32c {
    state: u32,
}

impl Crc32c {
    #[inline]
    pub const fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    #[inline]
    pub fn update(&mut self, mut data: &[u8]) {
        let mut c = self.state;
        let t0 = &CRC_TABLES[0];
        let t1 = &CRC_TABLES[1];
        let t2 = &CRC_TABLES[2];
        let t3 = &CRC_TABLES[3];

        while data.len() >= 4 {
            let w = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) ^ c;
            c = t3[(w & 0xFF) as usize]
                ^ t2[((w >> 8) & 0xFF) as usize]
                ^ t1[((w >> 16) & 0xFF) as usize]
                ^ t0[((w >> 24) & 0xFF) as usize];
            data = &data[4..];
        }
        for &b in data {
            c = t0[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
        }
        self.state = c;
    }

    #[inline]
    pub const fn finalize(self) -> u32 {
        self.state ^ 0xFFFF_FFFF
    }
}

impl Default for Crc32c {
    fn default() -> Self {
        Self::new()
    }
}

/// Computes CRC-32C of `data`.
#[inline]
pub fn crc32c(data: &[u8]) -> u32 {
    let mut h = Crc32c::new();
    h.update(data);
    h.finalize()
}

/// Computes CRC-32C over a sequence of byte slices without intermediate allocation.
#[inline]
pub fn crc32c_slices(slices: &[&[u8]]) -> u32 {
    let mut h = Crc32c::new();
    for s in slices {
        h.update(s);
    }
    h.finalize()
}

/// Reduces a 128-bit value modulo `PRIME = 2^61 - 1` without 128-bit division.
///
/// Valid for all `x < 2^122 + 2^61`, which covers `h * r + word` for `h, r < PRIME`.
#[inline]
const fn mod_prime_u128(x: u128) -> u64 {
    const P: u128 = PRIME as u128;
    // x <= (2^61-2)^2 + (2^32-1) < 2^122, so (x >> 61) < 2^61.
    let s1 = (x & P) + (x >> 61);
    // s1 < 2^62; folding once more puts s2 <= 2 * P.
    let s2 = (s1 & P) + (s1 >> 61);
    let r = s2 as u64;
    if r >= PRIME {
        r - PRIME
    } else {
        r
    }
}

/// Reduces a 64-bit unsigned integer modulo `PRIME = 2^61 - 1`.
#[inline]
const fn mod_prime_u64(x: u64) -> u64 {
    let s = (x & PRIME) + (x >> 61);
    if s >= PRIME {
        s - PRIME
    } else {
        s
    }
}

/// Computes the keyed polynomial content checksum (`FORMAT.ko.md` §2).
///
/// `key` is the first 8 bytes of `log_nonce` interpreted as little-endian `u64` mod `2^61 - 1`.
/// The initial accumulator is `data.len() mod PRIME`, followed by each little-endian 32-bit word
/// (zero-padded to a 4-byte boundary).
pub fn content_sum(key: &[u8; 8], data: &[u8]) -> u64 {
    let r = mod_prime_u64(u64::from_le_bytes(*key)) as u128;
    let mut h = mod_prime_u64(data.len() as u64);

    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        let word = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        h = mod_prime_u128((h as u128) * r + u128::from(word));
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut tail = [0u8; 4];
        tail[..rem.len()].copy_from_slice(rem);
        let word = u32::from_le_bytes(tail);
        h = mod_prime_u128((h as u128) * r + u128::from(word));
    }
    h
}

/// Computes `content_sum` across two contiguous slices (e.g., 32-byte prefix + block body +
/// zero padding up to `total_len`), avoiding an extra buffer copy on block verification.
pub fn content_sum_padded(key: &[u8; 8], slices: &[&[u8]], total_len: usize) -> u64 {
    let r = mod_prime_u64(u64::from_le_bytes(*key)) as u128;
    let mut h = mod_prime_u64(total_len as u64);

    let mut buf = [0u8; 4];
    let mut buf_len = 0usize;
    let mut seen = 0usize;

    for &slice in slices {
        let mut s = slice;
        if buf_len > 0 {
            let need = 4 - buf_len;
            let take = need.min(s.len());
            buf[buf_len..buf_len + take].copy_from_slice(&s[..take]);
            buf_len += take;
            seen += take;
            s = &s[take..];
            if buf_len == 4 {
                let word = u32::from_le_bytes(buf);
                h = mod_prime_u128((h as u128) * r + u128::from(word));
                buf_len = 0;
            }
        }
        let mut chunks = s.chunks_exact(4);
        for chunk in &mut chunks {
            let word = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            h = mod_prime_u128((h as u128) * r + u128::from(word));
        }
        seen += s.len() - chunks.remainder().len();
        let rem = chunks.remainder();
        if !rem.is_empty() {
            buf[..rem.len()].copy_from_slice(rem);
            buf_len = rem.len();
            seen += rem.len();
        }
    }

    if buf_len > 0 {
        for b in &mut buf[buf_len..4] {
            *b = 0;
        }
        let word = u32::from_le_bytes(buf);
        h = mod_prime_u128((h as u128) * r + u128::from(word));
        seen = seen.saturating_add(4 - buf_len);
    }

    // Remaining zero-padded 4-byte words up to ceil(total_len / 4) * 4.
    let padded_total = (total_len + 3) & !3;
    if padded_total > seen {
        let zero_words = (padded_total - seen) / 4;
        for _ in 0..zero_words {
            h = mod_prime_u128((h as u128) * r);
        }
    }
    h
}
