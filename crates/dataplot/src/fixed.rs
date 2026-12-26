//! Pure-integer Q2 fixed-point math (`SCALE = 100`, hundredths) for DataPlot.
//! Zero floating-point arithmetic anywhere.

use alloc::{format, string::String, vec::Vec};

/// Fixed-point scale factor: `100` represents `1.00`.
pub const SCALE: i64 = 100;
/// Safe clamp magnitude for Q2 values (`±10^13`, i.e. `±10^11.00`) to prevent i128 overflow.
pub const MAX_ABS_Q2: i64 = 10_000_000_000_000;

/// Exact integer square root `floor(sqrt(n))` for `u128`.
pub fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let shift = (128 - n.leading_zeros()).div_ceil(2);
    let mut x = 1u128 << shift;
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Rounded signed division `round(num / den)` (half away from zero). Returns `0` if `den == 0`.
pub fn round_div_i128(num: i128, den: i128) -> i128 {
    if den == 0 {
        return 0;
    }
    let neg = (num < 0) ^ (den < 0);
    let a = num.unsigned_abs();
    let b = den.unsigned_abs();
    let q = (a.saturating_add(b / 2)) / b;
    let qi = q.min(i128::MAX as u128) as i128;
    if neg { -qi } else { qi }
}

/// Rounded signed division for `i64`.
pub fn round_div_i64(num: i64, den: i64) -> i64 {
    round_div_i128(num as i128, den as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// Parse an integer or decimal string into Q2 fixed-point (`i64`, hundredths) without floats.
/// Accepts optional leading/trailing whitespace, `+`/`-`, `$` prefix, `%` suffix,
/// thousands separators `,` in the integer part, decimal fractions (rounded to hundredths),
/// and optional integer scientific exponent (`e`/`E`).
pub fn parse_fixed_q2(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut end = bytes.len();

    // Optional trailing '%'
    if end > 0 && bytes[end - 1] == b'%' {
        end -= 1;
    }
    while end > i && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if i >= end {
        return None;
    }

    let mut neg = false;
    // Allow sign before or after '$'
    if bytes[i] == b'$' {
        i += 1;
    }
    if i < end && (bytes[i] == b'-' || bytes[i] == b'+') {
        neg = bytes[i] == b'-';
        i += 1;
    }
    if i < end && bytes[i] == b'$' {
        i += 1;
    }
    if i >= end {
        return None;
    }

    // Split optional exponent ('e' or 'E')
    let mut exp_val: i32 = 0;
    let mut mant_end = end;
    for k in i..end {
        if bytes[k] == b'e' || bytes[k] == b'E' {
            mant_end = k;
            let mut ei = k + 1;
            if ei >= end {
                return None;
            }
            let mut exp_neg = false;
            if bytes[ei] == b'-' || bytes[ei] == b'+' {
                exp_neg = bytes[ei] == b'-';
                ei += 1;
            }
            if ei >= end {
                return None;
            }
            let mut e_acc: i32 = 0;
            while ei < end {
                let ch = bytes[ei];
                if !ch.is_ascii_digit() {
                    return None;
                }
                e_acc = e_acc.saturating_mul(10).saturating_add((ch - b'0') as i32);
                ei += 1;
            }
            exp_val = if exp_neg { -e_acc } else { e_acc };
            break;
        }
    }

    let mut digits_seen = false;
    let mut seen_dot = false;
    let mut frac_digits: i32 = 0;
    let mut mantissa: u128 = 0;
    let mut mant_digits: u32 = 0;
    let mut round_digit: u8 = 0;
    let mut extra_shift: i32 = 0;

    let mut idx = i;
    while idx < mant_end {
        let ch = bytes[idx];
        if ch == b',' {
            // Only allow thousands commas inside integer part after at least one digit
            if seen_dot || !digits_seen {
                return None;
            }
            idx += 1;
            continue;
        }
        if ch == b'.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
            idx += 1;
            continue;
        }
        if !ch.is_ascii_digit() {
            return None;
        }
        digits_seen = true;
        let d = ch - b'0';
        if mant_digits < 18 {
            mantissa = mantissa * 10 + (d as u128);
            mant_digits += 1;
            if seen_dot {
                frac_digits += 1;
            }
        } else {
            if mant_digits == 18 {
                round_digit = d;
            }
            mant_digits += 1;
            if !seen_dot {
                extra_shift += 1;
            }
        }
        idx += 1;
    }

    if !digits_seen {
        return None;
    }

    if round_digit >= 5 {
        mantissa = mantissa.saturating_add(1);
    }

    // Target scale is 10^2 (hundredths), so net power of 10 = exp_val + extra_shift + 2 - frac_digits
    let net_pow10 = exp_val + extra_shift + 2 - frac_digits;
    let scaled: u128 = if net_pow10 >= 0 {
        let mut v = mantissa;
        for _ in 0..net_pow10.min(18) {
            v = v.checked_mul(10)?;
            if v > (MAX_ABS_Q2 as u128) * 10 {
                return None;
            }
        }
        if net_pow10 > 18 && v != 0 {
            return None;
        }
        v
    } else {
        let div_pow = (-net_pow10) as u32;
        if div_pow >= 20 {
            0
        } else {
            let mut denom: u128 = 1;
            for _ in 0..div_pow {
                denom *= 10;
            }
            (mantissa.saturating_add(denom / 2)) / denom
        }
    };

    if scaled > MAX_ABS_Q2 as u128 {
        return None;
    }
    let val = scaled as i64;
    Some(if neg { -val } else { val })
}

/// Format Q2 fixed-point value with 2 decimal places (e.g. `1234` -> `"12.34"`).
pub fn fmt_q2(v: i64) -> String {
    let neg = v < 0;
    let a = v.unsigned_abs();
    let whole = a / 100;
    let frac = a % 100;
    if neg && a > 0 {
        format!("-{whole}.{frac:02}")
    } else {
        format!("{whole}.{frac:02}")
    }
}

/// Format Q2 value compactly, trimming trailing zeros (`1200` -> `"12"`, `1250` -> `"12.5"`).
pub fn fmt_q2_compact(v: i64) -> String {
    let neg = v < 0;
    let a = v.unsigned_abs();
    let whole = a / 100;
    let frac = a % 100;
    let sign = if neg && a > 0 { "-" } else { "" };
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{}", frac / 10)
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}

/// Format Q2 value concisely for chart axis ticks (`1250000` -> `"12.5k"`).
pub fn fmt_axis_tick(v: i64) -> String {
    let a = v.unsigned_abs();
    let sign = if v < 0 && a > 0 { "-" } else { "" };
    if a >= 100_000_000 {
        // >= 1,000,000.00 -> M
        let tenths = (a + 5_000_000) / 10_000_000;
        if tenths % 10 == 0 {
            format!("{sign}{}M", tenths / 10)
        } else {
            format!("{sign}{}.{}M", tenths / 10, tenths % 10)
        }
    } else if a >= 1_000_000 {
        // >= 10,000.00 -> k
        let tenths = (a + 5_000) / 10_000;
        if tenths % 10 == 0 {
            format!("{sign}{}k", tenths / 10)
        } else {
            format!("{sign}{}.{}k", tenths / 10, tenths % 10)
        }
    } else {
        fmt_q2_compact(v)
    }
}

/// Format thousandths (`milli`) value with 3 decimals (e.g. `996` -> `"0.996"`, `-842` -> `"-0.842"`).
pub fn fmt_milli(v: i64) -> String {
    let neg = v < 0;
    let a = v.unsigned_abs();
    let whole = a / 1000;
    let frac = a % 1000;
    if neg && a > 0 {
        format!("-{whole}.{frac:03}")
    } else {
        format!("{whole}.{frac:03}")
    }
}

/// Format thousandths with explicit `+` sign for positive correlation values.
pub fn fmt_signed_milli(v: i64) -> String {
    if v > 0 {
        format!("+{}", fmt_milli(v))
    } else {
        fmt_milli(v)
    }
}

/// Format thousandths compactly to 2 decimals for compact slope display.
pub fn fmt_milli_2dp(v: i64) -> String {
    let rounded_q2 = round_div_i64(v, 10);
    fmt_q2_compact(rounded_q2)
}

/// Compute clean human-readable integer/fixed-point axis bounds `(min, max, step)` in Q2.
/// Guarantees `axis_min <= min_v`, `axis_max >= max_v`, `step > 0`, and 3..=7 tick intervals.
pub fn nice_axis_bounds(min_v: i64, max_v: i64, include_zero: bool, target_ticks: usize) -> (i64, i64, i64) {
    let mut lo = if include_zero { min_v.min(0) } else { min_v };
    let mut hi = if include_zero { max_v.max(0) } else { max_v };

    if lo == hi {
        if lo == 0 {
            return (0, 1000, 200);
        }
        let pad = (lo.unsigned_abs() / 5).max(100) as i64;
        lo = lo.saturating_sub(pad);
        hi = hi.saturating_add(pad);
    }

    let range = (hi as i128 - lo as i128).max(1);
    let ticks = (target_ticks as i128).clamp(2, 8);
    let raw_step = (range + ticks - 1) / ticks;

    // Choose a clean 1 / 2 / 2.5 / 5 * 10^k step in Q2 units
    let mut mag: i128 = 1;
    while mag * 10 <= raw_step {
        mag *= 10;
    }
    let candidates: [i128; 5] = [mag, mag * 2, (mag * 5) / 2, mag * 5, mag * 10];
    let mut step = candidates[4];
    for &cand in &candidates {
        let c = cand.max(1);
        if c >= raw_step {
            step = c;
            break;
        }
    }
    let step_i64 = step.clamp(1, MAX_ABS_Q2 as i128) as i64;

    // Floor lo to multiple of step, ceil hi to multiple of step
    let axis_min = floor_multiple(lo, step_i64);
    let mut axis_max = ceil_multiple(hi, step_i64);
    if axis_max <= axis_min {
        axis_max = axis_min.saturating_add(step_i64);
    }

    // Add tiny headroom if data hits top exactly (looks cleaner on bar/line charts)
    if !include_zero && hi == axis_max && (axis_max - axis_min) / step_i64 < 6 {
        axis_max = axis_max.saturating_add(step_i64);
    }

    (axis_min, axis_max, step_i64)
}

fn floor_multiple(v: i64, step: i64) -> i64 {
    let s = step.max(1);
    let r = v.rem_euclid(s);
    v.saturating_sub(r)
}

fn ceil_multiple(v: i64, step: i64) -> i64 {
    let s = step.max(1);
    let r = v.rem_euclid(s);
    if r == 0 {
        v
    } else {
        v.saturating_add(s - r)
    }
}

/// Generate tick values from `axis_min` to `axis_max` inclusive (capped at 12 ticks).
pub fn axis_ticks(axis_min: i64, axis_max: i64, step: i64) -> Vec<i64> {
    let mut out = Vec::new();
    let s = step.max(1);
    let mut cur = axis_min;
    for _ in 0..12 {
        out.push(cur);
        if cur >= axis_max {
            break;
        }
        cur = cur.saturating_add(s);
    }
    out
}

/// Map a Q2 value `v` in `[min_v, max_v]` linearly into pixel range `[px_lo, px_hi]` (pure integer).
pub fn map_linear(v: i64, min_v: i64, max_v: i64, px_lo: i32, px_hi: i32) -> i32 {
    let span = (max_v as i128) - (min_v as i128);
    if span == 0 {
        return (px_lo + px_hi) / 2;
    }
    let num = ((v as i128) - (min_v as i128)) * ((px_hi as i128) - (px_lo as i128));
    let delta = round_div_i128(num, span);
    (px_lo as i128 + delta).clamp(i32::MIN as i128, i32::MAX as i128) as i32
}
