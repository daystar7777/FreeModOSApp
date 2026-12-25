//! Stack-safe IEEE CRC32, Adler-32, RFC 1951 raw Deflate / Inflate, and RFC 1950 Zlib.
//!
//! Uses only heap `Vec` buffers (~16 KiB hash table on heap, <512 B stack) so it NEVER
//! overflows FreeModOS's 64 KiB bare-metal user stack.

use alloc::{format, string::String, vec, vec::Vec};

/// Standard IEEE 802.3 CRC32 (table-free bitwise/nibble or compact table on stack = 64 B).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

/// Standard RFC 1950 Adler-32 checksum.
pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for chunk in data.chunks(5552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= MOD;
        s2 %= MOD;
    }
    (s2 << 16) | s1
}

/// Stack-safe RFC 1951 raw Deflate compressor (LZ77 + Fixed Huffman).
pub fn deflate_raw_heap(input: &[u8]) -> Vec<u8> {
    struct BitWriter {
        out: Vec<u8>,
        acc: u32,
        bits: u8,
    }
    impl BitWriter {
        fn new(cap: usize) -> Self {
            Self {
                out: Vec::with_capacity(cap),
                acc: 0,
                bits: 0,
            }
        }
        #[inline]
        fn push_lsb(&mut self, val: u32, count: u8) {
            self.acc |= (val & ((1u32 << count) - 1)) << self.bits;
            self.bits += count;
            while self.bits >= 8 {
                self.out.push((self.acc & 0xFF) as u8);
                self.acc >>= 8;
                self.bits -= 8;
            }
        }
        #[inline]
        fn push_huff(&mut self, code: u16, len: u8) {
            let mut rev = 0u32;
            for i in 0..len {
                if (code >> (len - 1 - i)) & 1 != 0 {
                    rev |= 1u32 << i;
                }
            }
            self.push_lsb(rev, len);
        }
        #[inline]
        fn emit_lit(&mut self, sym: u16) {
            if sym <= 143 {
                self.push_huff(0x30 + sym, 8);
            } else if sym <= 255 {
                self.push_huff(0x190 + (sym - 144), 9);
            } else if sym <= 279 {
                self.push_huff(sym - 256, 7);
            } else {
                self.push_huff(0xC0 + (sym - 280), 8);
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.bits > 0 {
                self.out.push((self.acc & 0xFF) as u8);
            }
            self.out
        }
    }

    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    let mut bw = BitWriter::new(input.len() / 2 + 16);
    bw.push_lsb(1, 1); // BFINAL = 1
    bw.push_lsb(1, 2); // BTYPE = 01 (Fixed Huffman)

    let mut head: Vec<u32> = vec![u32::MAX; 4096];
    let n = input.len();
    let mut pos = 0usize;

    let hash3 = |buf: &[u8], i: usize| -> usize {
        let v = ((buf[i] as u32) << 16) ^ ((buf[i + 1] as u32) << 8) ^ (buf[i + 2] as u32);
        ((v.wrapping_mul(0x1E35_A7BD)) >> 20) as usize & 0x0FFF
    };

    while pos < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if pos + 3 <= n {
            let h = hash3(input, pos);
            let prev = head[h];
            head[h] = pos as u32;
            if prev != u32::MAX {
                let p = prev as usize;
                let dist = pos - p;
                if dist > 0 && dist <= 32_768 {
                    let max_l = (n - pos).min(258);
                    let mut l = 0usize;
                    while l < max_l && input[p + l] == input[pos + l] {
                        l += 1;
                    }
                    if l >= 3 {
                        best_len = l;
                        best_dist = dist;
                    }
                }
            }
        }
        if best_len >= 3 {
            let mut li = 28usize;
            while li > 0 && (best_len as u16) < LEN_BASE[li] {
                li -= 1;
            }
            bw.emit_lit(257 + li as u16);
            if LEN_EXTRA[li] > 0 {
                bw.push_lsb((best_len as u16 - LEN_BASE[li]) as u32, LEN_EXTRA[li]);
            }
            let mut di = 29usize;
            while di > 0 && (best_dist as u16) < DIST_BASE[di] {
                di -= 1;
            }
            bw.push_huff(di as u16, 5);
            if DIST_EXTRA[di] > 0 {
                bw.push_lsb((best_dist as u16 - DIST_BASE[di]) as u32, DIST_EXTRA[di]);
            }
            let end = (pos + best_len).min(n.saturating_sub(2));
            for k in (pos + 1)..end {
                let h = hash3(input, k);
                head[h] = k as u32;
            }
            pos += best_len;
        } else {
            bw.emit_lit(input[pos] as u16);
            pos += 1;
        }
    }

    bw.emit_lit(256); // EOB
    bw.finish()
}

/// Stack-safe RFC 1950 Zlib stream (2-byte header + raw Deflate + 4-byte Adler-32).
pub fn zlib_compress_heap(input: &[u8]) -> Vec<u8> {
    let raw = deflate_raw_heap(input);
    let mut out = Vec::with_capacity(raw.len() + 6);
    out.push(0x78); // CMF: Deflate, 32 KiB window
    out.push(0x9C); // FLG: default level, FCHECK valid (0x789C % 31 == 0)
    out.extend_from_slice(&raw);
    out.extend_from_slice(&adler32(input).to_be_bytes());
    out
}

/// Bounded raw RFC 1951 Inflate via `miniz_oxide` (heap-allocated output, safe on 64 KiB stack).
pub fn inflate_raw(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(input, max_out)
        .map_err(|e| format!("inflate error: {e:?}"))
}

/// Bounded RFC 1950 Zlib decompression via `miniz_oxide`.
pub fn zlib_decompress(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(input, max_out)
        .map_err(|e| format!("zlib inflate error: {e:?}"))
}
