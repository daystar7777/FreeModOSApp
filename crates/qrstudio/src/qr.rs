//! Authentic ISO/IEC 18004 QR Code encoder & self-verifier (pure integer, `no_std + alloc`).
//!
//! Features:
//! - Automatic Version selection (`Versions 1..=10`, `21x21` up to `57x57` modules,
//!   including complete `V1..=V6` coverage and `V7..=V10` with Golay(18,6) version info).
//! - Byte-mode UTF-8 encoding across all 4 ECC levels (`L 7%`, `M 15%`, `Q 25%`, `H 30%`).
//! - GF(256) primitive polynomial `0x11D` Reed-Solomon ECC & multi-block interleaving.
//! - Finder patterns, separators, timing patterns, alignment patterns, dark module,
//!   BCH(15,5) format information with `0x5412` XOR mask, and optimal mask selection
//!   across all 8 masks (`0..=7`) using all 4 ISO/IEC 18004 penalty rules.

use alloc::vec;
use alloc::vec::Vec;

pub const MIN_VERSION: u8 = 1;
pub const MAX_VERSION: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrEcc {
    L,
    M,
    Q,
    H,
}

impl QrEcc {
    pub const ALL: [Self; 4] = [Self::L, Self::M, Self::Q, Self::H];

    pub const fn index(self) -> usize {
        match self {
            Self::L => 0,
            Self::M => 1,
            Self::Q => 2,
            Self::H => 3,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::L,
            1 => Self::M,
            2 => Self::Q,
            _ => Self::H,
        }
    }

    /// 2-bit ISO/IEC 18004 format information indicator bits.
    pub const fn format_bits(self) -> u16 {
        match self {
            Self::L => 0b01,
            Self::M => 0b00,
            Self::Q => 0b11,
            Self::H => 0b10,
        }
    }

    pub const fn from_format_bits(bits: u16) -> Self {
        match bits & 0b11 {
            0b01 => Self::L,
            0b00 => Self::M,
            0b11 => Self::Q,
            _ => Self::H,
        }
    }

    pub const fn short_code(self) -> &'static str {
        match self {
            Self::L => "L",
            Self::M => "M",
            Self::Q => "Q",
            Self::H => "H",
        }
    }

    pub const fn pill_label(self) -> &'static str {
        match self {
            Self::L => "L 7%",
            Self::M => "M 15%",
            Self::Q => "Q 25%",
            Self::H => "H 30%",
        }
    }
}

/// ISO/IEC 18004 Table 9 block & codeword parameters for a `(version, ecc)` pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionSpec {
    pub total_codewords: usize,
    pub data_codewords: usize,
    pub ec_per_block: usize,
    pub g1_blocks: usize,
    pub g1_data: usize,
    pub g2_blocks: usize,
    pub g2_data: usize,
}

impl VersionSpec {
    pub const fn max_byte_payload(self, version: u8) -> usize {
        let count_bits = if version >= 10 { 16 } else { 8 };
        let header_bits = 4 + count_bits;
        (self.data_codewords * 8).saturating_sub(header_bits) / 8
    }
}

