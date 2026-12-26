//! Authentic ISO/IEC 15417 (Code 128B) and ISO/IEC 15420 (EAN-13) linear barcode encoders.
//! Pure integer Rust, `no_std + alloc`, zero floating-point arithmetic.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Exact ISO/IEC 15417 Code 128 symbol bar/space run widths (entries `0..=105`).
/// Each entry has 6 widths `(b1, s1, b2, s2, b3, s3)` summing to 11 modules with even bar parity.
pub const CODE128_PATTERNS: [[u8; 6]; 106] = [
    [2, 1, 2, 2, 2, 2], // 0: ' '
    [2, 2, 2, 1, 2, 2], // 1: '!'
    [2, 2, 2, 2, 2, 1], // 2: '"'
    [1, 2, 1, 2, 2, 3], // 3: '#'
    [1, 2, 1, 3, 2, 2], // 4: '$'
    [1, 3, 1, 2, 2, 2], // 5: '%'
    [1, 2, 2, 2, 1, 3], // 6: '&'
    [1, 2, 2, 3, 1, 2], // 7: '\''
    [1, 3, 2, 2, 1, 2], // 8: '('
    [2, 2, 1, 2, 1, 3], // 9: ')'
    [2, 2, 1, 3, 1, 2], // 10: '*'
    [2, 3, 1, 2, 1, 2], // 11: '+'
    [1, 1, 2, 2, 3, 2], // 12: ','
    [1, 2, 2, 1, 3, 2], // 13: '-'
    [1, 2, 2, 2, 3, 1], // 14: '.'
    [1, 1, 3, 2, 2, 2], // 15: '/'
    [1, 2, 3, 1, 2, 2], // 16: '0'
    [1, 2, 3, 2, 2, 1], // 17: '1'
    [2, 2, 3, 2, 1, 1], // 18: '2'
    [2, 2, 1, 1, 3, 2], // 19: '3'
    [2, 2, 1, 2, 3, 1], // 20: '4'
    [2, 1, 3, 2, 1, 2], // 21: '5'
    [2, 2, 3, 1, 1, 2], // 22: '6'
    [3, 1, 2, 1, 3, 1], // 23: '7'
    [3, 1, 1, 2, 2, 2], // 24: '8'
    [3, 2, 1, 1, 2, 2], // 25: '9'
    [3, 2, 1, 2, 2, 1], // 26: ':'
    [3, 1, 2, 2, 1, 2], // 27: ';'
    [3, 2, 2, 1, 1, 2], // 28: '<'
    [3, 2, 2, 2, 1, 1], // 29: '='
    [2, 1, 2, 1, 2, 3], // 30: '>'
    [2, 1, 2, 3, 2, 1], // 31: '?'
    [2, 3, 2, 1, 2, 1], // 32: '@'
    [1, 1, 1, 3, 2, 3], // 33: 'A'
    [1, 3, 1, 1, 2, 3], // 34: 'B'
    [1, 3, 1, 3, 2, 1], // 35: 'C'
    [1, 1, 2, 3, 1, 3], // 36: 'D'
    [1, 3, 2, 1, 1, 3], // 37: 'E'
    [1, 3, 2, 3, 1, 1], // 38: 'F'
    [2, 1, 1, 3, 1, 3], // 39: 'G'
    [2, 3, 1, 1, 1, 3], // 40: 'H'
    [2, 3, 1, 3, 1, 1], // 41: 'I'
    [1, 1, 2, 1, 3, 3], // 42: 'J'
    [1, 1, 2, 3, 3, 1], // 43: 'K'
    [1, 3, 2, 1, 3, 1], // 44: 'L'
    [1, 1, 3, 1, 2, 3], // 45: 'M'
    [1, 1, 3, 3, 2, 1], // 46: 'N'
    [1, 3, 3, 1, 2, 1], // 47: 'O'
    [3, 1, 3, 1, 2, 1], // 48: 'P'
    [2, 1, 1, 3, 3, 1], // 49: 'Q'
    [2, 3, 1, 1, 3, 1], // 50: 'R'
    [2, 1, 3, 1, 1, 3], // 51: 'S'
    [2, 1, 3, 3, 1, 1], // 52: 'T'
    [2, 1, 3, 1, 3, 1], // 53: 'U'
    [3, 1, 1, 1, 2, 3], // 54: 'V'
    [3, 1, 1, 3, 2, 1], // 55: 'W'
    [3, 3, 1, 1, 2, 1], // 56: 'X'
    [3, 1, 2, 1, 1, 3], // 57: 'Y'
    [3, 1, 2, 3, 1, 1], // 58: 'Z'
    [3, 3, 2, 1, 1, 1], // 59: '['
    [3, 1, 4, 1, 1, 1], // 60: '\\'
    [2, 2, 1, 4, 1, 1], // 61: ']'
    [4, 3, 1, 1, 1, 1], // 62: '^'
    [1, 1, 1, 2, 2, 4], // 63: '_'
    [1, 1, 1, 4, 2, 2], // 64: '`'
    [1, 2, 1, 1, 2, 4], // 65: 'a'
    [1, 2, 1, 4, 2, 1], // 66: 'b'
    [1, 4, 1, 1, 2, 2], // 67: 'c'
    [1, 4, 1, 2, 2, 1], // 68: 'd'
    [1, 1, 2, 2, 1, 4], // 69: 'e'
    [1, 1, 2, 4, 1, 2], // 70: 'f'
    [1, 2, 2, 1, 1, 4], // 71: 'g'
    [1, 2, 2, 4, 1, 1], // 72: 'h'
    [1, 4, 2, 1, 1, 2], // 73: 'i'
    [1, 4, 2, 2, 1, 1], // 74: 'j'
    [2, 4, 1, 2, 1, 1], // 75: 'k'
    [2, 2, 1, 1, 1, 4], // 76: 'l'
    [4, 1, 3, 1, 1, 1], // 77: 'm'
    [2, 4, 1, 1, 1, 2], // 78: 'n'
    [1, 3, 4, 1, 1, 1], // 79: 'o'
    [1, 1, 1, 2, 4, 2], // 80: 'p'
    [1, 2, 1, 1, 4, 2], // 81: 'q'
    [1, 2, 1, 2, 4, 1], // 82: 'r'
    [1, 1, 4, 2, 1, 2], // 83: 's'
    [1, 2, 4, 1, 1, 2], // 84: 't'
    [1, 2, 4, 2, 1, 1], // 85: 'u'
    [4, 1, 1, 2, 1, 2], // 86: 'v'
    [4, 2, 1, 1, 1, 2], // 87: 'w'
    [4, 2, 1, 2, 1, 1], // 88: 'x'
    [2, 1, 2, 1, 4, 1], // 89: 'y'
    [2, 1, 4, 1, 2, 1], // 90: 'z'
    [4, 1, 2, 1, 2, 1], // 91: '{'
    [1, 1, 1, 1, 4, 3], // 92: '|'
    [1, 1, 1, 3, 4, 1], // 93: '}'
    [1, 3, 1, 1, 4, 1], // 94: '~'
    [1, 1, 4, 1, 1, 3], // 95: DEL
    [1, 1, 4, 3, 1, 1], // 96: FNC 3
    [4, 1, 1, 1, 1, 3], // 97: FNC 2
    [4, 1, 1, 3, 1, 1], // 98: SHIFT
    [1, 1, 3, 1, 4, 1], // 99: CODE C
    [1, 1, 4, 1, 3, 1], // 100: FNC 4
    [3, 1, 1, 1, 4, 1], // 101: CODE A
    [4, 1, 1, 1, 3, 1], // 102: FNC 1
    [2, 1, 1, 4, 1, 2], // 103: START A
    [2, 1, 1, 2, 1, 4], // 104: START B
    [2, 1, 1, 2, 3, 2], // 105: START C
];

