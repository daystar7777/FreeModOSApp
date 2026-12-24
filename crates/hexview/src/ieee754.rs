//! Pure-integer IEEE-754 `f32` and `f64` decimal formatter (`no_std + alloc`, zero float ops).
//! Avoids soft-float ABI/formatting overhead on `x86_64-unknown-none` while decoding all
//! normal, subnormal, signed-zero, infinity, and NaN bit patterns accurately.

use alloc::{format, string::String, vec, vec::Vec};
use core::cmp::Ordering;

/// Minimal base-2^32 unsigned big integer for exact binary-to-decimal IEEE-754 conversion.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BigUint {
    limbs: Vec<u32>, // little-endian base 2^32, no trailing zero limbs
}

impl BigUint {
    fn from_u64(v: u64) -> Self {
        if v == 0 {
            Self { limbs: Vec::new() }
        } else if v <= u32::MAX as u64 {
            Self { limbs: vec![v as u32] }
        } else {
            Self {
                limbs: vec![v as u32, (v >> 32) as u32],
            }
        }
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    fn bit_len(&self) -> usize {
        let Some(&top) = self.limbs.last() else {
            return 0;
        };
        (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize)
    }

    fn shl_assign(&mut self, shift: usize) {
        if self.is_zero() || shift == 0 {
            return;
        }
        let word_shift = shift / 32;
        let bit_shift = shift % 32;
        if bit_shift == 0 {
            let mut out = vec![0u32; word_shift + self.limbs.len()];
            out[word_shift..].copy_from_slice(&self.limbs);
            self.limbs = out;
            return;
        }
        let mut out = vec![0u32; word_shift + self.limbs.len() + 1];
        let mut carry = 0u32;
        for (i, &w) in self.limbs.iter().enumerate() {
            out[word_shift + i] = (w << bit_shift) | carry;
            carry = w >> (32 - bit_shift);
        }
        if carry != 0 {
            out[word_shift + self.limbs.len()] = carry;
        }
        self.limbs = out;
        self.trim();
    }

    fn mul_u32_assign(&mut self, m: u32) {
        if self.is_zero() || m == 1 {
            return;
        }
        if m == 0 {
            self.limbs.clear();
            return;
        }
        let m64 = m as u64;
        let mut carry = 0u64;
        for limb in &mut self.limbs {
            let prod = (*limb as u64) * m64 + carry;
            *limb = prod as u32;
            carry = prod >> 32;
        }
        if carry != 0 {
            self.limbs.push(carry as u32);
        }
    }

    fn mul_pow10_assign(&mut self, mut p: usize) {
        while p >= 9 {
            self.mul_u32_assign(1_000_000_000);
            p -= 9;
        }
        const POW10: [u32; 9] = [
            1, 10, 100, 1_000, 10_000, 100_000, 1_000_000, 10_000_000, 100_000_000,
        ];
        if p > 0 {
            self.mul_u32_assign(POW10[p]);
        }
    }

    fn cmp_mag(&self, other: &Self) -> Ordering {
        if self.limbs.len() != other.limbs.len() {
            return self.limbs.len().cmp(&other.limbs.len());
        }
        for (&a, &b) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
            if a != b {
                return a.cmp(&b);
            }
        }
        Ordering::Equal
    }

    /// Computes `self -= other` assuming `self >= other`.
    fn sub_assign(&mut self, other: &Self) {
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let a = self.limbs[i] as i64;
            let b = other.limbs.get(i).copied().unwrap_or(0) as i64;
            let mut diff = a - b - borrow;
            if diff < 0 {
                diff += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            self.limbs[i] = diff as u32;
        }
        self.trim();
    }

    /// Returns `floor(self / den)` when quotient is guaranteed in `0..=9`, updating `self %= den`.
    fn div_rem_digit(&mut self, den: &Self) -> u8 {
        let mut q = 0u8;
        while q < 9 && self.cmp_mag(den) != Ordering::Less {
            self.sub_assign(den);
            q += 1;
        }
        q
    }
}

