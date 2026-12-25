//! Zero-float fixed-point recursive-descent calculator, unit converter, color inspector,
//! and radix/base converter (`no_std + alloc`, `#![deny(clippy::float_arithmetic)]` compliant).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Fixed-point decimal scale: 1.0 == 1_000_000 (6 fractional digits).
pub const SCALE: i128 = 1_000_000;
const HALF_SCALE: i128 = SCALE / 2;

/// Structured live evaluation card shown at the top of QuickBar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstantResult {
    Calc {
        expr: String,
        display_dec: String,
        raw_dec: String,
        hex_str: String,
        bin_str: String,
        oct_str: String,
        is_exact_int: bool,
    },
    Unit {
        category: &'static str,
        input_summary: String,
        display_value: String,
        raw_value: String,
        unit_label: &'static str,
        formula_hint: String,
    },
    Color {
        hex_upper: String,
        rgb_str: String,
        hsl_str: String,
        cmyk_str: String,
        r: u8,
        g: u8,
        b: u8,
        light_text_recommended: bool,
    },
    Base {
        input_expr: String,
        dec_str: String,
        hex_str: String,
        bin_str: String,
        oct_str: String,
        ascii_hint: String,
        primary_copy: String,
    },
}

impl InstantResult {
    pub fn primary_label(&self) -> String {
        match self {
            InstantResult::Calc { display_dec, .. } => display_dec.clone(),
            InstantResult::Unit {
                display_value,
                unit_label,
                ..
            } => format!("{display_value} {unit_label}"),
            InstantResult::Color {
                hex_upper, rgb_str, ..
            } => format!("{hex_upper}  ·  {rgb_str}"),
            InstantResult::Base {
                dec_str, hex_str, ..
            } => format!("{dec_str}  ({hex_str})"),
        }
    }

    pub fn primary_copy_value(&self) -> String {
        match self {
            InstantResult::Calc { raw_dec, .. } => raw_dec.clone(),
            InstantResult::Unit {
                raw_value,
                unit_label,
                ..
            } => format!("{raw_value} {unit_label}"),
            InstantResult::Color { hex_upper, .. } => hex_upper.clone(),
            InstantResult::Base { primary_copy, .. } => primary_copy.clone(),
        }
    }

    pub fn secondary_copy_value(&self) -> String {
        match self {
            InstantResult::Calc { hex_str, .. } => hex_str.clone(),
            InstantResult::Unit { raw_value, .. } => raw_value.clone(),
            InstantResult::Color { hsl_str, .. } => hsl_str.clone(),
            InstantResult::Base { bin_str, .. } => bin_str.clone(),
        }
    }

    pub fn kind_badge(&self) -> &'static str {
        match self {
            InstantResult::Calc { .. } => "CALC",
            InstantResult::Unit { .. } => "UNIT",
            InstantResult::Color { .. } => "COLOR",
            InstantResult::Base { .. } => "BASE",
        }
    }
}

/// Top-level live evaluator for any QuickBar command query.
pub fn evaluate_instant(query: &str) -> Option<InstantResult> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Color inspection (#RGB, #RRGGBB, #RRGGBBAA, rgb(r,g,b))
    if let Some(col) = parse_color(trimmed) {
        return Some(col);
    }

    // 2. Unit conversion ("100 km to mi", "72 f to c", "256 mib to mb", "12 kg to lb")
    if let Some(unit) = parse_unit_conversion(trimmed) {
        return Some(unit);
    }

    // 3. Explicit base / radix literal or conversion ("0xFF", "0b1010", "255 to hex")
    if let Some(base) = parse_base_conversion(trimmed) {
        return Some(base);
    }

    // 4. Fixed-point mathematical expression ("(128 + 256) * 4", "2^16", "19.99 * 12")
    if let Some(calc) = eval_calc_if_expression(trimmed) {
        return Some(calc);
    }

    None
}

// ===========================================================================
// Fixed-Point Formatting Helpers
// ===========================================================================

/// Format a scaled fixed-point integer (`val / SCALE`), stripping trailing fractional zeros.
pub fn format_fixed_raw(val: i128) -> String {
    let neg = val < 0;
    let abs = val.unsigned_abs();
    let scale = SCALE as u128;
    let int_part = abs / scale;
    let frac_part = abs % scale;
    let sign = if neg && (int_part > 0 || frac_part > 0) {
        "-"
    } else {
        ""
    };
    if frac_part == 0 {
        return format!("{sign}{int_part}");
    }
    let mut frac = format!("{frac_part:06}");
    while frac.ends_with('0') {
        frac.pop();
    }
    format!("{sign}{int_part}.{frac}")
}

