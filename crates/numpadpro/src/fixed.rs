//! Pure integer Q4 (`SCALE = 10_000`) `i128` fixed-point arithmetic & trigonometry.
//! Zero floating-point operations anywhere (`#![deny(clippy::float_arithmetic)]`).

use alloc::string::String;

/// Fixed-point decimal scale: 4 fractional decimal digits (`1.0000 == 10_000`).
pub const SCALE: i128 = 10_000;
pub const HALF_SCALE: i128 = 5_000;

/// Exact Q4 constants.
pub const PI_Q4: i128 = 31_416; // 3.1416
pub const E_Q4: i128 = 27_183; // 2.7183

/// Pure integer `sin(deg) * 10_000` lookup table for `0..=90` degrees.
const SIN_DEG_Q4: [i32; 91] = [
    0, 175, 349, 523, 698, 872, 1045, 1219, 1392, 1564, 1736, 1908, 2079, 2250, 2419, 2588, 2756,
    2924, 3090, 3256, 3420, 3584, 3746, 3907, 4067, 4226, 4384, 4540, 4695, 4848, 5000, 5150, 5299,
    5446, 5592, 5736, 5878, 6018, 6157, 6293, 6428, 6561, 6691, 6820, 6947, 7071, 7193, 7314, 7431,
    7547, 7660, 7771, 7880, 7986, 8090, 8192, 8290, 8387, 8480, 8572, 8660, 8746, 8829, 8910, 8988,
    9063, 9135, 9205, 9272, 9336, 9397, 9455, 9511, 9563, 9613, 9659, 9703, 9744, 9781, 9816, 9848,
    9877, 9903, 9925, 9945, 9962, 9976, 9986, 9994, 9998, 10000,
];

/// Compute `round(val * num / den)` (half away from zero) safely in `i128`.
/// Reduces `num/den` by GCD when needed to avoid intermediate overflow.
pub fn mul_div_round(val: i128, num: i128, den: i128) -> Option<i128> {
    if den == 0 {
        return None;
    }
    if val == 0 || num == 0 {
        return Some(0);
    }
    let neg = (val < 0) ^ (num < 0) ^ (den < 0);
    let mut av = val.unsigned_abs();
    let mut an = num.unsigned_abs();
    let mut ad = den.unsigned_abs();

    let g1 = gcd_u128(an, ad);
    an /= g1;
    ad /= g1;
    let g2 = gcd_u128(av, ad);
    av /= g2;
    ad /= g2;

    let prod = av.checked_mul(an)?;
    let half = ad / 2;
    let q = prod.checked_add(half)? / ad;
    let qi = i128::try_from(q).ok()?;
    Some(if neg { qi.checked_neg()? } else { qi })
}

#[inline]
pub fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

#[inline]
pub fn q4_from_int(n: i128) -> Option<i128> {
    n.checked_mul(SCALE)
}

#[inline]
pub fn q4_mul(a: i128, b: i128) -> Option<i128> {
    mul_div_round(a, b, SCALE)
}

#[inline]
pub fn q4_div(a: i128, b: i128) -> Option<i128> {
    mul_div_round(a, SCALE, b)
}

/// Remainder `a % b` in Q4.
#[inline]
pub fn q4_rem(a: i128, b: i128) -> Option<i128> {
    if b == 0 {
        return None;
    }
    Some(a % b)
}

/// Pure integer Newton-Raphson square root returning `round(sqrt(x))` for Q4 `x >= 0`.
pub fn q4_sqrt(x: i128) -> Option<i128> {
    if x < 0 {
        return None;
    }
    if x == 0 {
        return Some(0);
    }
    // We want floor(sqrt(x * SCALE) + 0.5).
    // Compute isqrt(x * SCALE * 4), then (r + 1) / 2 gives exact nearest-integer rounding!
    let scaled = (x as u128).checked_mul((SCALE as u128) * 4)?;
    let r = isqrt_u128(scaled);
    let rounded = (r + 1) / 2;
    i128::try_from(rounded).ok()
}

