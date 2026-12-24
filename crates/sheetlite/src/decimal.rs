//! Exact zero-float fixed-point decimal arithmetic (`i128` scaled by 10^6).
//! Deterministic and safe across both host tests and `x86_64-unknown-none`.

use alloc::string::String;

/// Fixed-point decimal scale: 6 fractional digits.
pub const SCALE: i128 = 1_000_000;
pub const SCALE_DIGITS: usize = 6;

/// Exact fixed-point decimal number storing `value * 1_000_000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Dec(pub i128);

/// Parsed numeric literal along with detected display hint (`$`, `%`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedNum {
    pub value: Dec,
    pub hinted_currency: bool,
    pub hinted_percent: bool,
}

impl Dec {
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(SCALE);
    pub const HUNDRED: Self = Self(100 * SCALE);

    #[inline]
    pub const fn from_int(n: i64) -> Self {
        Self((n as i128) * SCALE)
    }

    #[inline]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn is_neg(self) -> bool {
        self.0 < 0
    }

    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        self.0.checked_add(rhs.0).map(Self)
    }

    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.0.checked_sub(rhs.0).map(Self)
    }

    pub fn checked_neg(self) -> Option<Self> {
        self.0.checked_neg().map(Self)
    }

    pub fn checked_abs(self) -> Option<Self> {
        self.0.checked_abs().map(Self)
    }

    /// Exact scaled multiplication with half-away-from-zero rounding and split overflow avoidance.
    pub fn checked_mul(self, rhs: Self) -> Option<Self> {
        if self.0 == 0 || rhs.0 == 0 {
            return Some(Self::ZERO);
        }
        let neg = (self.0 < 0) ^ (rhs.0 < 0);
        let a = self.0.unsigned_abs();
        let b = rhs.0.unsigned_abs();
        let s = SCALE as u128;

        let a_hi = a / s;
        let a_lo = a % s;
        let b_hi = b / s;
        let b_lo = b % s;

        // Result = (a_hi * b_hi) * s + a_hi * b_lo + a_lo * b_hi + round((a_lo * b_lo) / s)
        let term1 = a_hi.checked_mul(b_hi)?.checked_mul(s)?;
        let term2 = a_hi.checked_mul(b_lo)?;
        let term3 = a_lo.checked_mul(b_hi)?;
        let lo_prod = a_lo * b_lo; // < 10^12, never overflows u128
        let term4 = (lo_prod + s / 2) / s;

        let mag = term1
            .checked_add(term2)?
            .checked_add(term3)?
            .checked_add(term4)?;

        if mag > i128::MAX as u128 {
            return None;
        }
        let signed = if neg {
            (mag as i128).checked_neg()?
        } else {
            mag as i128
        };
        Some(Self(signed))
    }

    /// Exact scaled division with half-away-from-zero rounding. Returns `None` on zero or overflow.
    pub fn checked_div(self, rhs: Self) -> Option<Self> {
        if rhs.0 == 0 {
            return None;
        }
        if self.0 == 0 {
            return Some(Self::ZERO);
        }
        let neg = (self.0 < 0) ^ (rhs.0 < 0);
        let a = self.0.unsigned_abs();
        let b = rhs.0.unsigned_abs();
        let s = SCALE as u128;

        let q = a / b;
        let rem = a % b;
        // Compute (rem * s + b / 2) / b carefully; rem < b.
        let frac = if let Some(num) = rem.checked_mul(s) {
            if let Some(rounded) = num.checked_add(b / 2) {
                rounded / b
            } else {
                // Fallback when num is close to u128::MAX
                (num / b) + if (num % b) >= b.div_ceil(2) { 1 } else { 0 }
            }
        } else {
            // Very large divisor: scale down both sides safely.
            let shift = 1_000u128;
            let b_scaled = (b / shift).max(1);
            let rem_scaled = rem / shift;
            (rem_scaled.saturating_mul(s) + b_scaled / 2) / b_scaled
        };

        let mag = q.checked_mul(s)?.checked_add(frac)?;
        if mag > i128::MAX as u128 {
            return None;
        }
        let signed = if neg {
            (mag as i128).checked_neg()?
        } else {
            mag as i128
        };
        Some(Self(signed))
    }

    /// Round to `digits` decimal places (`-6..=6`, half away from zero).
    pub fn round(self, digits: i32) -> Self {
        let clamped = digits.clamp(-6, 6);
        let unit: u128 = match clamped {
            6 => 1,
            5 => 10,
            4 => 100,
            3 => 1_000,
            2 => 10_000,
            1 => 100_000,
            0 => 1_000_000,
            -1 => 10_000_000,
            -2 => 100_000_000,
            -3 => 1_000_000_000,
            -4 => 10_000_000_000,
            -5 => 100_000_000_000,
            _ => 1_000_000_000_000,
        };
        let neg = self.0 < 0;
        let mag = self.0.unsigned_abs();
        let half = unit / 2;
        let rounded = (mag.saturating_add(half) / unit).saturating_mul(unit);
        let capped = rounded.min(i128::MAX as u128) as i128;
        Self(if neg { -capped } else { capped })
    }

    /// Parse a user-entered numeric string (optional sign, `$`, commas, decimal point, trailing `%`).
    pub fn parse_rich(input: &str) -> Option<ParsedNum> {
        let mut s = input.trim();
        if s.is_empty() {
            return None;
        }

        let mut neg = false;
        let mut hinted_currency = false;
        let mut hinted_percent = false;

        if let Some(rest) = s.strip_prefix('-') {
            neg = true;
            s = rest.trim_start();
        } else if let Some(rest) = s.strip_prefix('+') {
            s = rest.trim_start();
        }

        if let Some(rest) = s.strip_prefix('$') {
            hinted_currency = true;
            s = rest.trim_start();
            if !neg {
                if let Some(r2) = s.strip_prefix('-') {
                    neg = true;
                    s = r2.trim_start();
                }
            }
        }

        if let Some(rest) = s.strip_suffix('%') {
            hinted_percent = true;
            s = rest.trim_end();
        }

        if s.is_empty() {
            return None;
        }

        let mut int_part: u128 = 0;
        let mut frac_part: u128 = 0;
        let mut frac_digits: usize = 0;
        let mut round_up = false;
        let mut seen_dot = false;
        let mut seen_digit = false;

        for b in s.bytes() {
            match b {
                b'0'..=b'9' => {
                    seen_digit = true;
                    let d = (b - b'0') as u128;
                    if !seen_dot {
                        int_part = int_part.checked_mul(10)?.checked_add(d)?;
                    } else if frac_digits < SCALE_DIGITS {
                        frac_part = frac_part * 10 + d;
                        frac_digits += 1;
                    } else if frac_digits == SCALE_DIGITS {
                        if d >= 5 {
                            round_up = true;
                        }
                        frac_digits += 1;
                    }
                }
                b',' if !seen_dot && seen_digit => {
                    // Allow thousands separator commas in integer part.
                }
                b'.' if !seen_dot => {
                    seen_dot = true;
                }
                _ => return None,
            }
        }

        if !seen_digit {
            return None;
        }

        while frac_digits < SCALE_DIGITS {
            frac_part *= 10;
            frac_digits += 1;
        }
        if round_up {
            frac_part += 1;
            if frac_part >= SCALE as u128 {
                frac_part -= SCALE as u128;
                int_part = int_part.checked_add(1)?;
            }
        }

        let mag = int_part.checked_mul(SCALE as u128)?.checked_add(frac_part)?;
        if mag > i128::MAX as u128 {
            return None;
        }
        let raw = if neg {
            (mag as i128).checked_neg()?
        } else {
            mag as i128
        };
        let mut value = Self(raw);
        if hinted_percent {
            value = value.checked_div(Self::HUNDRED)?;
        }
        Some(ParsedNum {
            value,
            hinted_currency,
            hinted_percent,
        })
    }

    pub fn parse(input: &str) -> Option<Self> {
        Self::parse_rich(input).map(|p| p.value)
    }

    /// Format with general/auto precision (trims trailing decimal zeros, no commas for clean CSV/general).
    pub fn format_general(self) -> String {
        format_scaled(self.0, None, false, "")
    }

    /// Format with thousands separators and trimmed decimals (clean display in Auto mode).
    pub fn format_auto(self) -> String {
        // Round tiny 6th-digit noise to 4 decimals if non-exact; trim trailing zeros.
        format_scaled(self.0, None, true, "")
    }

    /// Format as currency (`$1,250.00` or `-$420.00`).
    pub fn format_currency(self) -> String {
        format_scaled(self.0, Some(2), true, "$")
    }

    /// Format as percentage (`18.5%`).
    pub fn format_percent(self) -> String {
        let pct = self.checked_mul(Self::HUNDRED).unwrap_or(self);
        let mut s = format_scaled(pct.0, Some(1), false, "");
        s.push('%');
        s
    }

    /// Format with fixed 2 decimal places and thousands separators (`1,250.00`).
    pub fn format_fixed2(self) -> String {
        format_scaled(self.0, Some(2), true, "")
    }

    /// Format currency concisely for narrow KPI tiles (`$64,280` when >= 1000, else `$420.50`).
    pub fn format_currency_kpi(self) -> String {
        let abs = Self(self.0.saturating_abs());
        if abs >= Self::from_int(1000) {
            format_scaled(self.0, Some(0), true, "$")
        } else {
            format_scaled(self.0, Some(2), true, "$")
        }
    }

    /// Format compactly for narrow bars or inspector charts (`$15.8k`, `$9.5k`, `140`).
    pub fn format_compact(self, currency: bool) -> String {
        let neg = self.0 < 0;
        let abs = Self(self.0.saturating_abs());
        let prefix = if currency { "$" } else { "" };
        let million = Dec::from_int(1_000_000);
        let thousand = Dec::from_int(1_000);
        let mut out = String::new();
        if neg {
            out.push('-');
        }
        out.push_str(prefix);
        if abs >= million {
            let v = abs.checked_div(million).unwrap_or(Dec::ZERO);
            out.push_str(&format_scaled(v.0, Some(1), false, ""));
            out.push('M');
        } else if abs >= thousand {
            let v = abs.checked_div(thousand).unwrap_or(Dec::ZERO);
            out.push_str(&format_scaled(v.0, Some(1), false, ""));
            out.push('k');
        } else {
            out.push_str(&format_scaled(abs.0, None, false, ""));
        }
        out
    }

    /// Convert to integer (truncated toward zero), clamped to i64.
    pub fn to_i64_trunc(self) -> i64 {
        (self.0 / SCALE).clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }
}