/// Format a scaled fixed-point integer with thousands grouping commas on the integer part.
pub fn format_fixed_grouped(val: i128) -> String {
    let raw = format_fixed_raw(val);
    let (neg, rest) = if let Some(r) = raw.strip_prefix('-') {
        ("-", r)
    } else {
        ("", raw.as_str())
    };
    let (int_s, frac_opt) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    let mut grouped = String::with_capacity(int_s.len() + int_s.len() / 3 + 2);
    let len = int_s.len();
    for (idx, ch) in int_s.chars().enumerate() {
        if idx > 0 && (len - idx) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    match frac_opt {
        Some(f) => format!("{neg}{grouped}.{f}"),
        None => format!("{neg}{grouped}"),
    }
}

fn format_radix_trio(int_val: i128) -> (String, String, String) {
    let neg = int_val < 0;
    let abs = int_val.unsigned_abs();
    let sign = if neg { "-" } else { "" };
    let hex = format!("{sign}0x{abs:X}");
    let bin = if abs <= 0xFFFF_FFFF {
        format!("{sign}0b{abs:b}")
    } else {
        format!("{sign}0b{:b}", abs & 0xFFFF_FFFF)
    };
    let oct = format!("{sign}0o{abs:o}");
    (hex, bin, oct)
}

/// Checked rounded division `(num) / (den)` with round-half-away-from-zero.
#[inline]
fn div_round_i128(num: i128, den: i128) -> Option<i128> {
    if den == 0 {
        return None;
    }
    let neg = (num < 0) ^ (den < 0);
    let a = num.unsigned_abs();
    let b = den.unsigned_abs();
    let q = (a.checked_add(b / 2)?) / b;
    let q_i = i128::try_from(q).ok()?;
    Some(if neg { -q_i } else { q_i })
}

#[inline]
fn fixed_mul(a: i128, b: i128) -> Option<i128> {
    let prod = a.checked_mul(b)?;
    div_round_i128(prod, SCALE)
}

#[inline]
fn fixed_div(a: i128, b: i128) -> Option<i128> {
    if b == 0 {
        return None;
    }
    if let Some(scaled) = a.checked_mul(SCALE) {
        return div_round_i128(scaled, b);
    }
    // Fallback if a*SCALE overflows i128: split into integer and remainder
    let q = a / b;
    let r = a % b;
    let q_s = q.checked_mul(SCALE)?;
    let r_s = div_round_i128(r.checked_mul(SCALE)?, b)?;
    q_s.checked_add(r_s)
}

/// Integer square root of a non-negative `u128` via Newton-Raphson.
fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << ((128 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) / 2;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Fixed-point square root: `sqrt(val / SCALE) * SCALE = sqrt(val * SCALE)`.
fn fixed_sqrt(val: i128) -> Option<i128> {
    if val < 0 {
        return None;
    }
    let scaled = (val as u128).checked_mul(SCALE as u128)?;
    i128::try_from(isqrt_u128(scaled)).ok()
}

/// Fixed-point integer exponentiation `base ^ exp` (supports negative integer exponents).
fn fixed_pow(base: i128, exp_fixed: i128) -> Option<i128> {
    // Support integer exponents cleanly (and 0.5 -> sqrt!)
    let half = SCALE / 2;
    if exp_fixed == half {
        return fixed_sqrt(base);
    }
    if exp_fixed % SCALE != 0 {
        return None;
    }
    let exp = exp_fixed / SCALE;
    if exp == 0 {
        return Some(SCALE);
    }
    if exp.abs() > 62 {
        return None;
    }
    let neg_exp = exp < 0;
    let mut e = exp.unsigned_abs() as u32;
    let mut acc: i128 = SCALE;
    let mut cur: i128 = base;
    while e > 0 {
        if e & 1 == 1 {
            acc = fixed_mul(acc, cur)?;
        }
        e >>= 1;
        if e > 0 {
            cur = fixed_mul(cur, cur)?;
        }
    }
    if neg_exp {
        fixed_div(SCALE, acc)
    } else {
        Some(acc)
    }
}

// ===========================================================================
// Recursive-Descent Fixed-Point Calculator
// ===========================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Num(i128),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Comma,
    Shl,
    Shr,
    Amp,
    Pipe,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                out.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    out.push(Token::Caret);
                    i += 2;
                } else {
                    out.push(Token::Star);
                    i += 1;
                }
            }
            b'/' => {
                out.push(Token::Slash);
                i += 1;
            }
            b'%' => {
                out.push(Token::Percent);
                i += 1;
            }
            b'^' => {
                out.push(Token::Caret);
                i += 1;
            }
            b'(' => {
                out.push(Token::LParen);
                i += 1;
            }
            b')' => {
                out.push(Token::RParen);
                i += 1;
            }
            b',' => {
                out.push(Token::Comma);
                i += 1;
            }
            b'&' => {
                out.push(Token::Amp);
                i += 1;
            }
            b'|' => {
                out.push(Token::Pipe);
                i += 1;
            }
            b'<' if i + 1 < bytes.len() && bytes[i + 1] == b'<' => {
                out.push(Token::Shl);
                i += 2;
            }
            b'>' if i + 1 < bytes.len() && bytes[i + 1] == b'>' => {
                out.push(Token::Shr);
                i += 2;
            }
            b'0'..=b'9' | b'.' => {
                let (val, next) = parse_number_token(bytes, i)?;
                out.push(Token::Num(val));
                i = next;
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = core::str::from_utf8(&bytes[start..i]).ok()?.to_ascii_lowercase();
                out.push(Token::Ident(word));
            }
            _ => return None,
        }
    }
    Some(out)
}

