//! TotpGuard — Pure integer ISO/IEC 18004 QR Code Matrix Generator (Versions 1–7, ECC-L).
//! Full GF(256) Reed-Solomon error correction (poly 0x11D), multi-block interleaving,
//! finder/alignment/timing/format/version patterns, and 8-mask penalty selection.

use alloc::{vec, vec::Vec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub version: u8,
    pub size: usize,
    /// Row-major `size * size` boolean modules (`true` = dark, `false` = light).
    pub modules: Vec<bool>,
}

impl QrMatrix {
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        if x < self.size && y < self.size {
            self.modules[y * self.size + x]
        } else {
            false
        }
    }
}

#[derive(Clone, Copy)]
struct VersionSpec {
    version: u8,
    size: usize,
    total_data_cw: usize,
    ec_cw_per_block: usize,
    num_blocks: usize,
    data_cw_per_block: usize,
    align_centers: &'static [usize],
}

// ISO/IEC 18004 ECC Level L specs for Versions 1..=7
const VERSION_SPECS: [VersionSpec; 7] = [
    VersionSpec {
        version: 1,
        size: 21,
        total_data_cw: 19,
        ec_cw_per_block: 7,
        num_blocks: 1,
        data_cw_per_block: 19,
        align_centers: &[],
    },
    VersionSpec {
        version: 2,
        size: 25,
        total_data_cw: 34,
        ec_cw_per_block: 10,
        num_blocks: 1,
        data_cw_per_block: 34,
        align_centers: &[6, 18],
    },
    VersionSpec {
        version: 3,
        size: 29,
        total_data_cw: 55,
        ec_cw_per_block: 15,
        num_blocks: 1,
        data_cw_per_block: 55,
        align_centers: &[6, 22],
    },
    VersionSpec {
        version: 4,
        size: 33,
        total_data_cw: 80,
        ec_cw_per_block: 20,
        num_blocks: 1,
        data_cw_per_block: 80,
        align_centers: &[6, 26],
    },
    VersionSpec {
        version: 5,
        size: 37,
        total_data_cw: 108,
        ec_cw_per_block: 26,
        num_blocks: 1,
        data_cw_per_block: 108,
        align_centers: &[6, 30],
    },
    VersionSpec {
        version: 6,
        size: 41,
        total_data_cw: 136,
        ec_cw_per_block: 18,
        num_blocks: 2,
        data_cw_per_block: 68,
        align_centers: &[6, 34],
    },
    VersionSpec {
        version: 7,
        size: 45,
        total_data_cw: 156,
        ec_cw_per_block: 20,
        num_blocks: 2,
        data_cw_per_block: 78,
        align_centers: &[6, 22, 38],
    },
];