fn format_scaled(raw: i128, fixed_decimals: Option<usize>, commas: bool, prefix: &str) -> String {
    let neg = raw < 0;
    let mut mag = raw.unsigned_abs();
    let s = SCALE as u128;

    let decimals = match fixed_decimals {
        Some(d) => d.min(SCALE_DIGITS),
        None => SCALE_DIGITS,
    };

    if fixed_decimals.is_some() && decimals < SCALE_DIGITS {
        let pow = 10u128.pow((SCALE_DIGITS - decimals) as u32);
        mag = ((mag + pow / 2) / pow) * pow;
    }

    let int_part = mag / s;
    let frac_part = mag % s;

    let mut int_digits = String::new();
    if int_part == 0 {
        int_digits.push('0');
    } else {
        let mut tmp = int_part;
        let mut rev = [0u8; 40];
        let mut len = 0usize;
        while tmp > 0 && len < rev.len() {
            rev[len] = b'0' + (tmp % 10) as u8;
            tmp /= 10;
            len += 1;
        }
        for i in 0..len {
            let rev_idx = len - 1 - i;
            if commas && i > 0 && (len - i) % 3 == 0 {
                int_digits.push(',');
            }
            int_digits.push(rev[rev_idx] as char);
        }
    }

    let mut out = String::new();
    // Avoid "-0" / "-$0.00" when rounded to zero
    if neg && (int_part != 0 || frac_part != 0) {
        out.push('-');
    }
    out.push_str(prefix);
    out.push_str(&int_digits);

    if decimals > 0 {
        let mut frac_buf = [b'0'; SCALE_DIGITS];
        let mut tmp = frac_part;
        for i in (0..SCALE_DIGITS).rev() {
            frac_buf[i] = b'0' + (tmp % 10) as u8;
            tmp /= 10;
        }
        let mut shown_len = decimals;
        if fixed_decimals.is_none() {
            while shown_len > 0 && frac_buf[shown_len - 1] == b'0' {
                shown_len -= 1;
            }
        }
        if shown_len > 0 {
            out.push('.');
            for &ch in &frac_buf[..shown_len] {
                out.push(ch as char);
            }
        }
    }

    out
}
