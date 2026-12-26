//! Pure-integer HyperLogLog (p=10, m=1024 registers, `#![deny(clippy::float_arithmetic)]`).
//!
//! Uses a deterministic 64-bit SplitMix/FNV-1a-avalanche hash, exact fixed-point `u128`
//! harmonic mean (`2^56 >> R_j`), and exact Q32 fixed-point `ln(x)` LinearCounting correction
//! for small cardinalities. Supports `PFADD`, `PFCOUNT` (single & multi-key), and `PFMERGE`.

#![deny(clippy::float_arithmetic)]

use alloc::vec::Vec;

pub const HLL_P: u32 = 10;
pub const HLL_M: usize = 1 << HLL_P; // 1024 registers

/// Compact 1024-register HyperLogLog sketch (1 KiB per key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HllRegisterSet {
    pub regs: Vec<u8>,
}

impl Default for HllRegisterSet {
    fn default() -> Self {
        Self::new()
    }
}

impl HllRegisterSet {
    pub fn new() -> Self {
        Self {
            regs: alloc::vec![0u8; HLL_M],
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != HLL_M {
            return None;
        }
        Some(Self {
            regs: bytes.to_vec(),
        })
    }

    /// Add one element; returns `true` if any register changed.
    pub fn add(&mut self, elem: &[u8]) -> bool {
        let h = hash64(elem);
        let idx = (h >> (64 - HLL_P)) as usize;
        // Remaining 54 bits shifted to MSB; count leading zeros + 1 (range 1..=55)
        let w = h << HLL_P;
        let rho = if w == 0 {
            (64 - HLL_P + 1) as u8
        } else {
            (w.leading_zeros() + 1) as u8
        };
        if rho > self.regs[idx] {
            self.regs[idx] = rho;
            true
        } else {
            false
        }
    }

    /// Merge another HLL sketch in-place (`reg[i] = max(reg[i], other[i])`).
    pub fn merge_from(&mut self, other: &Self) {
        for (a, &b) in self.regs.iter_mut().zip(other.regs.iter()) {
            if b > *a {
                *a = b;
            }
        }
    }

    /// Estimate distinct cardinality using pure integer arithmetic (zero floats!).
    pub fn count(&self) -> u64 {
        let mut inv_sum: u128 = 0;
        let mut zeros: u64 = 0;
        for &r in &self.regs {
            if r == 0 {
                zeros += 1;
                inv_sum += 1u128 << 56;
            } else {
                let shift = (r as u32).min(56);
                inv_sum += 1u128 << (56 - shift);
            }
        }
        if inv_sum == 0 {
            return 0;
        }
        // alpha_1024 = 0.7213 / (1 + 1.079 / 1024) = 0.72054079... -> 720_541 / 1_000_000
        // Raw estimate E = alpha_m * m^2 / sum(2^-R_j)
        // With inv_sum scaled by 2^56:
        // E = (720_541 * 1024 * 1024 * 2^56) / (inv_sum * 1_000_000)
        // Compute in two safe steps to avoid u128 overflow:
        // 720_541 * 1_048_576 = 755_542_081_536 (< 2^40)
        // Multiply by 2^56 -> ~ 2^96 (fits easily in u128!)
        let numer: u128 = (720_541u128 * (HLL_M as u128) * (HLL_M as u128)) << 56;
        let denom: u128 = inv_sum.saturating_mul(1_000_000u128);
        let raw_est = (numer / denom) as u64;

        // Small range correction: LinearCounting when raw_est <= 2.5 * m (2560) and zeros > 0
        if raw_est <= (HLL_M as u64 * 5) / 2 && zeros > 0 {
            // m * ln(m / zeros)
            let ln_q32 = fixed_ln_ratio_q32(HLL_M as u64, zeros);
            return ((HLL_M as u128 * ln_q32 as u128 + (1u128 << 31)) >> 32) as u64;
        }
        raw_est
    }

    /// Estimate cardinality of the union of multiple HLL sketches.
    pub fn count_union(sketches: &[&Self]) -> u64 {
        if sketches.is_empty() {
            return 0;
        }
        if sketches.len() == 1 {
            return sketches[0].count();
        }
        let mut merged = Self::new();
        for s in sketches {
            merged.merge_from(s);
        }
        merged.count()
    }
}

/// Deterministic 64-bit hash with Murmur3 / SplitMix64 finalizer (strong bit avalanche).
fn hash64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (data.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 27;
    }
    // SplitMix64 finalizer
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    h
}

/// Pure-integer Q32 fixed-point `ln(num / den)` for `num >= den > 0`.
/// Uses binary normalization `x = 2^k * f` (`f in [1, 2)`) and the rapidly converging
/// `ln(f) = 2 * (y + y^3/3 + y^5/5 + y^7/7 + y^9/9)` where `y = (f - 1) / (f + 1) <= 1/3`.
fn fixed_ln_ratio_q32(num: u64, den: u64) -> u64 {
    if num <= den || den == 0 {
        return 0;
    }
    const LN2_Q32: u128 = 2_977_044_472; // round(ln(2) * 2^32)
    let mut f_q32: u128 = ((num as u128) << 32) / (den as u128);
    let mut k: u128 = 0;
    while f_q32 >= (2u128 << 32) {
        f_q32 >>= 1;
        k += 1;
    }
    // y = (f - 1) / (f + 1) in Q32
    let one = 1u128 << 32;
    let y = ((f_q32 - one) << 32) / (f_q32 + one);
    let y2 = (y * y) >> 32;
    let mut term = y;
    let mut sum = term;
    for d in [3u128, 5, 7, 9, 11] {
        term = (term * y2) >> 32;
        sum += term / d;
    }
    let ln_f = sum * 2;
    (k * LN2_Q32 + ln_f) as u64
}