fn parse_number_token(bytes: &[u8], start: usize) -> Option<(i128, usize)> {
    let mut i = start;
    // Prefixed integer literals: 0x..., 0b..., 0o...
    if bytes[i] == b'0' && i + 2 <= bytes.len() && i + 1 < bytes.len() {
        let p = bytes[i + 1].to_ascii_lowercase();
        if p == b'x' || p == b'b' || p == b'o' {
            let radix = match p {
                b'x' => 16u32,
                b'b' => 2u32,
                _ => 8u32,
            };
            i += 2;
            let mut acc: i128 = 0;
            let mut digits = 0usize;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'_' {
                    i += 1;
                    continue;
                }
                if let Some(d) = (c as char).to_digit(radix) {
                    acc = acc.checked_mul(radix as i128)?.checked_add(d as i128)?;
                    digits += 1;
                    i += 1;
                } else {
                    break;
                }
            }
            if digits == 0 {
                return None;
            }
            return Some((acc.checked_mul(SCALE)?, i));
        }
    }

    let mut int_part: i128 = 0;
    let mut has_digits = false;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
        if bytes[i] != b'_' {
            let d = (bytes[i] - b'0') as i128;
            int_part = int_part.checked_mul(10)?.checked_add(d)?;
            has_digits = true;
        }
        i += 1;
    }

    let mut frac_part: i128 = 0;
    let mut frac_scale: i128 = SCALE;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
            if bytes[i] != b'_' {
                has_digits = true;
                if frac_scale >= 10 {
                    frac_scale /= 10;
                    let d = (bytes[i] - b'0') as i128;
                    frac_part += d * frac_scale;
                }
            }
            i += 1;
        }
    }

    if !has_digits {
        return None;
    }
    let val = int_part.checked_mul(SCALE)?.checked_add(frac_part)?;
    Some((val, i))
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&Token> {
        let t = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn parse_expr(&mut self) -> Option<i128> {
        self.parse_bit_or()
    }

    fn parse_bit_or(&mut self) -> Option<i128> {
        let mut lhs = self.parse_bit_and()?;
        while matches!(self.peek(), Some(Token::Pipe)) {
            self.next();
            let rhs = self.parse_bit_and()?;
            let a = lhs / SCALE;
            let b = rhs / SCALE;
            lhs = (a | b).checked_mul(SCALE)?;
        }
        Some(lhs)
    }

    fn parse_bit_and(&mut self) -> Option<i128> {
        let mut lhs = self.parse_shift()?;
        while matches!(self.peek(), Some(Token::Amp)) {
            self.next();
            let rhs = self.parse_shift()?;
            let a = lhs / SCALE;
            let b = rhs / SCALE;
            lhs = (a & b).checked_mul(SCALE)?;
        }
        Some(lhs)
    }

    fn parse_shift(&mut self) -> Option<i128> {
        let mut lhs = self.parse_add()?;
        while let Some(tok) = self.peek().cloned() {
            match tok {
                Token::Shl => {
                    self.next();
                    let rhs = self.parse_add()?;
                    let sh = (rhs / SCALE).clamp(0, 62) as u32;
                    let a = lhs / SCALE;
                    lhs = a.checked_shl(sh)?.checked_mul(SCALE)?;
                }
                Token::Shr => {
                    self.next();
                    let rhs = self.parse_add()?;
                    let sh = (rhs / SCALE).clamp(0, 62) as u32;
                    let a = lhs / SCALE;
                    lhs = a.checked_shr(sh)?.checked_mul(SCALE)?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_add(&mut self) -> Option<i128> {
        let mut lhs = self.parse_mul()?;
        while let Some(tok) = self.peek().cloned() {
            match tok {
                Token::Plus => {
                    self.next();
                    let rhs = self.parse_mul()?;
                    lhs = lhs.checked_add(rhs)?;
                }
                Token::Minus => {
                    self.next();
                    let rhs = self.parse_mul()?;
                    lhs = lhs.checked_sub(rhs)?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_mul(&mut self) -> Option<i128> {
        let mut lhs = self.parse_power()?;
        while let Some(tok) = self.peek().cloned() {
            match tok {
                Token::Star => {
                    self.next();
                    let rhs = self.parse_power()?;
                    lhs = fixed_mul(lhs, rhs)?;
                }
                Token::Slash => {
                    self.next();
                    let rhs = self.parse_power()?;
                    lhs = fixed_div(lhs, rhs)?;
                }
                Token::Percent => {
                    self.next();
                    let rhs = self.parse_power()?;
                    if rhs == 0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    // Right-associative power: 2^3^2 == 2^(3^2) == 512, unary minus on RHS allowed (2^-3)
    fn parse_power(&mut self) -> Option<i128> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let exp = self.parse_power()?;
            fixed_pow(base, exp)
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<i128> {
        match self.peek().cloned() {
            Some(Token::Plus) => {
                self.next();
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.next();
                let v = self.parse_unary()?;
                v.checked_neg()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<i128> {
        match self.next()?.clone() {
            Token::Num(v) => Some(v),
            Token::LParen => {
                let v = self.parse_expr()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return None;
                }
                Some(v)
            }
            Token::Ident(name) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.next(); // consume '('
                    let first = self.parse_expr()?;
                    let second = if matches!(self.peek(), Some(Token::Comma)) {
                        self.next();
                        Some(self.parse_expr()?)
                    } else {
                        None
                    };
                    if !matches!(self.next(), Some(Token::RParen)) {
                        return None;
                    }
                    match (name.as_str(), second) {
                        ("sqrt", None) => fixed_sqrt(first),
                        ("abs", None) => first.checked_abs(),
                        ("floor", None) => {
                            let rem = first.rem_euclid(SCALE);
                            Some(first - rem)
                        }
                        ("ceil", None) => {
                            let rem = first.rem_euclid(SCALE);
                            if rem == 0 {
                                Some(first)
                            } else {
                                first.checked_add(SCALE - rem)
                            }
                        }
                        ("round", None) => {
                            let half = if first >= 0 { HALF_SCALE } else { -HALF_SCALE };
                            let q = first.checked_add(half)? / SCALE;
                            q.checked_mul(SCALE)
                        }
                        ("min", Some(b)) => Some(first.min(b)),
                        ("max", Some(b)) => Some(first.max(b)),
                        _ => None,
                    }
                } else {
                    match name.as_str() {
                        "pi" => Some(3_141_593),
                        "e" => Some(2_718_282),
                        "tau" => Some(6_283_185),
                        _ => None,
                    }
                }
            }
            _ => None,
        }
    }
}

/// Evaluate a fixed-point math expression string, returning scaled value (`result / SCALE`).
pub fn eval_fixed_expr(input: &str) -> Option<i128> {
    let expr = input.trim().strip_prefix('=').unwrap_or(input.trim()).trim();
    let tokens = tokenize(expr)?;
    if tokens.is_empty() {
        return None;
    }
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let val = parser.parse_expr()?;
    if parser.pos != tokens.len() {
        return None;
    }
    Some(val)
}

fn eval_calc_if_expression(trimmed: &str) -> Option<InstantResult> {
    let explicit = trimmed.starts_with('=');
    let expr = trimmed.strip_prefix('=').unwrap_or(trimmed).trim();
    let tokens = tokenize(expr)?;
    if tokens.is_empty() {
        return None;
    }

    // Require at least one operator, parens, function call, or explicit '=' prefix
    // so typing a single plain word or single plain integer doesn't hijack launcher search
    let has_op_or_fn = tokens.iter().any(|t| {
        matches!(
            t,
            Token::Plus
                | Token::Minus
                | Token::Star
                | Token::Slash
                | Token::Percent
                | Token::Caret
                | Token::LParen
                | Token::Shl
                | Token::Shr
                | Token::Amp
                | Token::Pipe
        )
    });
    if !explicit && !has_op_or_fn {
        return None;
    }

    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let val = parser.parse_expr()?;
    if parser.pos != tokens.len() {
        return None;
    }

    let is_exact_int = val % SCALE == 0;
    let int_part = val / SCALE;
    let (hex_str, bin_str, oct_str) = format_radix_trio(int_part);

    Some(InstantResult::Calc {
        expr: String::from(expr),
        display_dec: format_fixed_grouped(val),
        raw_dec: format_fixed_raw(val),
        hex_str,
        bin_str,
        oct_str,
        is_exact_int,
    })
}

// ===========================================================================
// Color Inspector (#RGB, #RRGGBB, #RRGGBBAA, rgb(r,g,b)) — Pure Integer HSL/CMYK
// ===========================================================================

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    Some((hex_nibble(hi)? << 4) | hex_nibble(lo)?)
}

pub fn parse_color(input: &str) -> Option<InstantResult> {
    let s = input.trim();
    let (r, g, b) = if let Some(hex) = s.strip_prefix('#') {
        let bs = hex.as_bytes();
        match bs.len() {
            3 => {
                let rn = hex_nibble(bs[0])?;
                let gn = hex_nibble(bs[1])?;
                let bn = hex_nibble(bs[2])?;
                ((rn << 4) | rn, (gn << 4) | gn, (bn << 4) | bn)
            }
            6 | 8 => (
                hex_byte(bs[0], bs[1])?,
                hex_byte(bs[2], bs[3])?,
                hex_byte(bs[4], bs[5])?,
            ),
            _ => return None,
        }
    } else if let Some(inner) = s
        .strip_prefix("rgb(")
        .or_else(|| s.strip_prefix("RGB("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
        if parts.len() != 3 {
            return None;
        }
        (
            parts[0].parse::<u8>().ok()?,
            parts[1].parse::<u8>().ok()?,
            parts[2].parse::<u8>().ok()?,
        )
    } else {
        return None;
    };

    let (h, sat, lig) = rgb_to_hsl_int(r, g, b);
    let (c, m, y, k) = rgb_to_cmyk_int(r, g, b);
    // Relative luminance perception threshold using integer ITU-R BT.601 weights
    let luma = (299u32 * u32::from(r) + 587u32 * u32::from(g) + 114u32 * u32::from(b)) / 1000;
    let light_text_recommended = luma < 145;

    Some(InstantResult::Color {
        hex_upper: format!("#{r:02X}{g:02X}{b:02X}"),
        rgb_str: format!("rgb({r}, {g}, {b})"),
        hsl_str: format!("hsl({h}°, {sat}%, {lig}%)"),
        cmyk_str: format!("cmyk({c}%, {m}%, {y}%, {k}%)"),
        r,
        g,
        b,
        light_text_recommended,
    })
}

/// Pure integer RGB (0..=255) -> HSL (H: 0..360, S: 0..=100, L: 0..=100).
pub fn rgb_to_hsl_int(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let ri = i32::from(r);
    let gi = i32::from(g);
    let bi = i32::from(b);
    let max = ri.max(gi).max(bi);
    let min = ri.min(gi).min(bi);
    let d = max - min;
    let sum = max + min;

    let l = ((sum * 100 + 255) / 510) as u8;
    if d == 0 {
        return (0, 0, l);
    }

    let denom = if sum <= 255 { sum } else { 510 - sum }.max(1);
    let s = (((d * 100) + (denom / 2)) / denom).clamp(0, 100) as u8;

    let h_raw = if max == ri {
        let num = 60 * (gi - bi);
        let adj = if num >= 0 { num + d / 2 } else { num - d / 2 };
        adj / d
    } else if max == gi {
        let num = 60 * (bi - ri);
        let adj = if num >= 0 { num + d / 2 } else { num - d / 2 };
        120 + adj / d
    } else {
        let num = 60 * (ri - gi);
        let adj = if num >= 0 { num + d / 2 } else { num - d / 2 };
        240 + adj / d
    };
    let h = h_raw.rem_euclid(360) as u16;
    (h, s, l)
}

fn rgb_to_cmyk_int(r: u8, g: u8, b: u8) -> (u8, u8, u8, u8) {
    let max = r.max(g).max(b);
    if max == 0 {
        return (0, 0, 0, 100);
    }
    let k = ((255 - i32::from(max)) * 100 + 127) / 255;
    let m = i32::from(max);
    let c = ((m - i32::from(r)) * 100 + m / 2) / m;
    let mg = ((m - i32::from(g)) * 100 + m / 2) / m;
    let y = ((m - i32::from(b)) * 100 + m / 2) / m;
    (c as u8, mg as u8, y as u8, k as u8)
}

// ===========================================================================
// Base / Radix Converter ("0xFF", "0b101010", "255 to hex", "0xFF to bin")
// ===========================================================================

pub fn parse_base_conversion(input: &str) -> Option<InstantResult> {
    let s = input.trim();
    let lower = s.to_ascii_lowercase();

    // Case 1: "<value> to/in hex|bin|oct|dec"
    for sep in [" to ", " in ", " -> "] {
        if let Some((left, right)) = lower.split_once(sep) {
            let target = right.trim();
            if matches!(target, "hex" | "bin" | "oct" | "dec" | "binary" | "decimal" | "octal") {
                let val = parse_int_any_base(left.trim())?;
                return Some(build_base_result(s, val, target));
            }
        }
    }

    // Case 2: Standalone prefixed literal: "0xFF", "0b11110000", "0o755"
    if lower.starts_with("0x") || lower.starts_with("0b") || lower.starts_with("0o") {
        // Ensure no spaces or operators (otherwise let calc handle "0xFF + 1")
        if !lower.contains(' ')
            && !lower.contains('+')
            && !lower.contains('-')
            && !lower.contains('*')
            && !lower.contains('/')
            && !lower.contains('^')
            && !lower.contains('&')
            && !lower.contains('|')
        {
            let val = parse_int_any_base(&lower)?;
            return Some(build_base_result(s, val, "dec"));
        }
    }

    None
}

fn parse_int_any_base(raw: &str) -> Option<i128> {
    let s = raw.trim();
    let (neg, body) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest.trim())
    } else {
        (false, s)
    };
    let clean: String = body.chars().filter(|&c| c != '_').collect();
    if clean.is_empty() {
        return None;
    }
    let val = if let Some(h) = clean.strip_prefix("0x").or_else(|| clean.strip_prefix("0X")) {
        i128::from_str_radix(h, 16).ok()?
    } else if let Some(b) = clean.strip_prefix("0b").or_else(|| clean.strip_prefix("0B")) {
        i128::from_str_radix(b, 2).ok()?
    } else if let Some(o) = clean.strip_prefix("0o").or_else(|| clean.strip_prefix("0O")) {
        i128::from_str_radix(o, 8).ok()?
    } else {
        clean.parse::<i128>().ok()?
    };
    Some(if neg { -val } else { val })
}

fn build_base_result(input_expr: &str, val: i128, target: &str) -> InstantResult {
    let dec_str = val.to_string();
    let (hex_str, bin_str, oct_str) = format_radix_trio(val);
    let ascii_hint = if (0x20..=0x7E).contains(&val) {
        format!("ASCII '{}'", (val as u8) as char)
    } else if (0..=255).contains(&val) {
        String::from("1-byte uint8")
    } else {
        format!("{}-bit int", (128 - val.unsigned_abs().leading_zeros()).max(1))
    };
    let primary_copy = match target {
        "hex" => hex_str.clone(),
        "bin" | "binary" => bin_str.clone(),
        "oct" | "octal" => oct_str.clone(),
        _ => dec_str.clone(),
    };
    InstantResult::Base {
        input_expr: String::from(input_expr),
        dec_str,
        hex_str,
        bin_str,
        oct_str,
        ascii_hint,
        primary_copy,
    }
}

// ===========================================================================
// Pure Fixed-Point Unit Converter (Length, Temp, Data, Mass, Time, Speed, Angle)
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitKind {
    // Length (exact rational in nanometers -> avoids precision loss across mm..mi)
    Mm,
    Cm,
    M,
    Km,
    In,
    Ft,
    Yd,
    Mi,
    // Temperature
    C,
    F,
    K,
    // Data (exact in bits!)
    Bit,
    Byte,
    Kb,
    Mb,
    Gb,
    Tb,
    Kib,
    Mib,
    Gib,
    Tib,
    // Mass (exact in micrograms: 1 g = 1_000_000 ug, 1 lb = 453_592_370 ug)
    Mg,
    G,
    Kg,
    Tonne,
    Oz,
    Lb,
    // Time (exact in milliseconds)
    Ms,
    Sec,
    Min,
    Hour,
    Day,
    Week,
    // Speed (exact in mm/s: 1 m/s = 1000, 1 km/h = 1000000/3600 -> use scaled nm/s)
    Mps,
    Kph,
    Mph,
    Knot,
}

impl UnitKind {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mm" | "millimeter" | "millimeters" => Some(Self::Mm),
            "cm" | "centimeter" | "centimeters" => Some(Self::Cm),
            "m" | "meter" | "meters" => Some(Self::M),
            "km" | "kilometer" | "kilometers" => Some(Self::Km),
            "in" | "inch" | "inches" => Some(Self::In),
            "ft" | "foot" | "feet" => Some(Self::Ft),
            "yd" | "yard" | "yards" => Some(Self::Yd),
            "mi" | "mile" | "miles" => Some(Self::Mi),

            "c" | "°c" | "degc" | "celsius" => Some(Self::C),
            "f" | "°f" | "degf" | "fahrenheit" => Some(Self::F),
            "k" | "kelvin" => Some(Self::K),

            "bit" | "bits" => Some(Self::Bit),
            "b" | "byte" | "bytes" => Some(Self::Byte),
            "kb" | "kilobyte" | "kilobytes" => Some(Self::Kb),
            "mb" | "megabyte" | "megabytes" => Some(Self::Mb),
            "gb" | "gigabyte" | "gigabytes" => Some(Self::Gb),
            "tb" | "terabyte" | "terabytes" => Some(Self::Tb),
            "kib" | "kibibyte" | "kibibytes" => Some(Self::Kib),
            "mib" | "mebibyte" | "mebibytes" => Some(Self::Mib),
            "gib" | "gibibyte" | "gibibytes" => Some(Self::Gib),
            "tib" | "tebibyte" | "tebibytes" => Some(Self::Tib),

            "mg" | "milligram" | "milligrams" => Some(Self::Mg),
            "g" | "gram" | "grams" => Some(Self::G),
            "kg" | "kilogram" | "kilograms" => Some(Self::Kg),
            "t" | "tonne" | "tonnes" => Some(Self::Tonne),
            "oz" | "ounce" | "ounces" => Some(Self::Oz),
            "lb" | "lbs" | "pound" | "pounds" => Some(Self::Lb),

            "ms" | "millisecond" | "milliseconds" => Some(Self::Ms),
            "s" | "sec" | "secs" | "second" | "seconds" => Some(Self::Sec),
            "min" | "mins" | "minute" | "minutes" => Some(Self::Min),
            "h" | "hr" | "hrs" | "hour" | "hours" => Some(Self::Hour),
            "d" | "day" | "days" => Some(Self::Day),
            "wk" | "wks" | "week" | "weeks" => Some(Self::Week),

            "m/s" | "mps" => Some(Self::Mps),
            "km/h" | "kph" | "kmh" => Some(Self::Kph),
            "mph" => Some(Self::Mph),
            "kn" | "kt" | "knot" | "knots" => Some(Self::Knot),

            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::Km => "km",
            Self::In => "in",
            Self::Ft => "ft",
            Self::Yd => "yd",
            Self::Mi => "mi",
            Self::C => "°C",
            Self::F => "°F",
            Self::K => "K",
            Self::Bit => "bits",
            Self::Byte => "B",
            Self::Kb => "KB",
            Self::Mb => "MB",
            Self::Gb => "GB",
            Self::Tb => "TB",
            Self::Kib => "KiB",
            Self::Mib => "MiB",
            Self::Gib => "GiB",
            Self::Tib => "TiB",
            Self::Mg => "mg",
            Self::G => "g",
            Self::Kg => "kg",
            Self::Tonne => "t",
            Self::Oz => "oz",
            Self::Lb => "lb",
            Self::Ms => "ms",
            Self::Sec => "s",
            Self::Min => "min",
            Self::Hour => "h",
            Self::Day => "d",
            Self::Week => "wk",
            Self::Mps => "m/s",
            Self::Kph => "km/h",
            Self::Mph => "mph",
            Self::Knot => "kn",
        }
    }

    fn category(self) -> &'static str {
        match self {
            Self::Mm | Self::Cm | Self::M | Self::Km | Self::In | Self::Ft | Self::Yd | Self::Mi => "Length",
            Self::C | Self::F | Self::K => "Temperature",
            Self::Bit | Self::Byte | Self::Kb | Self::Mb | Self::Gb | Self::Tb | Self::Kib | Self::Mib | Self::Gib | Self::Tib => "Data",
            Self::Mg | Self::G | Self::Kg | Self::Tonne | Self::Oz | Self::Lb => "Mass",
            Self::Ms | Self::Sec | Self::Min | Self::Hour | Self::Day | Self::Week => "Time",
            Self::Mps | Self::Kph | Self::Mph | Self::Knot => "Speed",
        }
    }

    /// Exact rational factor `(num, den)` relative to the category's base unit.
    fn linear_factor(self) -> Option<(i128, i128)> {
        match self {
            // Length base: 0.1 mm (so inch = 254, ft = 3048, mi = 16_093_440 exact!)
            Self::Mm => Some((10, 1)),
            Self::Cm => Some((100, 1)),
            Self::M => Some((10_000, 1)),
            Self::Km => Some((10_000_000, 1)),
            Self::In => Some((254, 1)),
            Self::Ft => Some((3_048, 1)),
            Self::Yd => Some((9_144, 1)),
            Self::Mi => Some((16_093_440, 1)),

            // Data base: 1 bit
            Self::Bit => Some((1, 1)),
            Self::Byte => Some((8, 1)),
            Self::Kb => Some((8_000, 1)),
            Self::Mb => Some((8_000_000, 1)),
            Self::Gb => Some((8_000_000_000, 1)),
            Self::Tb => Some((8_000_000_000_000, 1)),
            Self::Kib => Some((8 * 1_024, 1)),
            Self::Mib => Some((8 * 1_048_576, 1)),
            Self::Gib => Some((8 * 1_073_741_824, 1)),
            Self::Tib => Some((8 * 1_099_511_627_776, 1)),

            // Mass base: 10 nanograms (1 mg = 100_000, 1 lb = 45_359_237_000, 1 oz = 2_834_952_312.5 -> use 1 ng * 2 = 2_834_952_3125!)
            // Better: base = 1/160_000_000 of a gram? Let's use base = 0.000_000_05 g (= 50 ng):
            // 1 g = 20_000_000; 1 lb = 0.45359237 kg = 453.59237 g -> * 20_000_000 = 9_071_847_400; 1 oz = lb / 16 = 566_990_462.5 -> use 10_000_000 * 16 = 160_000_000 per g!
            // With base = 1 / 160_000_000 g: 1 mg = 160_000, 1 g = 160_000_000, 1 kg = 160_000_000_000, 1 lb = 72_574_779_200, 1 oz = 4_535_923_700 exact!
            Self::Mg => Some((160_000, 1)),
            Self::G => Some((160_000_000, 1)),
            Self::Kg => Some((160_000_000_000, 1)),
            Self::Tonne => Some((160_000_000_000_000, 1)),
            Self::Oz => Some((4_535_923_700, 1)),
            Self::Lb => Some((72_574_779_200, 1)),

            // Time base: 1 ms
            Self::Ms => Some((1, 1)),
            Self::Sec => Some((1_000, 1)),
            Self::Min => Some((60_000, 1)),
            Self::Hour => Some((3_600_000, 1)),
            Self::Day => Some((86_400_000, 1)),
            Self::Week => Some((604_800_000, 1)),

            // Speed base: 1 m/s expressed as exact rational
            Self::Mps => Some((1, 1)),
            Self::Kph => Some((10, 36)),
            Self::Mph => Some((1_609_344, 3_600_000)),
            Self::Knot => Some((1_852, 3_600)),

            // Temperature handled separately
            Self::C | Self::F | Self::K => None,
        }
    }
}

fn convert_temperature(val_fixed: i128, from: UnitKind, to: UnitKind) -> Option<i128> {
    // Step 1: convert to Celsius (scaled by SCALE)
    let c = match from {
        UnitKind::C => val_fixed,
        UnitKind::F => div_round_i128((val_fixed.checked_sub(32 * SCALE)?).checked_mul(5)?, 9)?,
        UnitKind::K => val_fixed.checked_sub(273_150_000)?,
        _ => return None,
    };
    // Step 2: convert from Celsius to target
    match to {
        UnitKind::C => Some(c),
        UnitKind::F => div_round_i128(c.checked_mul(9)?, 5)?.checked_add(32 * SCALE),
        UnitKind::K => c.checked_add(273_150_000),
        _ => None,
    }
}

fn split_value_and_unit(left: &str) -> Option<(i128, &str)> {
    let s = left.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    if bytes[i] == b'+' || bytes[i] == b'-' {
        i += 1;
    }
    let mut saw_digit = false;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.' || bytes[i] == b'_') {
        if bytes[i].is_ascii_digit() {
            saw_digit = true;
        }
        i += 1;
    }
    if !saw_digit {
        return None;
    }
    let num_str = s[..i].trim();
    let unit_str = s[i..].trim();
    if unit_str.is_empty() {
        return None;
    }
    let val = eval_fixed_expr(num_str)?;
    Some((val, unit_str))
}

pub fn parse_unit_conversion(input: &str) -> Option<InstantResult> {
    let s = input.trim();
    let lower = s.to_ascii_lowercase();
    let (left_idx, right_slice) = if let Some(idx) = lower.find(" to ") {
        (idx, &s[idx + 4..])
    } else if let Some(idx) = lower.find(" in ") {
        (idx, &s[idx + 4..])
    } else if let Some(idx) = lower.find(" -> ") {
        (idx, &s[idx + 4..])
    } else {
        return None;
    };

    let left_slice = s[..left_idx].trim();
    let (val_fixed, from_raw) = split_value_and_unit(left_slice)?;
    let from = UnitKind::parse(from_raw)?;
    let to = UnitKind::parse(right_slice.trim())?;
    if from.category() != to.category() {
        return None;
    }

    let result_fixed = if from.category() == "Temperature" {
        convert_temperature(val_fixed, from, to)?
    } else {
        let (fn_num, fn_den) = from.linear_factor()?;
        let (tn_num, tn_den) = to.linear_factor()?;
        // result = val_fixed * (fn_num / fn_den) / (tn_num / tn_den)
        //        = val_fixed * (fn_num * tn_den) / (fn_den * tn_num)
        let num_factor = fn_num.checked_mul(tn_den)?;
        let den_factor = fn_den.checked_mul(tn_num)?;
        // Reduce factor via GCD to maximize headroom inside i128
        let g = gcd_u128(num_factor.unsigned_abs(), den_factor.unsigned_abs()) as i128;
        let nf = num_factor / g.max(1);
        let df = den_factor / g.max(1);
        if let Some(prod) = val_fixed.checked_mul(nf) {
            div_round_i128(prod, df)?
        } else {
            let q = val_fixed / df;
            let r = val_fixed % df;
            q.checked_mul(nf)?.checked_add(div_round_i128(r.checked_mul(nf)?, df)?)?
        }
    };

    let in_str = format_fixed_raw(val_fixed);
    let raw_value = format_fixed_raw(result_fixed);
    let display_value = format_fixed_grouped(result_fixed);
    let formula_hint = format!(
        "{in_str} {} = {display_value} {}",
        from.label(),
        to.label()
    );

    Some(InstantResult::Unit {
        category: from.category(),
        input_summary: format!("{in_str} {} -> {}", from.label(), to.label()),
        display_value,
        raw_value,
        unit_label: to.label(),
        formula_hint,
    })
}

fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}