pub fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let shift = (128 - n.leading_zeros()).div_ceil(2);
    let mut x = 1u128 << shift;
    loop {
        let nx = (x + n / x) / 2;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

/// Pure integer Q4 exponentiation: supports any integer exponent (`-32..=64`),
/// half-integer exponents (`0.5`, `1.5`, `-0.5`, etc.) via `q4_sqrt`, and quarter-integer
/// exponents (`0.25`, `0.75`) via nested `q4_sqrt`.
pub fn q4_pow(base: i128, exp_q4: i128) -> Option<i128> {
    if exp_q4 == 0 {
        return Some(SCALE);
    }
    let neg_exp = exp_q4 < 0;
    let abs_exp = exp_q4.unsigned_abs();
    let whole = abs_exp / (SCALE as u128);
    let frac = abs_exp % (SCALE as u128);

    if whole > 64 {
        return None;
    }

    // Integer part by squaring (guard zero^0 / zero^-n)
    if base == 0 {
        return if neg_exp { None } else { Some(0) };
    }

    let mut acc: i128 = SCALE;
    let mut b = base;
    let mut e = whole;
    while e > 0 {
        if (e & 1) != 0 {
            acc = q4_mul(acc, b)?;
        }
        e >>= 1;
        if e > 0 {
            b = q4_mul(b, b)?;
        }
    }

    // Exact fractional power support for .5, .25, .75
    if frac != 0 {
        if base < 0 {
            return None;
        }
        match frac {
            5_000 => {
                let s = q4_sqrt(base)?;
                acc = q4_mul(acc, s)?;
            }
            2_500 => {
                let s = q4_sqrt(q4_sqrt(base)?)?;
                acc = q4_mul(acc, s)?;
            }
            7_500 => {
                let s1 = q4_sqrt(base)?;
                let s2 = q4_sqrt(s1)?;
                acc = q4_mul(acc, q4_mul(s1, s2)?)?;
            }
            _ => return None,
        }
    }

    if neg_exp {
        q4_div(SCALE, acc)
    } else {
        Some(acc)
    }
}

/// Pure integer `sin(deg_q4)` in Q4 (`-10_000..=10_000`) with linear interpolation.
pub fn q4_sin_deg(deg_q4: i128) -> i128 {
    let full = 360 * SCALE;
    let mut m = deg_q4 % full;
    if m < 0 {
        m += full;
    }
    let (sign, q_deg) = if m <= 90 * SCALE {
        (1i128, m)
    } else if m <= 180 * SCALE {
        (1i128, 180 * SCALE - m)
    } else if m <= 270 * SCALE {
        (-1i128, m - 180 * SCALE)
    } else {
        (-1i128, 360 * SCALE - m)
    };
    let idx = (q_deg / SCALE) as usize;
    let frac = q_deg % SCALE;
    let v0 = SIN_DEG_Q4[idx.min(90)] as i128;
    let v1 = SIN_DEG_Q4[(idx + 1).min(90)] as i128;
    let interp = v0 + ((v1 - v0) * frac + HALF_SCALE) / SCALE;
    sign * interp
}

/// Pure integer `cos(deg_q4)` in Q4 (`-10_000..=10_000`).
pub fn q4_cos_deg(deg_q4: i128) -> i128 {
    q4_sin_deg(deg_q4 + 90 * SCALE)
}

/// Pure integer `tan(deg_q4)` in Q4.
pub fn q4_tan_deg(deg_q4: i128) -> Option<i128> {
    let c = q4_cos_deg(deg_q4);
    if c == 0 {
        return None;
    }
    q4_div(q4_sin_deg(deg_q4), c)
}

pub fn q4_round(v: i128) -> i128 {
    let rem = v % SCALE;
    let base = v - rem;
    if rem >= HALF_SCALE {
        base + SCALE
    } else if rem <= -HALF_SCALE {
        base - SCALE
    } else {
        base
    }
}

pub fn q4_floor(v: i128) -> i128 {
    let rem = v % SCALE;
    if rem < 0 {
        v - rem - SCALE
    } else {
        v - rem
    }
}

pub fn q4_ceil(v: i128) -> i128 {
    let rem = v % SCALE;
    if rem > 0 {
        v - rem + SCALE
    } else {
        v - rem
    }
}

/// Parse an unsigned decimal string (digits, optional commas/underscores, optional `.frac`)
/// into Q4 `i128`, rounding the 5th fractional digit half-up.
pub fn parse_decimal_q4(s: &str) -> Option<i128> {
    let mut seen_digit = false;
    let mut seen_dot = false;
    let mut int_part: i128 = 0;
    let mut frac_part: i128 = 0;
    let mut frac_digits: u32 = 0;
    let mut round_up = false;

    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                seen_digit = true;
                let d = (b - b'0') as i128;
                if !seen_dot {
                    int_part = int_part.checked_mul(10)?.checked_add(d)?;
                } else if frac_digits < 4 {
                    frac_part = frac_part * 10 + d;
                    frac_digits += 1;
                } else if frac_digits == 4 {
                    if d >= 5 {
                        round_up = true;
                    }
                    frac_digits += 1;
                }
            }
            b'.' => {
                if seen_dot {
                    return None;
                }
                seen_dot = true;
            }
            b',' | b'_' => {}
            _ => return None,
        }
    }
    if !seen_digit {
        return None;
    }
    while frac_digits < 4 {
        frac_part *= 10;
        frac_digits += 1;
    }
    let mut total = int_part.checked_mul(SCALE)?.checked_add(frac_part)?;
    if round_up {
        total = total.checked_add(1)?;
    }
    Some(total)
}