pub const CODE128_START_B: usize = 104;
/// Exact 13-module Code 128 Stop pattern: `2331112` = `1100011101011`.
pub const CODE128_STOP_BITS: [bool; 13] = [
    true, true, false, false, false, true, true, true, false, true, false, true, true,
];

/// EAN-13 L-codes (7-bit patterns, MSB first).
pub const EAN13_L_CODES: [u8; 10] = [
    0b000_1101, // 0
    0b001_1001, // 1
    0b001_0011, // 2
    0b011_1101, // 3
    0b010_0011, // 4
    0b011_0001, // 5
    0b010_1111, // 6
    0b011_1011, // 7
    0b011_0111, // 8
    0b000_1011, // 9
];

/// First-digit parity selection (`false` = L-code, `true` = G-code) for left digits `d[1]..=d[6]`.
pub const EAN13_PARITY: [[bool; 6]; 10] = [
    [false, false, false, false, false, false], // 0: LLLLLL
    [false, false, true, false, true, true],    // 1: LLGLGG
    [false, false, true, true, false, true],    // 2: LLGGLG
    [false, false, true, true, true, false],    // 3: LLGGGL
    [false, true, false, false, true, true],    // 4: LGLLGG
    [false, true, true, false, false, true],    // 5: LGGLLG
    [false, true, true, true, false, false],    // 6: LGGGLL
    [false, true, false, true, false, true],    // 7: LGLGLG
    [false, true, false, true, true, false],    // 8: LGLGGL
    [false, true, true, false, true, false],    // 9: LGGLGL
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinearKind {
    Code128B,
    Ean13,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinearBarcode {
    pub kind: LinearKind,
    /// Bar/space bit pattern (`true` = dark bar, `false` = light space).
    pub modules: Vec<bool>,
    /// True for extended-height guard bars (EAN-13 left/center/right guards).
    pub is_guard: Vec<bool>,
    /// Human-readable encoded text (for EAN-13, always 13 digits with computed check digit).
    pub human_text: String,
    /// Computed checksum (Code 128 mod-103 value `0..=102`, or EAN-13 mod-10 digit `0..=9`).
    pub checksum: u8,
    /// Optional non-fatal normalization note (e.g. non-ASCII stripped or EAN check digit auto-appended).
    pub note: Option<String>,
}

fn push_code128_symbol(modules: &mut Vec<bool>, is_guard: &mut Vec<bool>, sym: usize) {
    let widths = CODE128_PATTERNS[sym];
    for (idx, &w) in widths.iter().enumerate() {
        let dark = (idx % 2) == 0;
        for _ in 0..w {
            modules.push(dark);
            is_guard.push(false);
        }
    }
}

/// Encode printable ASCII (`0x20..=0x7E`) into ISO/IEC 15417 Code 128B.
/// Exact module width = `11 * n + 35` (`Start B (11) + n*11 + Checksum (11) + Stop (13)`).
pub fn encode_code128b(input: &str) -> Result<LinearBarcode, &'static str> {
    let mut clean = String::with_capacity(input.len());
    let mut dropped = 0usize;
    for ch in input.chars() {
        let b = ch as u32;
        if (0x20..=0x7E).contains(&b) {
            clean.push(ch);
        } else if ch == '\n' || ch == '\r' || ch == '\t' {
            clean.push(' ');
        } else {
            dropped += 1;
        }
    }
    if clean.is_empty() {
        return Err("Code 128B requires at least 1 printable ASCII character");
    }

    let n = clean.len();
    let mut modules = Vec::with_capacity(11 * n + 35);
    let mut is_guard = Vec::with_capacity(11 * n + 35);

    push_code128_symbol(&mut modules, &mut is_guard, CODE128_START_B);

    let mut weighted_sum: usize = CODE128_START_B;
    for (i, b) in clean.bytes().enumerate() {
        let val = (b - 32) as usize;
        weighted_sum += (i + 1) * val;
        push_code128_symbol(&mut modules, &mut is_guard, val);
    }

    let checksum = (weighted_sum % 103) as u8;
    push_code128_symbol(&mut modules, &mut is_guard, checksum as usize);

    for &bit in &CODE128_STOP_BITS {
        modules.push(bit);
        is_guard.push(false);
    }

    let note = if dropped > 0 {
        Some(format!("Skipped {dropped} non-ASCII chars"))
    } else {
        None
    };

    Ok(LinearBarcode {
        kind: LinearKind::Code128B,
        modules,
        is_guard,
        human_text: clean,
        checksum,
        note,
    })
}

/// Compute ISO/IEC 15420 EAN-13 modulo-10 check digit from 12 decimal digits (`0..=9`).
pub fn ean13_check_digit(digits12: &[u8; 12]) -> u8 {
    let mut sum: u32 = 0;
    for (i, &d) in digits12.iter().enumerate() {
        let w = if i % 2 == 0 { 1 } else { 3 };
        sum += (d as u32) * w;
    }
    ((10 - (sum % 10)) % 10) as u8
}

#[inline]
const fn ean13_r_code(d: usize) -> u8 {
    (!EAN13_L_CODES[d]) & 0x7F
}

#[inline]
const fn ean13_g_code(d: usize) -> u8 {
    let r = ean13_r_code(d);
    let mut out = 0u8;
    let mut i = 0u8;
    while i < 7 {
        if ((r >> i) & 1) != 0 {
            out |= 1 << (6 - i);
        }
        i += 1;
    }
    out
}

fn push_bits7(modules: &mut Vec<bool>, is_guard: &mut Vec<bool>, pat: u8) {
    for shift in (0..7).rev() {
        modules.push(((pat >> shift) & 1) != 0);
        is_guard.push(false);
    }
}

/// Encode 12-digit (or 13-digit) input into ISO/IEC 15420 95-module EAN-13 barcode.
/// Non-digit characters are ignored; fewer than 12 digits are right-padded with `'0'`;
/// 13th check digit is always computed via modulo-10 (mismatch noted if 13 digits given).
pub fn encode_ean13(input: &str) -> Result<LinearBarcode, &'static str> {
    let raw_digits: Vec<u8> = input
        .bytes()
        .filter(|b| b.is_ascii_digit())
        .map(|b| b - b'0')
        .collect();
    if raw_digits.is_empty() {
        return Err("EAN-13 requires numeric digits (12-digit GTIN base)");
    }

    let mut d12 = [0u8; 12];
    let copy_n = raw_digits.len().min(12);
    d12[..copy_n].copy_from_slice(&raw_digits[..copy_n]);
    let check = ean13_check_digit(&d12);

    let note = if raw_digits.len() < 12 {
        Some(format!("Zero-padded {} -> 12 digits + chk {}", raw_digits.len(), check))
    } else if raw_digits.len() >= 13 && raw_digits[12] != check {
        Some(format!("Check digit corrected {} -> {}", raw_digits[12], check))
    } else {
        None
    };

    let mut modules = Vec::with_capacity(95);
    let mut is_guard = Vec::with_capacity(95);

    // Left guard: 101 (3 modules)
    for &b in &[true, false, true] {
        modules.push(b);
        is_guard.push(true);
    }

    // Left 6 digits (d[1]..=d[6]) using L/G parity of d[0]
    let parity = EAN13_PARITY[d12[0] as usize];
    for idx in 0..6usize {
        let dig = d12[idx + 1] as usize;
        let pat = if parity[idx] {
            ean13_g_code(dig)
        } else {
            EAN13_L_CODES[dig]
        };
        push_bits7(&mut modules, &mut is_guard, pat);
    }

    // Center guard: 01010 (5 modules)
    for &b in &[false, true, false, true, false] {
        modules.push(b);
        is_guard.push(true);
    }

    // Right 6 digits (d[7]..=d[11] + check) using R-code
    for &d in &d12[7..12] {
        push_bits7(&mut modules, &mut is_guard, ean13_r_code(d as usize));
    }
    push_bits7(&mut modules, &mut is_guard, ean13_r_code(check as usize));

    // Right guard: 101 (3 modules)
    for &b in &[true, false, true] {
        modules.push(b);
        is_guard.push(true);
    }

    let mut human = String::with_capacity(13);
    for &d in &d12 {
        human.push((b'0' + d) as char);
    }
    human.push((b'0' + check) as char);

    Ok(LinearBarcode {
        kind: LinearKind::Ean13,
        modules,
        is_guard,
        human_text: human,
        checksum: check,
        note,
    })
}