fn format_mantissa_exp2(sign: bool, mantissa: u64, e2: i32, sig_digits: usize) -> String {
    let mut num = BigUint::from_u64(mantissa);
    let mut den = BigUint::from_u64(1);
    if e2 >= 0 {
        num.shl_assign(e2 as usize);
    } else {
        den.shl_assign((-e2) as usize);
    }

    // Approximate base-10 exponent: log10(2) ≈ 0.30102999566 ≈ 19728 / 65536.
    let bit_diff = num.bit_len() as i64 - den.bit_len() as i64;
    let mut e10 = ((bit_diff * 19728) >> 16) as i32;

    if e10 > 0 {
        den.mul_pow10_assign(e10 as usize);
    } else if e10 < 0 {
        num.mul_pow10_assign((-e10) as usize);
    }

    // Normalize so that den <= num < 10 * den.
    let mut ten_den = den.clone();
    ten_den.mul_u32_assign(10);
    while num.cmp_mag(&ten_den) != Ordering::Less {
        den = ten_den;
        ten_den = den.clone();
        ten_den.mul_u32_assign(10);
        e10 += 1;
    }
    while num.cmp_mag(&den) == Ordering::Less {
        num.mul_u32_assign(10);
        e10 -= 1;
    }

    // Extract sig_digits + 1 digits for rounding.
    let mut digits = Vec::with_capacity(sig_digits + 1);
    for _ in 0..=sig_digits {
        let d = num.div_rem_digit(&den);
        digits.push(d);
        num.mul_u32_assign(10);
    }

    // Round half-up using the guard digit.
    let round_up = digits[sig_digits] >= 5;
    digits.truncate(sig_digits);
    if round_up {
        let mut carry = 1u8;
        for d in digits.iter_mut().rev() {
            let v = *d + carry;
            if v >= 10 {
                *d = 0;
                carry = 1;
            } else {
                *d = v;
                carry = 0;
                break;
            }
        }
        if carry != 0 {
            digits.insert(0, 1);
            digits.truncate(sig_digits);
            e10 += 1;
        }
    }

    // Strip trailing zeros (keep at least 1 digit).
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }

    let mut out = String::new();
    if sign {
        out.push('-');
    }

    if (-4..=6).contains(&e10) {
        if e10 >= 0 {
            let int_len = (e10 as usize) + 1;
            if int_len >= digits.len() {
                for &d in &digits {
                    out.push((b'0' + d) as char);
                }
                for _ in 0..(int_len - digits.len()) {
                    out.push('0');
                }
                out.push_str(".0");
            } else {
                for &d in &digits[..int_len] {
                    out.push((b'0' + d) as char);
                }
                out.push('.');
                for &d in &digits[int_len..] {
                    out.push((b'0' + d) as char);
                }
            }
        } else {
            out.push_str("0.");
            for _ in 0..((-e10 - 1) as usize) {
                out.push('0');
            }
            for &d in &digits {
                out.push((b'0' + d) as char);
            }
        }
    } else {
        out.push((b'0' + digits[0]) as char);
        if digits.len() > 1 {
            out.push('.');
            for &d in &digits[1..] {
                out.push((b'0' + d) as char);
            }
        }
        if e10 >= 0 {
            out.push_str(&format!("e+{e10}"));
        } else {
            out.push_str(&format!("e{e10}"));
        }
    }
    out
}

/// Decodes IEEE-754 single-precision (`f32`) raw bits to a concise decimal string.
pub fn format_f32_bits(bits: u32) -> String {
    let sign = (bits >> 31) != 0;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let frac = bits & 0x7F_FFFF;

    if exp == 0xFF {
        return if frac != 0 {
            String::from("NaN")
        } else if sign {
            String::from("-Inf")
        } else {
            String::from("+Inf")
        };
    }
    if exp == 0 && frac == 0 {
        return String::from(if sign { "-0.0" } else { "0.0" });
    }
    let (mantissa, e2) = if exp == 0 {
        (frac as u64, -149)
    } else {
        ((1u64 << 23) | (frac as u64), exp - 127 - 23)
    };
    format_mantissa_exp2(sign, mantissa, e2, 7)
}

/// Decodes IEEE-754 double-precision (`f64`) raw bits to a concise decimal string.
pub fn format_f64_bits(bits: u64) -> String {
    let sign = (bits >> 63) != 0;
    let exp = ((bits >> 52) & 0x7FF) as i32;
    let frac = bits & 0x000F_FFFF_FFFF_FFFF;

    if exp == 0x7FF {
        return if frac != 0 {
            String::from("NaN")
        } else if sign {
            String::from("-Inf")
        } else {
            String::from("+Inf")
        };
    }
    if exp == 0 && frac == 0 {
        return String::from(if sign { "-0.0" } else { "0.0" });
    }
    let (mantissa, e2) = if exp == 0 {
        (frac, -1074)
    } else {
        ((1u64 << 52) | frac, exp - 1023 - 52)
    };
    format_mantissa_exp2(sign, mantissa, e2, 10)
}