// ============================================================================
// GF(256) Arithmetic & Reed-Solomon Error Correction (poly 0x11D)
// ============================================================================

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res: u8 = 0;
    for _ in 0..8 {
        if (b & 1) != 0 {
            res ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    res
}

/// Build the Reed-Solomon generator polynomial of degree `degree` (monic, excluding leading 1).
pub fn rs_generator_poly(degree: usize) -> Vec<u8> {
    let mut coeffs = vec![0u8; degree];
    coeffs[degree - 1] = 1;
    let mut root: u8 = 1;
    for _ in 0..degree {
        for j in 0..degree {
            coeffs[j] = gf_mul(coeffs[j], root);
            if j + 1 < degree {
                coeffs[j] ^= coeffs[j + 1];
            }
        }
        root = gf_mul(root, 0x02);
    }
    coeffs
}

/// Compute `ec_len` Reed-Solomon error correction codewords for `data`.
pub fn rs_compute_remainder(data: &[u8], ec_len: usize) -> Vec<u8> {
    let gen = rs_generator_poly(ec_len);
    let mut rem = vec![0u8; ec_len];
    for &b in data {
        let factor = b ^ rem[0];
        rem.copy_within(1..ec_len, 0);
        rem[ec_len - 1] = 0;
        for (r, &g) in rem.iter_mut().zip(gen.iter()) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

// ============================================================================
// Format & Version BCH Codes
// ============================================================================

/// ISO/IEC 18004 15-bit format info for ECC Level L (`01`) and `mask` (`0..=7`).
pub fn format_info_bits_l(mask: u8) -> u16 {
    let data = (0b01u16 << 3) | ((mask & 7) as u16);
    let mut rem = data << 10;
    for shift in (0..5).rev() {
        if (rem & (1u16 << (shift + 10))) != 0 {
            rem ^= 0x537u16 << shift;
        }
    }
    ((data << 10) | rem) ^ 0x5412u16
}

/// ISO/IEC 18004 18-bit version info for Version >= 7.
pub fn version_info_bits(version: u8) -> u32 {
    let data = version as u32;
    let mut rem = data << 12;
    for shift in (0..6).rev() {
        if (rem & (1u32 << (shift + 12))) != 0 {
            rem ^= 0x1F25u32 << shift;
        }
    }
    (data << 12) | rem
}

// ============================================================================
// Byte Mode Bitstream & Matrix Assembly
// ============================================================================

struct BitBuf {
    bytes: Vec<u8>,
    bit_len: usize,
}

impl BitBuf {
    fn new(cap_bytes: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(cap_bytes),
            bit_len: 0,
        }
    }

    fn push_bits(&mut self, val: u32, count: usize) {
        for i in (0..count).rev() {
            let bit = ((val >> i) & 1) as u8;
            if self.bit_len % 8 == 0 {
                self.bytes.push(0);
            }
            let idx = self.bit_len / 8;
            let shift = 7 - (self.bit_len % 8);
            self.bytes[idx] |= bit << shift;
            self.bit_len += 1;
        }
    }
}

fn encode_data_codewords(data: &[u8], spec: VersionSpec) -> Vec<u8> {
    let cap_bits = spec.total_data_cw * 8;
    let mut bb = BitBuf::new(spec.total_data_cw);
    // Byte mode indicator = 0100, char count = 8 bits (for versions 1..=9)
    bb.push_bits(0b0100, 4);
    bb.push_bits(data.len() as u32, 8);
    for &b in data {
        bb.push_bits(b as u32, 8);
    }
    // Terminator (up to 4 zero bits)
    let term = (cap_bits - bb.bit_len).min(4);
    bb.push_bits(0, term);
    // Pad to byte boundary
    let rem_bits = (8 - (bb.bit_len % 8)) % 8;
    if rem_bits > 0 {
        bb.push_bits(0, rem_bits);
    }
    // Pad codewords alternating 0xEC, 0x11
    let mut toggle = false;
    while bb.bytes.len() < spec.total_data_cw {
        bb.bytes.push(if toggle { 0x11 } else { 0xEC });
        toggle = !toggle;
    }
    bb.bytes
}

fn interleave_codewords(data_cw: &[u8], spec: VersionSpec) -> Vec<u8> {
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(spec.num_blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.num_blocks);
    for b in 0..spec.num_blocks {
        let start = b * spec.data_cw_per_block;
        let blk = &data_cw[start..start + spec.data_cw_per_block];
        data_blocks.push(blk);
        ec_blocks.push(rs_compute_remainder(blk, spec.ec_cw_per_block));
    }

    let total = spec.total_data_cw + spec.num_blocks * spec.ec_cw_per_block;
    let mut out = Vec::with_capacity(total);
    for i in 0..spec.data_cw_per_block {
        for blk in &data_blocks {
            out.push(blk[i]);
        }
    }
    for i in 0..spec.ec_cw_per_block {
        for ec in &ec_blocks {
            out.push(ec[i]);
        }
    }
    out
}

fn set_fn(modules: &mut [bool], is_fn: &mut [bool], size: usize, x: usize, y: usize, dark: bool) {
    let idx = y * size + x;
    modules[idx] = dark;
    is_fn[idx] = true;
}

fn draw_finder(modules: &mut [bool], is_fn: &mut [bool], size: usize, ox: isize, oy: isize) {
    for dy in -1..=7 {
        for dx in -1..=7 {
            let x = ox + dx;
            let y = oy + dy;
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                continue;
            }
            let dark = if (0..=6).contains(&dx) && (0..=6).contains(&dy) {
                dx == 0 || dx == 6 || dy == 0 || dy == 6 || ((2..=4).contains(&dx) && (2..=4).contains(&dy))
            } else {
                false
            };
            set_fn(modules, is_fn, size, x as usize, y as usize, dark);
        }
    }
}

fn draw_alignment(modules: &mut [bool], is_fn: &mut [bool], size: usize, cx: usize, cy: usize) {
    for dy in -2isize..=2 {
        for dx in -2isize..=2 {
            let x = (cx as isize + dx) as usize;
            let y = (cy as isize + dy) as usize;
            let dist = dx.abs().max(dy.abs());
            let dark = dist != 1;
            set_fn(modules, is_fn, size, x, y, dark);
        }
    }
}

fn draw_function_patterns(spec: VersionSpec) -> (Vec<bool>, Vec<bool>) {
    let size = spec.size;
    let mut modules = vec![false; size * size];
    let mut is_fn = vec![false; size * size];

    // Timing patterns
    for i in 0..size {
        let dark = (i % 2) == 0;
        set_fn(&mut modules, &mut is_fn, size, i, 6, dark);
        set_fn(&mut modules, &mut is_fn, size, 6, i, dark);
    }

    // Three 7x7 finder patterns + white separators
    draw_finder(&mut modules, &mut is_fn, size, 0, 0);
    draw_finder(&mut modules, &mut is_fn, size, (size - 7) as isize, 0);
    draw_finder(&mut modules, &mut is_fn, size, 0, (size - 7) as isize);

    // Alignment patterns
    for &cy in spec.align_centers {
        for &cx in spec.align_centers {
            let overlaps_tl = cx <= 8 && cy <= 8;
            let overlaps_tr = cx >= size - 9 && cy <= 8;
            let overlaps_bl = cx <= 8 && cy >= size - 9;
            if !overlaps_tl && !overlaps_tr && !overlaps_bl {
                draw_alignment(&mut modules, &mut is_fn, size, cx, cy);
            }
        }
    }

    // Reserve format information slots + fixed dark module
    draw_format_bits(&mut modules, &mut is_fn, size, 0);

    // Version info for Version >= 7
    if spec.version >= 7 {
        let vbits = version_info_bits(spec.version);
        for i in 0..18 {
            let dark = ((vbits >> i) & 1) != 0;
            let a = size - 11 + (i % 3);
            let b = i / 3;
            set_fn(&mut modules, &mut is_fn, size, a, b, dark);
            set_fn(&mut modules, &mut is_fn, size, b, a, dark);
        }
    }

    (modules, is_fn)
}

fn draw_format_bits(modules: &mut [bool], is_fn: &mut [bool], size: usize, mask: u8) {
    let bits = format_info_bits_l(mask);
    // Copy 1: around top-left finder
    for i in 0..6 {
        let dark = ((bits >> (14 - i)) & 1) != 0;
        set_fn(modules, is_fn, size, i, 8, dark);
    }
    set_fn(modules, is_fn, size, 7, 8, ((bits >> 8) & 1) != 0);
    set_fn(modules, is_fn, size, 8, 8, ((bits >> 7) & 1) != 0);
    set_fn(modules, is_fn, size, 8, 7, ((bits >> 6) & 1) != 0);
    for i in 0..6 {
        let dark = ((bits >> (5 - i)) & 1) != 0;
        set_fn(modules, is_fn, size, 8, 5 - i, dark);
    }

    // Copy 2: bottom-left & top-right
    for i in 0..7 {
        let dark = ((bits >> (14 - i)) & 1) != 0;
        set_fn(modules, is_fn, size, 8, size - 1 - i, dark);
    }
    set_fn(modules, is_fn, size, 8, size - 8, true); // Fixed dark module
    for i in 0..8 {
        let dark = ((bits >> (7 - i)) & 1) != 0;
        set_fn(modules, is_fn, size, size - 8 + i, 8, dark);
    }
}

fn place_codewords(modules: &mut [bool], is_fn: &[bool], size: usize, codewords: &[u8]) {
    let total_bits = codewords.len() * 8;
    let mut bit_idx = 0usize;
    let mut upward = true;
    let mut right = (size - 1) as isize;

    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for vert in 0..size {
            let y = if upward { size - 1 - vert } else { vert };
            for dx in 0..2 {
                let x = (right - dx) as usize;
                let idx = y * size + x;
                if !is_fn[idx] {
                    let dark = if bit_idx < total_bits {
                        let byte = codewords[bit_idx / 8];
                        let shift = 7 - (bit_idx % 8);
                        ((byte >> shift) & 1) != 0
                    } else {
                        false
                    };
                    modules[idx] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }
}

#[inline]
fn mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => ((y / 2) + (x / 3)) % 2 == 0,
        5 => ((x * y) % 2) + ((x * y) % 3) == 0,
        6 => (((x * y) % 2) + ((x * y) % 3)) % 2 == 0,
        _ => (((x + y) % 2) + ((x * y) % 3)) % 2 == 0,
    }
}

fn evaluate_penalty(modules: &[bool], size: usize) -> u32 {
    let mut penalty: u32 = 0;

    // Rule 1: adjacent runs >= 5 (horizontal and vertical)
    for y in 0..size {
        let mut run_color = modules[y * size];
        let mut run_len = 1u32;
        for x in 1..size {
            let c = modules[y * size + x];
            if c == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    penalty += 3 + (run_len - 5);
                }
                run_color = c;
                run_len = 1;
            }
        }
        if run_len >= 5 {
            penalty += 3 + (run_len - 5);
        }
    }
    for x in 0..size {
        let mut run_color = modules[x];
        let mut run_len = 1u32;
        for y in 1..size {
            let c = modules[y * size + x];
            if c == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    penalty += 3 + (run_len - 5);
                }
                run_color = c;
                run_len = 1;
            }
        }
        if run_len >= 5 {
            penalty += 3 + (run_len - 5);
        }
    }

    // Rule 2: 2x2 blocks of same color
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = modules[y * size + x];
            if c == modules[y * size + x + 1]
                && c == modules[(y + 1) * size + x]
                && c == modules[(y + 1) * size + x + 1]
            {
                penalty += 3;
            }
        }
    }

    // Rule 4: dark/light balance (pure integer: |20 * dark - 10 * total| / total * 10)
    let total = (size * size) as i32;
    let dark = modules.iter().filter(|&&b| b).count() as i32;
    let deviation_pct5 = ((dark * 20 - total * 10).abs()) / total;
    penalty += (deviation_pct5 as u32) * 10;

    penalty
}