/// Complete ISO/IEC 18004 Table 9 specification for Versions 1..=10 across L, M, Q, H.
pub const fn version_spec(version: u8, ecc: QrEcc) -> VersionSpec {
    const TABLE: [[VersionSpec; 4]; 10] = [
        // Version 1 (21x21, 26 codewords)
        [
            VersionSpec { total_codewords: 26, data_codewords: 19, ec_per_block: 7, g1_blocks: 1, g1_data: 19, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 26, data_codewords: 16, ec_per_block: 10, g1_blocks: 1, g1_data: 16, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 26, data_codewords: 13, ec_per_block: 13, g1_blocks: 1, g1_data: 13, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 26, data_codewords: 9, ec_per_block: 17, g1_blocks: 1, g1_data: 9, g2_blocks: 0, g2_data: 0 },
        ],
        // Version 2 (25x25, 44 codewords)
        [
            VersionSpec { total_codewords: 44, data_codewords: 34, ec_per_block: 10, g1_blocks: 1, g1_data: 34, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 44, data_codewords: 28, ec_per_block: 16, g1_blocks: 1, g1_data: 28, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 44, data_codewords: 22, ec_per_block: 22, g1_blocks: 1, g1_data: 22, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 44, data_codewords: 16, ec_per_block: 28, g1_blocks: 1, g1_data: 16, g2_blocks: 0, g2_data: 0 },
        ],
        // Version 3 (29x29, 70 codewords)
        [
            VersionSpec { total_codewords: 70, data_codewords: 55, ec_per_block: 15, g1_blocks: 1, g1_data: 55, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 70, data_codewords: 44, ec_per_block: 26, g1_blocks: 1, g1_data: 44, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 70, data_codewords: 34, ec_per_block: 18, g1_blocks: 2, g1_data: 17, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 70, data_codewords: 26, ec_per_block: 22, g1_blocks: 2, g1_data: 13, g2_blocks: 0, g2_data: 0 },
        ],
        // Version 4 (33x33, 100 codewords)
        [
            VersionSpec { total_codewords: 100, data_codewords: 80, ec_per_block: 20, g1_blocks: 1, g1_data: 80, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 100, data_codewords: 64, ec_per_block: 18, g1_blocks: 2, g1_data: 32, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 100, data_codewords: 48, ec_per_block: 26, g1_blocks: 2, g1_data: 24, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 100, data_codewords: 36, ec_per_block: 16, g1_blocks: 4, g1_data: 9, g2_blocks: 0, g2_data: 0 },
        ],
        // Version 5 (37x37, 134 codewords)
        [
            VersionSpec { total_codewords: 134, data_codewords: 108, ec_per_block: 26, g1_blocks: 1, g1_data: 108, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 134, data_codewords: 86, ec_per_block: 24, g1_blocks: 2, g1_data: 43, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 134, data_codewords: 62, ec_per_block: 18, g1_blocks: 2, g1_data: 15, g2_blocks: 2, g2_data: 16 },
            VersionSpec { total_codewords: 134, data_codewords: 46, ec_per_block: 22, g1_blocks: 2, g1_data: 11, g2_blocks: 2, g2_data: 12 },
        ],
        // Version 6 (41x41, 172 codewords)
        [
            VersionSpec { total_codewords: 172, data_codewords: 136, ec_per_block: 18, g1_blocks: 2, g1_data: 68, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 172, data_codewords: 108, ec_per_block: 16, g1_blocks: 4, g1_data: 27, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 172, data_codewords: 76, ec_per_block: 24, g1_blocks: 4, g1_data: 19, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 172, data_codewords: 60, ec_per_block: 28, g1_blocks: 4, g1_data: 15, g2_blocks: 0, g2_data: 0 },
        ],
        // Version 7 (45x45, 196 codewords)
        [
            VersionSpec { total_codewords: 196, data_codewords: 156, ec_per_block: 20, g1_blocks: 2, g1_data: 78, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 196, data_codewords: 124, ec_per_block: 18, g1_blocks: 4, g1_data: 31, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 196, data_codewords: 88, ec_per_block: 18, g1_blocks: 2, g1_data: 14, g2_blocks: 4, g2_data: 15 },
            VersionSpec { total_codewords: 196, data_codewords: 66, ec_per_block: 26, g1_blocks: 4, g1_data: 13, g2_blocks: 1, g2_data: 14 },
        ],
        // Version 8 (49x49, 242 codewords)
        [
            VersionSpec { total_codewords: 242, data_codewords: 194, ec_per_block: 24, g1_blocks: 2, g1_data: 97, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 242, data_codewords: 154, ec_per_block: 22, g1_blocks: 2, g1_data: 38, g2_blocks: 2, g2_data: 39 },
            VersionSpec { total_codewords: 242, data_codewords: 110, ec_per_block: 22, g1_blocks: 4, g1_data: 18, g2_blocks: 2, g2_data: 19 },
            VersionSpec { total_codewords: 242, data_codewords: 86, ec_per_block: 26, g1_blocks: 4, g1_data: 14, g2_blocks: 2, g2_data: 15 },
        ],
        // Version 9 (53x53, 292 codewords)
        [
            VersionSpec { total_codewords: 292, data_codewords: 232, ec_per_block: 30, g1_blocks: 2, g1_data: 116, g2_blocks: 0, g2_data: 0 },
            VersionSpec { total_codewords: 292, data_codewords: 182, ec_per_block: 22, g1_blocks: 3, g1_data: 36, g2_blocks: 2, g2_data: 37 },
            VersionSpec { total_codewords: 292, data_codewords: 132, ec_per_block: 20, g1_blocks: 4, g1_data: 16, g2_blocks: 4, g2_data: 17 },
            VersionSpec { total_codewords: 292, data_codewords: 100, ec_per_block: 24, g1_blocks: 4, g1_data: 12, g2_blocks: 4, g2_data: 13 },
        ],
        // Version 10 (57x57, 346 codewords)
        [
            VersionSpec { total_codewords: 346, data_codewords: 274, ec_per_block: 18, g1_blocks: 2, g1_data: 68, g2_blocks: 2, g2_data: 69 },
            VersionSpec { total_codewords: 346, data_codewords: 216, ec_per_block: 26, g1_blocks: 4, g1_data: 43, g2_blocks: 1, g2_data: 44 },
            VersionSpec { total_codewords: 346, data_codewords: 154, ec_per_block: 24, g1_blocks: 6, g1_data: 19, g2_blocks: 2, g2_data: 20 },
            VersionSpec { total_codewords: 346, data_codewords: 122, ec_per_block: 28, g1_blocks: 6, g1_data: 15, g2_blocks: 2, g2_data: 16 },
        ],
    ];
    let v = if version < MIN_VERSION {
        MIN_VERSION
    } else if version > MAX_VERSION {
        MAX_VERSION
    } else {
        version
    };
    let idx = (v - 1) as usize;
    TABLE[idx][ecc.index()]
}

