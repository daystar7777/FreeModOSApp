//! Redis-compatible Bitmap operations on raw byte strings (MSB-first bit numbering per byte,
//! zero-float, `no_std + alloc`).
//!
//! Supports `SETBIT`, `GETBIT`, `BITCOUNT` (BYTE/BIT mode), `BITPOS` (BYTE/BIT mode),
//! and `BITOP` (`AND`, `OR`, `XOR`, `NOT`).

#![deny(clippy::float_arithmetic)]

use alloc::{string::String, vec, vec::Vec};

/// Safety cap for a single bitmap string (1 MiB = 8,388,608 bits).
pub const MAX_BITMAP_BYTES: usize = 1024 * 1024;
pub const MAX_BIT_OFFSET: usize = MAX_BITMAP_BYTES * 8 - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitUnit {
    Byte,
    Bit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitOp {
    And,
    Or,
    Xor,
    Not,
}

/// `GETBIT`: bit 0 is MSB (`0x80`) of byte 0 (exact Redis specification).
pub fn get_bit(bytes: &[u8], offset: usize) -> u8 {
    let byte_idx = offset >> 3;
    if byte_idx >= bytes.len() {
        return 0;
    }
    let bit_mask = 0x80u8 >> (offset & 7);
    u8::from((bytes[byte_idx] & bit_mask) != 0)
}

/// `SETBIT`: auto-extends buffer with zeros if needed, returns previous bit (`0` or `1`).
pub fn set_bit(bytes: &mut Vec<u8>, offset: usize, val: u8) -> Result<u8, String> {
    if offset > MAX_BIT_OFFSET {
        return Err(String::from("ERR bit offset is not an integer or out of range"));
    }
    if val > 1 {
        return Err(String::from("ERR bit is not an integer or out of range"));
    }
    let byte_idx = offset >> 3;
    if byte_idx >= bytes.len() {
        bytes.resize(byte_idx + 1, 0);
    }
    let bit_mask = 0x80u8 >> (offset & 7);
    let prev = u8::from((bytes[byte_idx] & bit_mask) != 0);
    if val == 1 {
        bytes[byte_idx] |= bit_mask;
    } else {
        bytes[byte_idx] &= !bit_mask;
    }
    Ok(prev)
}

fn normalize_range(len: i64, start: i64, end: i64) -> Option<(usize, usize)> {
    if len <= 0 {
        return None;
    }
    let mut s = if start < 0 { len + start } else { start };
    let mut e = if end < 0 { len + end } else { end };
    if s < 0 {
        s = 0;
    }
    if e < 0 {
        return None;
    }
    if e >= len {
        e = len - 1;
    }
    if s > e || s >= len {
        return None;
    }
    Some((s as usize, e as usize))
}

/// `BITCOUNT key [start end [BYTE | BIT]]`
pub fn bit_count(bytes: &[u8], range: Option<(i64, i64, BitUnit)>) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    match range {
        None => bytes.iter().map(|b| b.count_ones() as usize).sum(),
        Some((start, end, BitUnit::Byte)) => {
            let Some((s, e)) = normalize_range(bytes.len() as i64, start, end) else {
                return 0;
            };
            bytes[s..=e].iter().map(|b| b.count_ones() as usize).sum()
        }
        Some((start, end, BitUnit::Bit)) => {
            let total_bits = (bytes.len() as i64) * 8;
            let Some((s, e)) = normalize_range(total_bits, start, end) else {
                return 0;
            };
            let mut count = 0usize;
            for bit_idx in s..=e {
                if get_bit(bytes, bit_idx) == 1 {
                    count += 1;
                }
            }
            count
        }
    }
}

/// `BITPOS key bit [start [end [BYTE | BIT]]]`
pub fn bit_pos(
    bytes: &[u8],
    target_bit: u8,
    start: Option<i64>,
    end: Option<i64>,
    unit: BitUnit,
) -> i64 {
    if bytes.is_empty() {
        return if target_bit == 0 { 0 } else { -1 };
    }
    let end_given = end.is_some();
    match unit {
        BitUnit::Byte => {
            let len = bytes.len() as i64;
            let s_in = start.unwrap_or(0);
            let e_in = end.unwrap_or(len - 1);
            let Some((s, e)) = normalize_range(len, s_in, e_in) else {
                return -1;
            };
            for byte_idx in s..=e {
                let b = bytes[byte_idx];
                if target_bit == 1 && b != 0 {
                    return (byte_idx * 8 + b.leading_zeros() as usize) as i64;
                }
                if target_bit == 0 && b != 0xFF {
                    return (byte_idx * 8 + (!b).leading_zeros() as usize) as i64;
                }
            }
            // Per Redis spec: searching for 0 without explicit end returns first bit past end
            if target_bit == 0 && !end_given {
                (bytes.len() * 8) as i64
            } else {
                -1
            }
        }
        BitUnit::Bit => {
            let total_bits = (bytes.len() as i64) * 8;
            let s_in = start.unwrap_or(0);
            let e_in = end.unwrap_or(total_bits - 1);
            let Some((s, e)) = normalize_range(total_bits, s_in, e_in) else {
                return -1;
            };
            for bit_idx in s..=e {
                if get_bit(bytes, bit_idx) == target_bit {
                    return bit_idx as i64;
                }
            }
            -1
        }
    }
}

/// `BITOP AND|OR|XOR|NOT destkey key [key ...]`
pub fn bit_op(op: BitOp, inputs: &[&[u8]]) -> Result<Vec<u8>, String> {
    if op == BitOp::Not {
        if inputs.len() != 1 {
            return Err(String::from("ERR BITOP NOT must be called with a single source key."));
        }
        return Ok(inputs[0].iter().map(|b| !b).collect());
    }
    let max_len = inputs.iter().map(|s| s.len()).max().unwrap_or(0);
    if max_len == 0 {
        return Ok(Vec::new());
    }
    let mut out = vec![0u8; max_len];
    for (i, slot) in out.iter_mut().enumerate() {
        let mut acc = inputs.first().and_then(|s| s.get(i).copied()).unwrap_or(0);
        for src in inputs.iter().skip(1) {
            let b = src.get(i).copied().unwrap_or(0);
            match op {
                BitOp::And => acc &= b,
                BitOp::Or => acc |= b,
                BitOp::Xor => acc ^= b,
                BitOp::Not => unreachable!(),
            }
        }
        *slot = acc;
    }
    Ok(out)
}