/// Format an unsigned integer with ASCII comma thousands separators.
pub fn format_u128_commas(n: u128) -> String {
    if n == 0 {
        return String::from("0");
    }
    let mut rev = [0u8; 64];
    let mut len = 0usize;
    let mut x = n;
    let mut grp = 0usize;
    while x > 0 {
        if grp == 3 {
            rev[len] = b',';
            len += 1;
            grp = 0;
        }
        rev[len] = b'0' + (x % 10) as u8;
        len += 1;
        x /= 10;
        grp += 1;
    }
    let mut out = String::with_capacity(len);
    for i in (0..len).rev() {
        out.push(rev[i] as char);
    }
    out
}

/// Format a Q4 `i128` value cleanly with commas, trimming trailing fractional zeros.
/// `max_decimals` is clamped to `0..=4`. If `min_decimals > 0` and fractional part is nonzero,
/// pads to at least `min_decimals` (useful for USD `$12.50`).
pub fn format_q4(val: i128, max_decimals: u8, min_decimals_if_frac: u8) -> String {
    let max_d = max_decimals.min(4);
    let rounded = match max_d {
        0 => q4_round(val),
        1 => {
            let step = 1_000;
            let neg = val < 0;
            let a = (val.unsigned_abs() + (step as u128) / 2) / (step as u128) * (step as u128);
            let ai = a as i128;
            if neg { -ai } else { ai }
        }
        2 => {
            let step = 100;
            let neg = val < 0;
            let a = (val.unsigned_abs() + (step as u128) / 2) / (step as u128) * (step as u128);
            let ai = a as i128;
            if neg { -ai } else { ai }
        }
        3 => {
            let step = 10;
            let neg = val < 0;
            let a = (val.unsigned_abs() + (step as u128) / 2) / (step as u128) * (step as u128);
            let ai = a as i128;
            if neg { -ai } else { ai }
        }
        _ => val,
    };

    let neg = rounded < 0;
    let abs = rounded.unsigned_abs();
    let int_part = abs / (SCALE as u128);
    let frac_part = (abs % (SCALE as u128)) as u32;

    let mut out = String::new();
    if neg && abs > 0 {
        out.push('-');
    }
    out.push_str(&format_u128_commas(int_part));

    if frac_part > 0 && max_d > 0 {
        let d = [
            b'0' + ((frac_part / 1000) % 10) as u8,
            b'0' + ((frac_part / 100) % 10) as u8,
            b'0' + ((frac_part / 10) % 10) as u8,
            b'0' + (frac_part % 10) as u8,
        ];
        let mut end = max_d as usize;
        let min_d = (min_decimals_if_frac.min(max_d)) as usize;
        while end > min_d && d[end - 1] == b'0' {
            end -= 1;
        }
        if end > 0 {
            out.push('.');
            for &ch in &d[..end] {
                out.push(ch as char);
            }
        }
    }
    out
}