/// Alignment pattern center coordinates (ISO/IEC 18004 Annex E) for Versions 1..=10.
pub fn alignment_centers(version: u8) -> &'static [usize] {
    match version {
        1 => &[],
        2 => &[6, 18],
        3 => &[6, 22],
        4 => &[6, 26],
        5 => &[6, 30],
        6 => &[6, 34],
        7 => &[6, 22, 38],
        8 => &[6, 24, 42],
        9 => &[6, 26, 46],
        10 => &[6, 28, 50],
        _ => &[],
    }
}

/// Multiplication in GF(2^8) with QR primitive polynomial `x^8 + x^4 + x^3 + x^2 + 1` (`0x11D`).
#[inline]
pub fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut acc: u8 = 0;
    for _ in 0..8 {
        if (b & 1) != 0 {
            acc ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    acc
}

/// Compute `alpha^exp` in GF(256) where `alpha = 2`.
#[cfg(test)]
pub fn gf_pow_alpha(exp: usize) -> u8 {
    let mut v: u8 = 1;
    for _ in 0..exp {
        v = gf_mul(v, 2);
    }
    v
}

/// Build monic Reed-Solomon generator polynomial `prod_{i=0..ec_len}(x + alpha^i)`.
/// Returns coefficients in descending degree order, length `ec_len + 1`, with `poly[0] == 1`.
pub fn rs_generator_poly(ec_len: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    let mut root: u8 = 1;
    for _ in 0..ec_len {
        let mut next = vec![0u8; poly.len() + 1];
        for (i, &c) in poly.iter().enumerate() {
            next[i] ^= c;
            next[i + 1] ^= gf_mul(c, root);
        }
        poly = next;
        root = gf_mul(root, 2);
    }
    poly
}

/// Compute `ec_len` GF(256) Reed-Solomon error-correction codewords for `data`.
pub fn rs_compute_ec(data: &[u8], ec_len: usize) -> Vec<u8> {
    if ec_len == 0 {
        return Vec::new();
    }
    let gen = rs_generator_poly(ec_len);
    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        for i in 0..ec_len - 1 {
            rem[i] = rem[i + 1] ^ gf_mul(gen[i + 1], factor);
        }
        rem[ec_len - 1] = gf_mul(gen[ec_len], factor);
    }
    rem
}

/// Evaluate polynomial `coeffs` (descending degree) at `x` in GF(256) via Horner's method.
pub fn rs_eval_poly(coeffs: &[u8], x: u8) -> u8 {
    let mut acc: u8 = 0;
    for &c in coeffs {
        acc = gf_mul(acc, x) ^ c;
    }
    acc
}

/// Compute 15-bit BCH(15,5) QR format information word XORed with `0x5412`.
pub const fn format_info_bits(ecc: QrEcc, mask: u8) -> u16 {
    let data = (ecc.format_bits() << 3) | ((mask as u16) & 0b111);
    let mut rem = data << 10;
    let mut shift: i32 = 4;
    while shift >= 0 {
        if (rem & (1u16 << (shift as u32 + 10))) != 0 {
            rem ^= 0x537u16 << (shift as u32);
        }
        shift -= 1;
    }
    ((data << 10) | rem) ^ 0x5412
}

/// Compute 18-bit Golay(18,6) QR version information word for Versions 7..=10.
pub const fn version_info_bits(version: u8) -> u32 {
    let data = (version as u32) & 0x3F;
    let mut rem = data << 12;
    let mut shift: i32 = 5;
    while shift >= 0 {
        if (rem & (1u32 << (shift as u32 + 12))) != 0 {
            rem ^= 0x1F25u32 << (shift as u32);
        }
        shift -= 1;
    }
    (data << 12) | rem
}

/// Evaluate ISO/IEC 18004 mask condition (`0..=7`) at `(row, col)`.
#[inline]
pub const fn mask_condition(mask: u8, row: usize, col: usize) -> bool {
    match mask & 7 {
        0 => (row + col) % 2 == 0,
        1 => row % 2 == 0,
        2 => col % 3 == 0,
        3 => (row + col) % 3 == 0,
        4 => ((row / 2) + (col / 3)) % 2 == 0,
        5 => ((row * col) % 2) + ((row * col) % 3) == 0,
        6 => (((row * col) % 2) + ((row * col) % 3)) % 2 == 0,
        _ => (((row + col) % 2) + ((row * col) % 3)) % 2 == 0,
    }
}