/// Independent verifier for Code 128B & EAN-13 bar patterns.
pub fn verify_linear_barcode(bc: &LinearBarcode) -> Result<&'static str, &'static str> {
    match bc.kind {
        LinearKind::Code128B => {
            let expected = 11 * bc.human_text.len() + 35;
            if bc.modules.len() != expected {
                return Err("Code 128B module length mismatch");
            }
            // Verify Start B (first 11 modules) and Stop (last 13 modules)
            let start_b: [bool; 11] = [
                true, true, false, true, false, false, true, false, false, false, false,
            ];
            if bc.modules[..11] != start_b {
                return Err("Code 128B Start B mismatch");
            }
            if bc.modules[bc.modules.len() - 13..] != CODE128_STOP_BITS {
                return Err("Code 128B Stop pattern mismatch");
            }
            Ok("ISO/IEC 15417 Code 128B verified")
        }
        LinearKind::Ean13 => {
            if bc.modules.len() != 95 || bc.human_text.len() != 13 {
                return Err("EAN-13 length must be 95 modules / 13 digits");
            }
            if bc.modules[0..3] != [true, false, true]
                || bc.modules[45..50] != [false, true, false, true, false]
                || bc.modules[92..95] != [true, false, true]
            {
                return Err("EAN-13 guard bar mismatch");
            }
            let mut d12 = [0u8; 12];
            for (i, b) in bc.human_text.bytes().take(12).enumerate() {
                d12[i] = b.saturating_sub(b'0');
            }
            if ean13_check_digit(&d12) != bc.checksum {
                return Err("EAN-13 check digit mismatch");
            }
            Ok("ISO/IEC 15420 EAN-13 verified")
        }
    }
}