/// Encode arbitrary byte data into a standards-compliant ISO/IEC 18004 ECC-L QR matrix (Versions 1–7).
pub fn encode_qr(data: &[u8]) -> Result<QrMatrix, &'static str> {
    let spec = VERSION_SPECS
        .iter()
        .copied()
        .find(|s| data.len() + 2 <= s.total_data_cw)
        .ok_or("Payload exceeds QR Version 7 ECC-L capacity (154 bytes)")?;

    let data_cw = encode_data_codewords(data, spec);
    let interleaved = interleave_codewords(&data_cw, spec);
    let (base_modules, mut is_fn) = draw_function_patterns(spec);
    let mut unmasked = base_modules;
    place_codewords(&mut unmasked, &is_fn, spec.size, &interleaved);

    let mut best_mask: u8 = 0;
    let mut best_penalty: u32 = u32::MAX;
    let mut best_modules: Vec<bool> = Vec::new();

    for mask in 0..8u8 {
        let mut candidate = unmasked.clone();
        for y in 0..spec.size {
            for x in 0..spec.size {
                let idx = y * spec.size + x;
                if !is_fn[idx] && mask_bit(mask, x, y) {
                    candidate[idx] = !candidate[idx];
                }
            }
        }
        draw_format_bits(&mut candidate, &mut is_fn, spec.size, mask);
        let p = evaluate_penalty(&candidate, spec.size);
        if p < best_penalty {
            best_penalty = p;
            best_mask = mask;
            best_modules = candidate;
        }
    }
    let _ = best_mask;

    Ok(QrMatrix {
        version: spec.version,
        size: spec.size,
        modules: best_modules,
    })
}