/// Encoded QR code matrix + full ISO/IEC 18004 metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub version: u8,
    pub size: usize,
    pub ecc: QrEcc,
    pub mask: u8,
    pub penalty: u32,
    pub data_bytes: usize,
    pub capacity_bytes: usize,
    /// Row-major `size * size` boolean dark modules (`true` = dark/ink, `false` = light/bg).
    pub modules: Vec<bool>,
    /// Row-major `size * size` function module mask (finders, separators, timing, alignment, format, dark, version).
    pub is_function: Vec<bool>,
}

impl QrMatrix {
    #[inline]
    pub fn get(&self, row: usize, col: usize) -> bool {
        self.modules[row * self.size + col]
    }

    #[inline]
    pub fn is_finder_module(&self, row: usize, col: usize) -> bool {
        let s = self.size;
        (row < 7 && col < 7)
            || (row < 7 && col + 7 >= s)
            || (row + 7 >= s && col < 7)
    }
}

/// Select the smallest QR Version (`1..=10`) that fits `payload_len` UTF-8 bytes at `ecc`.
pub fn select_version(payload_len: usize, ecc: QrEcc) -> Result<u8, &'static str> {
    for v in MIN_VERSION..=MAX_VERSION {
        let spec = version_spec(v, ecc);
        if payload_len <= spec.max_byte_payload(v) {
            return Ok(v);
        }
    }
    Err("Payload exceeds QR Version 10 capacity for selected ECC")
}

/// Encode UTF-8 bytes into an ISO/IEC 18004 Byte-mode QR code with automatic Version
/// selection (`1..=10`) and optimal mask selection across all 8 masks (`0..=7`).
pub fn encode_qr(payload: &[u8], ecc: QrEcc) -> Result<QrMatrix, &'static str> {
    let version = select_version(payload.len(), ecc)?;
    encode_qr_version(payload, version, ecc)
}

/// Encode UTF-8 bytes into a specific QR `version` (`1..=10`) and `ecc`.
pub fn encode_qr_version(payload: &[u8], version: u8, ecc: QrEcc) -> Result<QrMatrix, &'static str> {
    if !(MIN_VERSION..=MAX_VERSION).contains(&version) {
        return Err("Unsupported QR version");
    }
    let spec = version_spec(version, ecc);
    let capacity = spec.max_byte_payload(version);
    if payload.len() > capacity {
        return Err("Payload exceeds version capacity");
    }

    // 1. Build Byte-mode bit stream: mode (0100) + char count (8 or 16 bits) + payload + terminator + pad
    let data_codewords = build_byte_mode_codewords(payload, version, spec.data_codewords);

    // 2. Split into Group 1 & Group 2 blocks, compute GF(256) Reed-Solomon EC, and interleave
    let final_codewords = build_interleaved_codewords(&data_codewords, spec);

    // 3. Build base matrix with all function patterns placed
    let size = 17 + 4 * (version as usize);
    let mut base_modules = vec![false; size * size];
    let mut is_func = vec![false; size * size];
    place_function_patterns(version, size, &mut base_modules, &mut is_func);

    // 4. Place data + EC bits in standard right-to-left 2-column zigzag order
    place_codewords(size, &final_codewords, &mut base_modules, &is_func);

    // 5. Evaluate all 8 mask patterns (writing format info for each mask) and pick lowest penalty
    let mut best_mask: u8 = 0;
    let mut best_penalty: u32 = u32::MAX;
    let mut best_modules: Vec<bool> = Vec::new();

    for mask in 0..8u8 {
        let mut trial = base_modules.clone();
        for r in 0..size {
            for c in 0..size {
                let idx = r * size + c;
                if !is_func[idx] && mask_condition(mask, r, c) {
                    trial[idx] = !trial[idx];
                }
            }
        }
        write_format_bits(size, ecc, mask, &mut trial);
        let pen = compute_penalty(size, &trial);
        if pen < best_penalty {
            best_penalty = pen;
            best_mask = mask;
            best_modules = trial;
        }
    }

    Ok(QrMatrix {
        version,
        size,
        ecc,
        mask: best_mask,
        penalty: best_penalty,
        data_bytes: payload.len(),
        capacity_bytes: capacity,
        modules: best_modules,
        is_function: is_func,
    })
}

fn push_bits(buf: &mut Vec<u8>, cur_byte: &mut u8, bit_count: &mut u8, val: u32, width: u8) {
    for shift in (0..width).rev() {
        *cur_byte = (*cur_byte << 1) | (((val >> shift) & 1) as u8);
        *bit_count += 1;
        if *bit_count == 8 {
            buf.push(*cur_byte);
            *cur_byte = 0;
            *bit_count = 0;
        }
    }
}

