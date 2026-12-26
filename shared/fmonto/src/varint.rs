//! Canonical LEB128 varint encoding/decoding and bounds-checked zero-panic byte `Reader`
//! (`FORMAT.ko.md` §2).

use alloc::vec::Vec;

/// Error raised when decoding malformed or truncated serialized bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError(pub &'static str);

/// Encodes `n` as canonical unsigned LEB128 into `out`.
#[inline]
pub fn encode_varint(mut n: u64, out: &mut Vec<u8>) {
    while n > 127 {
        out.push(((n as u8) & 0x7F) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// Returns the encoded byte length of `n` as canonical LEB128 (1..=10).
#[inline]
pub const fn varint_len(mut n: u64) -> usize {
    let mut len = 1;
    while n > 127 {
        n >>= 7;
        len += 1;
    }
    len
}

/// Decodes a canonical unsigned 64-bit LEB128 integer, returning `(value, bytes_consumed)`.
/// Rejects truncated sequences, overlong encodings (non-minimal trailing zero byte), and
/// values exceeding `u64::MAX` (e.g. 10th byte > 1).
#[inline]
pub fn decode_varint(bytes: &[u8]) -> Result<(u64, usize), DecodeError> {
    let mut n: u64 = 0;
    let mut shift: u32 = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let low = u64::from(b & 0x7F);
        if shift == 63 && b > 1 {
            return Err(DecodeError("varint overflows u64"));
        }
        n |= low << shift;
        if b < 0x80 {
            if shift > 0 && b == 0 {
                return Err(DecodeError("non-canonical varint"));
            }
            return Ok((n, i + 1));
        }
        shift += 7;
        if shift > 63 {
            return Err(DecodeError("varint too long"));
        }
    }
    Err(DecodeError("truncated varint"))
}

/// Bounds-checked forward-only byte reader. Never panics on untrusted input.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    #[inline]
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    #[inline]
    pub const fn pos(&self) -> usize {
        self.at
    }

    #[inline]
    pub const fn remaining(&self) -> usize {
        self.data.len() - self.at
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.at == self.data.len()
    }

    #[inline]
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self
            .at
            .checked_add(n)
            .ok_or(DecodeError("length overflow"))?;
        if end > self.data.len() {
            return Err(DecodeError("unexpected end of data"));
        }
        let slice = &self.data[self.at..end];
        self.at = end;
        Ok(slice)
    }

    #[inline]
    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    #[inline]
    pub fn u16_le(&mut self) -> Result<u16, DecodeError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    #[inline]
    pub fn u32_le(&mut self) -> Result<u32, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[inline]
    pub fn u64_le(&mut self) -> Result<u64, DecodeError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    #[inline]
    pub fn varint(&mut self) -> Result<u64, DecodeError> {
        let (val, used) = decode_varint(&self.data[self.at..])?;
        self.at += used;
        Ok(val)
    }

    #[inline]
    pub fn varint_usize(&mut self) -> Result<usize, DecodeError> {
        let v = self.varint()?;
        usize::try_from(v).map_err(|_| DecodeError("varint exceeds usize"))
    }

    #[inline]
    pub fn bytes(&mut self) -> Result<&'a [u8], DecodeError> {
        let len = self.varint_usize()?;
        self.take(len)
    }

    #[inline]
    pub fn str(&mut self) -> Result<&'a str, DecodeError> {
        let raw = self.bytes()?;
        core::str::from_utf8(raw).map_err(|_| DecodeError("invalid utf-8"))
    }
}