fn build_byte_mode_codewords(payload: &[u8], version: u8, data_cw_count: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(data_cw_count);
    let mut cur_byte = 0u8;
    let mut bit_count = 0u8;

    // Mode indicator: Byte mode = 0b0100 (4 bits)
    push_bits(&mut out, &mut cur_byte, &mut bit_count, 0b0100, 4);

    // Character count indicator: 8 bits for V1..=9, 16 bits for V10..=26
    let count_bits = if version >= 10 { 16 } else { 8 };
    push_bits(
        &mut out,
        &mut cur_byte,
        &mut bit_count,
        payload.len() as u32,
        count_bits,
    );

    // Payload bytes
    for &b in payload {
        push_bits(&mut out, &mut cur_byte, &mut bit_count, b as u32, 8);
    }

    // Terminator: up to 4 zero bits, capped by remaining data bit capacity
    let cap_bits = data_cw_count * 8;
    let used_bits = out.len() * 8 + bit_count as usize;
    let term_bits = cap_bits.saturating_sub(used_bits).min(4) as u8;
    if term_bits > 0 {
        push_bits(&mut out, &mut cur_byte, &mut bit_count, 0, term_bits);
    }

    // Pad to next byte boundary with zero bits
    if bit_count > 0 {
        let pad = 8 - bit_count;
        push_bits(&mut out, &mut cur_byte, &mut bit_count, 0, pad);
    }

    // Alternating pad codewords 0xEC, 0x11
    let mut toggle = false;
    while out.len() < data_cw_count {
        out.push(if toggle { 0x11 } else { 0xEC });
        toggle = !toggle;
    }
    out
}

fn build_interleaved_codewords(data: &[u8], spec: VersionSpec) -> Vec<u8> {
    let total_blocks = spec.g1_blocks + spec.g2_blocks;
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(total_blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(total_blocks);

    let mut offset = 0usize;
    for _ in 0..spec.g1_blocks {
        let slice = &data[offset..offset + spec.g1_data];
        offset += spec.g1_data;
        ec_blocks.push(rs_compute_ec(slice, spec.ec_per_block));
        data_blocks.push(slice);
    }
    for _ in 0..spec.g2_blocks {
        let slice = &data[offset..offset + spec.g2_data];
        offset += spec.g2_data;
        ec_blocks.push(rs_compute_ec(slice, spec.ec_per_block));
        data_blocks.push(slice);
    }

    let mut out = Vec::with_capacity(spec.total_codewords);
    let max_data = if spec.g2_blocks > 0 {
        spec.g2_data
    } else {
        spec.g1_data
    };
    for i in 0..max_data {
        for blk in &data_blocks {
            if i < blk.len() {
                out.push(blk[i]);
            }
        }
    }
    for i in 0..spec.ec_per_block {
        for ec in &ec_blocks {
            out.push(ec[i]);
        }
    }
    out
}

fn set_func(size: usize, modules: &mut [bool], is_func: &mut [bool], r: usize, c: usize, dark: bool) {
    let idx = r * size + c;
    modules[idx] = dark;
    is_func[idx] = true;
}

fn place_finder(size: usize, modules: &mut [bool], is_func: &mut [bool], top: usize, left: usize) {
    for dr in -1i32..=7 {
        for dc in -1i32..=7 {
            let r = top as i32 + dr;
            let c = left as i32 + dc;
            if r < 0 || c < 0 || r >= size as i32 || c >= size as i32 {
                continue;
            }
            let dark = if (0..=6).contains(&dr) && (0..=6).contains(&dc) {
                let d_edge = (dr - 3).abs().max((dc - 3).abs());
                d_edge != 2
            } else {
                false // 1-module white separator
            };
            set_func(size, modules, is_func, r as usize, c as usize, dark);
        }
    }
}

fn place_alignment(size: usize, modules: &mut [bool], is_func: &mut [bool], cr: usize, cc: usize) {
    for dr in -2i32..=2 {
        for dc in -2i32..=2 {
            let r = (cr as i32 + dr) as usize;
            let c = (cc as i32 + dc) as usize;
            let dist = dr.abs().max(dc.abs());
            let dark = dist != 1;
            set_func(size, modules, is_func, r, c, dark);
        }
    }
}

fn place_function_patterns(version: u8, size: usize, modules: &mut [bool], is_func: &mut [bool]) {
    // 1. Three 7x7 finder patterns + 1-module white separators
    place_finder(size, modules, is_func, 0, 0);
    place_finder(size, modules, is_func, 0, size - 7);
    place_finder(size, modules, is_func, size - 7, 0);

    // 2. Timing patterns along row 6 and col 6
    for i in 8..(size - 8) {
        let dark = (i % 2) == 0;
        set_func(size, modules, is_func, 6, i, dark);
        set_func(size, modules, is_func, i, 6, dark);
    }

    // 3. Alignment patterns (skip corners overlapping the 3 finder patterns)
    let centers = alignment_centers(version);
    for (ri, &cr) in centers.iter().enumerate() {
        for (ci, &cc) in centers.iter().enumerate() {
            let overlaps_finder = (ri == 0 && ci == 0)
                || (ri == 0 && ci + 1 == centers.len())
                || (ri + 1 == centers.len() && ci == 0);
            if !overlaps_finder {
                place_alignment(size, modules, is_func, cr, cc);
            }
        }
    }

    // 4. Reserve format information modules (written per mask) + fixed dark module
    for i in 0..=8 {
        if i != 6 {
            is_func[8 * size + i] = true;
            is_func[i * size + 8] = true;
        }
    }
    for i in 0..8 {
        is_func[8 * size + (size - 1 - i)] = true;
    }
    for i in 0..7 {
        is_func[(size - 1 - i) * size + 8] = true;
    }
    // Fixed dark module at (4*version + 9, 8) == (size - 8, 8)
    set_func(size, modules, is_func, size - 8, 8, true);

    // 5. Version information blocks for Version >= 7
    if version >= 7 {
        let vbits = version_info_bits(version);
        for i in 0..18usize {
            let dark = ((vbits >> i) & 1) != 0;
            let a = i / 3;
            let b = size - 11 + (i % 3);
            set_func(size, modules, is_func, a, b, dark); // top-right 6x3
            set_func(size, modules, is_func, b, a, dark); // bottom-left 3x6
        }
    }
}

fn write_format_bits(size: usize, ecc: QrEcc, mask: u8, modules: &mut [bool]) {
    let bits = format_info_bits(ecc, mask);

    // Copy 1: around top-left finder
    // Bit 0 (LSB) at (0, 8) .. Bit 5 at (5, 8), Bit 6 at (7, 8), Bit 7 at (8, 8),
    // Bit 8 at (8, 7), Bit 9 at (8, 5) .. Bit 14 (MSB) at (8, 0).
    for i in 0..6usize {
        modules[i * size + 8] = ((bits >> i) & 1) != 0;
    }
    modules[7 * size + 8] = ((bits >> 6) & 1) != 0;
    modules[8 * size + 8] = ((bits >> 7) & 1) != 0;
    modules[8 * size + 7] = ((bits >> 8) & 1) != 0;
    for i in 9..15usize {
        modules[8 * size + (14 - i)] = ((bits >> i) & 1) != 0;
    }

    // Copy 2: top-right row 8 (bits 0..8) & bottom-left col 8 (bits 8..15)
    for i in 0..8usize {
        modules[8 * size + (size - 1 - i)] = ((bits >> i) & 1) != 0;
    }
    for i in 8..15usize {
        modules[(size - 15 + i) * size + 8] = ((bits >> i) & 1) != 0;
    }
    // Fixed dark module
    modules[(size - 8) * size + 8] = true;
}

fn place_codewords(size: usize, codewords: &[u8], modules: &mut [bool], is_func: &[bool]) {
    let total_bits = codewords.len() * 8;
    let mut bit_idx = 0usize;
    let mut col: i32 = size as i32 - 1;
    let mut upward = true;

    while col > 0 {
        if col == 6 {
            col -= 1; // Skip vertical timing column
        }
        for step in 0..size {
            let row = if upward { size - 1 - step } else { step };
            for dx in 0..2i32 {
                let c = (col - dx) as usize;
                let idx = row * size + c;
                if !is_func[idx] {
                    let dark = if bit_idx < total_bits {
                        let byte = codewords[bit_idx / 8];
                        ((byte >> (7 - (bit_idx % 8))) & 1) != 0
                    } else {
                        false // remainder bits are 0 before masking
                    };
                    modules[idx] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        col -= 2;
    }
}

/// Evaluate all 4 ISO/IEC 18004 Section 7.8.2 penalty rules (100% pure integer).
pub fn compute_penalty(size: usize, modules: &[bool]) -> u32 {
    let mut penalty: u32 = 0;

    // Rule 1: Adjacent runs of >= 5 identical modules in rows & columns -> 3 + (run - 5)
    // Rule 3: Finder-like 11-module patterns 10111010000 or 00001011101 -> +40 each
    const PAT_A: u16 = 0b101_1101_0000;
    const PAT_B: u16 = 0b000_0101_1101;
    const MASK_11: u16 = 0x07FF;

    for r in 0..size {
        let mut run_color = modules[r * size];
        let mut run_len: u32 = 1;
        let mut shift: u16 = if run_color { 1 } else { 0 };
        for c in 1..size {
            let cur = modules[r * size + c];
            if cur == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    penalty += run_len - 2;
                }
                run_color = cur;
                run_len = 1;
            }
            shift = ((shift << 1) | u16::from(cur)) & MASK_11;
            if c >= 10 && (shift == PAT_A || shift == PAT_B) {
                penalty += 40;
            }
        }
        if run_len >= 5 {
            penalty += run_len - 2;
        }
    }

    for c in 0..size {
        let mut run_color = modules[c];
        let mut run_len: u32 = 1;
        let mut shift: u16 = if run_color { 1 } else { 0 };
        for r in 1..size {
            let cur = modules[r * size + c];
            if cur == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    penalty += run_len - 2;
                }
                run_color = cur;
                run_len = 1;
            }
            shift = ((shift << 1) | u16::from(cur)) & MASK_11;
            if r >= 10 && (shift == PAT_A || shift == PAT_B) {
                penalty += 40;
            }
        }
        if run_len >= 5 {
            penalty += run_len - 2;
        }
    }

    // Rule 2: Every 2x2 uniform block -> +3
    for r in 0..(size - 1) {
        let row0 = r * size;
        let row1 = (r + 1) * size;
        for c in 0..(size - 1) {
            let v = modules[row0 + c];
            if modules[row0 + c + 1] == v
                && modules[row1 + c] == v
                && modules[row1 + c + 1] == v
            {
                penalty += 3;
            }
        }
    }

    // Rule 4: Dark/light balance in 5% steps from 50% (exact pure integer math)
    let total = (size * size) as u32;
    let dark = modules.iter().filter(|&&m| m).count() as u32;
    let diff = (dark * 20).abs_diff(total * 10);
    let k = diff.saturating_sub(1) / total;
    penalty += k * 10;

    penalty
}

/// Independent ISO/IEC 18004 matrix self-verifier: reads back format bits, unmasks
/// zigzag codewords, checks GF(256) Reed-Solomon syndromes == 0 for every block,
/// and decodes the Byte-mode payload directly from the rendered module matrix!
pub fn verify_qr_matrix(qr: &QrMatrix) -> Result<Vec<u8>, &'static str> {
    let size = qr.size;
    if size != 17 + 4 * (qr.version as usize) || qr.modules.len() != size * size {
        return Err("Invalid QR dimensions");
    }

    // 1. Verify all 3 finder patterns + 1-module white separators
    for &(tr, tc) in &[(0usize, 0usize), (0, size - 7), (size - 7, 0)] {
        for dr in -1i32..=7 {
            for dc in -1i32..=7 {
                let r = tr as i32 + dr;
                let c = tc as i32 + dc;
                if r < 0 || c < 0 || r >= size as i32 || c >= size as i32 {
                    continue;
                }
                let expected = if (0..=6).contains(&dr) && (0..=6).contains(&dc) {
                    (dr - 3).abs().max((dc - 3).abs()) != 2
                } else {
                    false
                };
                if qr.get(r as usize, c as usize) != expected {
                    return Err("Finder or separator mismatch");
                }
            }
        }
    }

    // 2. Verify timing patterns and fixed dark module
    for i in 8..(size - 8) {
        let expected = (i % 2) == 0;
        if qr.get(6, i) != expected || qr.get(i, 6) != expected {
            return Err("Timing pattern mismatch");
        }
    }
    if !qr.get(size - 8, 8) {
        return Err("Dark module missing");
    }

    // 3. Read both format information copies and verify BCH(15,5)
    let mut fmt1: u16 = 0;
    for i in 0..6usize {
        if qr.get(i, 8) {
            fmt1 |= 1 << i;
        }
    }
    if qr.get(7, 8) {
        fmt1 |= 1 << 6;
    }
    if qr.get(8, 8) {
        fmt1 |= 1 << 7;
    }
    if qr.get(8, 7) {
        fmt1 |= 1 << 8;
    }
    for i in 9..15usize {
        if qr.get(8, 14 - i) {
            fmt1 |= 1 << i;
        }
    }

    let mut fmt2: u16 = 0;
    for i in 0..8usize {
        if qr.get(8, size - 1 - i) {
            fmt2 |= 1 << i;
        }
    }
    for i in 8..15usize {
        if qr.get(size - 15 + i, 8) {
            fmt2 |= 1 << i;
        }
    }
    if fmt1 != fmt2 {
        return Err("Format info copies disagree");
    }
    let expected_fmt = format_info_bits(qr.ecc, qr.mask);
    if fmt1 != expected_fmt {
        return Err("Format info BCH mismatch");
    }

    let unmasked_fmt = fmt1 ^ 0x5412;
    let decoded_ecc = QrEcc::from_format_bits(unmasked_fmt >> 13);
    let decoded_mask = ((unmasked_fmt >> 10) & 0b111) as u8;
    if decoded_ecc != qr.ecc || decoded_mask != qr.mask {
        return Err("Decoded format ECC/mask mismatch");
    }

    // 4. Verify version info blocks if V >= 7
    if qr.version >= 7 {
        let mut v1: u32 = 0;
        let mut v2: u32 = 0;
        for i in 0..18usize {
            let a = i / 3;
            let b = size - 11 + (i % 3);
            if qr.get(a, b) {
                v1 |= 1 << i;
            }
            if qr.get(b, a) {
                v2 |= 1 << i;
            }
        }
        let expected_v = version_info_bits(qr.version);
        if v1 != expected_v || v2 != expected_v {
            return Err("Version info Golay mismatch");
        }
    }

    // 5. Extract and unmask bitstream in zigzag order
    let spec = version_spec(qr.version, qr.ecc);
    let mut codewords = Vec::with_capacity(spec.total_codewords);
    let mut cur_byte: u8 = 0;
    let mut bit_count: u8 = 0;
    let mut col: i32 = size as i32 - 1;
    let mut upward = true;

    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..size {
            let row = if upward { size - 1 - step } else { step };
            for dx in 0..2i32 {
                let c = (col - dx) as usize;
                let idx = row * size + c;
                if !qr.is_function[idx] {
                    let mut bit = qr.modules[idx];
                    if mask_condition(decoded_mask, row, c) {
                        bit = !bit;
                    }
                    cur_byte = (cur_byte << 1) | u8::from(bit);
                    bit_count += 1;
                    if bit_count == 8 {
                        if codewords.len() < spec.total_codewords {
                            codewords.push(cur_byte);
                        }
                        cur_byte = 0;
                        bit_count = 0;
                    }
                }
            }
        }
        upward = !upward;
        col -= 2;
    }

    if codewords.len() != spec.total_codewords {
        return Err("Codeword count mismatch");
    }

    // 6. De-interleave blocks & verify Reed-Solomon syndromes == 0 for every root alpha^0..alpha^{ec-1}
    let total_blocks = spec.g1_blocks + spec.g2_blocks;
    let mut data_blocks: Vec<Vec<u8>> = Vec::with_capacity(total_blocks);
    for b in 0..total_blocks {
        let cap = if b < spec.g1_blocks {
            spec.g1_data
        } else {
            spec.g2_data
        };
        data_blocks.push(Vec::with_capacity(cap + spec.ec_per_block));
    }

    let max_data = if spec.g2_blocks > 0 {
        spec.g2_data
    } else {
        spec.g1_data
    };
    let mut pos = 0usize;
    for i in 0..max_data {
        for (bi, blk) in data_blocks.iter_mut().enumerate() {
            let target_len = if bi < spec.g1_blocks {
                spec.g1_data
            } else {
                spec.g2_data
            };
            if i < target_len {
                blk.push(codewords[pos]);
                pos += 1;
            }
        }
    }
    for _ in 0..spec.ec_per_block {
        for blk in data_blocks.iter_mut() {
            blk.push(codewords[pos]);
            pos += 1;
        }
    }

    for blk in &data_blocks {
        let mut root: u8 = 1;
        for _ in 0..spec.ec_per_block {
            if rs_eval_poly(blk, root) != 0 {
                return Err("Reed-Solomon syndrome non-zero");
            }
            root = gf_mul(root, 2);
        }
    }

    // 7. Concatenate data codewords and decode Byte-mode UTF-8 payload
    let mut data_stream = Vec::with_capacity(spec.data_codewords);
    for (bi, blk) in data_blocks.iter().enumerate() {
        let dlen = if bi < spec.g1_blocks {
            spec.g1_data
        } else {
            spec.g2_data
        };
        data_stream.extend_from_slice(&blk[..dlen]);
    }

    let read_bits = |stream: &[u8], bit_pos: &mut usize, count: usize| -> Result<u32, &'static str> {
        if *bit_pos + count > stream.len() * 8 {
            return Err("Truncated bit stream");
        }
        let mut v: u32 = 0;
        for _ in 0..count {
            let b = (stream[*bit_pos / 8] >> (7 - (*bit_pos % 8))) & 1;
            v = (v << 1) | (b as u32);
            *bit_pos += 1;
        }
        Ok(v)
    };

    let mut bp = 0usize;
    let mode = read_bits(&data_stream, &mut bp, 4)?;
    if mode != 0b0100 {
        return Err("Expected Byte mode indicator 0100");
    }
    let count_bits = if qr.version >= 10 { 16 } else { 8 };
    let byte_len = read_bits(&data_stream, &mut bp, count_bits)? as usize;
    let mut decoded = Vec::with_capacity(byte_len);
    for _ in 0..byte_len {
        decoded.push(read_bits(&data_stream, &mut bp, 8)? as u8);
    }

    Ok(decoded)
}
