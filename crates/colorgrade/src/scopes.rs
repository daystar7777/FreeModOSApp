//! Pure-integer Live Video Scopes engine (`#![deny(clippy::float_arithmetic)]`):
//! - **RGB Parade**: 3 channels x 72 horizontal slices x 64 IRE levels.
//! - **Luma + RGB Histogram**: 128 bins for Rec.709 Luma, R, G, B.
//! - **Cb/Cr Vectorscope**: 128 x 128 chrominance scatter grid + 6 broadcast primary
//!   targets (`R`, `Mg`, `B`, `Cy`, `G`, `Yl`) + Skin-Tone I-line vector.
//! All buffers are heap-allocated (`Vec`) for 64 KiB bare-metal stack safety.

use alloc::{vec, vec::Vec};
use studio_io::RgbaImage;

pub const PARADE_COLS: usize = 72;
pub const PARADE_BINS: usize = 64;
pub const HISTO_BINS: usize = 128;
pub const VEC_DIM: usize = 128;

/// Broadcast 75%-saturation primary targets on the Cb/Cr Vectorscope (`cb, cr` in `-128..=127`).
/// `+Cb` is right, `+Cr` is up.
pub const VEC_TARGETS: [(&str, i32, i32, (u8, u8, u8)); 6] = [
    ("R", -32, 96, (240, 74, 74)),
    ("Mg", 64, 80, (232, 86, 214)),
    ("B", 96, -16, (82, 134, 248)),
    ("Cy", 32, -96, (62, 216, 232)),
    ("G", -64, -80, (74, 218, 108)),
    ("Yl", -96, 16, (238, 214, 62)),
];

/// Skin-Tone I-line direction endpoint on the Vectorscope (`cb = -68, cr = +104`, ~123 deg).
pub const SKIN_LINE_CB: i32 = -68;
pub const SKIN_LINE_CR: i32 = 104;

/// Pure integer Rec.709-like Cb/Cr chrominance projection from `(r, g, b)` (`0..=255`).
/// Returns `(cb, cr)` centered at `(0, 0)` in approximately `-128..=127`.
#[inline]
pub fn rgb_to_cbcr_centered(r: u8, g: u8, b: u8) -> (i32, i32) {
    let ri = r as i32;
    let gi = g as i32;
    let bi = b as i32;
    let cb = (-43 * ri - 85 * gi + 128 * bi) >> 8;
    let cr = (128 * ri - 107 * gi - 21 * bi) >> 8;
    (cb.clamp(-128, 127), cr.clamp(-128, 127))
}

/// Heap-backed live video scopes computed directly from the graded RGBA pixels.
#[derive(Debug, Clone)]
pub struct ScopeBuffers {
    /// Parade density `channel[col * PARADE_BINS + bin]` (`0..=u16::MAX`).
    pub parade_r: Vec<u16>,
    pub parade_g: Vec<u16>,
    pub parade_b: Vec<u16>,
    pub parade_peak: u16,

    /// 128-bin Histogram for Luma, Red, Green, Blue.
    pub hist_y: Vec<u32>,
    pub hist_r: Vec<u32>,
    pub hist_g: Vec<u32>,
    pub hist_b: Vec<u32>,
    pub hist_peak: u32,

    /// 128 x 128 Cb/Cr Vectorscope density (`row * VEC_DIM + col`, where `row=0` is `+Cr` top).
    pub vector_grid: Vec<u16>,
    pub vector_peak: u16,

    /// Quick colorist telemetry.
    pub mean_luma: u8,
    pub mean_rgb: (u8, u8, u8),
    pub clip_low_pct: u8,
    pub clip_high_pct: u8,
    pub skin_hits: u32,
}

impl ScopeBuffers {
    pub fn new() -> Self {
        Self {
            parade_r: vec![0; PARADE_COLS * PARADE_BINS],
            parade_g: vec![0; PARADE_COLS * PARADE_BINS],
            parade_b: vec![0; PARADE_COLS * PARADE_BINS],
            parade_peak: 1,
            hist_y: vec![0; HISTO_BINS],
            hist_r: vec![0; HISTO_BINS],
            hist_g: vec![0; HISTO_BINS],
            hist_b: vec![0; HISTO_BINS],
            hist_peak: 1,
            vector_grid: vec![0; VEC_DIM * VEC_DIM],
            vector_peak: 1,
            mean_luma: 0,
            mean_rgb: (0, 0, 0),
            clip_low_pct: 0,
            clip_high_pct: 0,
            skin_hits: 0,
        }
    }

    /// Recompute RGB Parade, Luma+RGB Histogram, Vectorscope, and telemetry from `img`.
    pub fn compute_from_image(&mut self, img: &RgbaImage) {
        self.parade_r.fill(0);
        self.parade_g.fill(0);
        self.parade_b.fill(0);
        self.hist_y.fill(0);
        self.hist_r.fill(0);
        self.hist_g.fill(0);
        self.hist_b.fill(0);
        self.vector_grid.fill(0);

        let w = img.width as usize;
        let h = img.height as usize;
        let total = w * h;
        if total == 0 {
            self.parade_peak = 1;
            self.hist_peak = 1;
            self.vector_peak = 1;
            self.mean_luma = 0;
            self.mean_rgb = (0, 0, 0);
            self.clip_low_pct = 0;
            self.clip_high_pct = 0;
            self.skin_hits = 0;
            return;
        }

        // Precompute x -> parade column lookup on heap (avoids per-pixel division)
        let mut x_to_col = vec![0usize; w];
        for (x, slot) in x_to_col.iter_mut().enumerate() {
            *slot = (x * PARADE_COLS) / w;
        }

        let mut sum_y: u64 = 0;
        let mut sum_r: u64 = 0;
        let mut sum_g: u64 = 0;
        let mut sum_b: u64 = 0;
        let mut clip_lo: u64 = 0;
        let mut clip_hi: u64 = 0;
        let mut skin_hits: u32 = 0;

        for y in 0..h {
            let row = &img.pixels[y * w..(y + 1) * w];
            for (x, &px) in row.iter().enumerate() {
                let (r, g, b, _) = RgbaImage::unpack(px);
                let luma = ((871 * r as u32 + 2929 * g as u32 + 296 * b as u32) >> 12).min(255) as u8;

                sum_y += luma as u64;
                sum_r += r as u64;
                sum_g += g as u64;
                sum_b += b as u64;
                if luma <= 4 {
                    clip_lo += 1;
                } else if luma >= 251 {
                    clip_hi += 1;
                }

                // 1. Histogram (128 bins)
                self.hist_y[(luma >> 1) as usize] += 1;
                self.hist_r[(r >> 1) as usize] += 1;
                self.hist_g[(g >> 1) as usize] += 1;
                self.hist_b[(b >> 1) as usize] += 1;

                // 2. RGB Parade (72 cols x 64 IRE bins)
                let col = x_to_col[x];
                let base = col * PARADE_BINS;
                let pr = &mut self.parade_r[base + (r >> 2) as usize];
                *pr = pr.saturating_add(1);
                let pg = &mut self.parade_g[base + (g >> 2) as usize];
                *pg = pg.saturating_add(1);
                let pb = &mut self.parade_b[base + (b >> 2) as usize];
                *pb = pb.saturating_add(1);

                // 3. Cb/Cr Vectorscope (128 x 128)
                let (cb, cr) = rgb_to_cbcr_centered(r, g, b);
                let vx = ((cb + 128) >> 1).clamp(0, (VEC_DIM - 1) as i32) as usize;
                let vy = ((127 - cr) >> 1).clamp(0, (VEC_DIM - 1) as i32) as usize;
                let cell = &mut self.vector_grid[vy * VEC_DIM + vx];
                *cell = cell.saturating_add(1);

                // Count pixels lying near the broadcast Skin-Tone I-line (cb < -4, cr > 8)
                if cb < -4 && cr > 8 {
                    // Distance from ray (-68, +104): cross product |(cb*104 + cr*68)| / 124 <= 12
                    let cross = (cb * SKIN_LINE_CR - cr * SKIN_LINE_CB).abs();
                    if cross <= 1500 {
                        skin_hits = skin_hits.saturating_add(1);
                    }
                }
            }
        }

        // Peak detection (skip extreme bins 0 and 127 when computing histogram display peak
        // so matte borders don't crush the midtone distribution)
        let mut h_peak = 1u32;
        for i in 2..(HISTO_BINS - 2) {
            h_peak = h_peak
                .max(self.hist_y[i])
                .max(self.hist_r[i])
                .max(self.hist_g[i])
                .max(self.hist_b[i]);
        }
        if h_peak <= 1 {
            for i in 0..HISTO_BINS {
                h_peak = h_peak.max(self.hist_y[i]);
            }
        }
        self.hist_peak = h_peak.max(1);

        let mut p_peak = 1u16;
        for &v in self
            .parade_r
            .iter()
            .chain(self.parade_g.iter())
            .chain(self.parade_b.iter())
        {
            if v > p_peak {
                p_peak = v;
            }
        }
        self.parade_peak = p_peak;

        // Skip exact center neutral pixel (64,64) when computing vectorscope peak so colors stay vivid
        let mut v_peak = 1u16;
        for y in 0..VEC_DIM {
            for x in 0..VEC_DIM {
                if (x as i32 - 64).abs() <= 2 && (y as i32 - 64).abs() <= 2 {
                    continue;
                }
                let v = self.vector_grid[y * VEC_DIM + x];
                if v > v_peak {
                    v_peak = v;
                }
            }
        }
        self.vector_peak = v_peak;

        let t64 = total as u64;
        self.mean_luma = (sum_y / t64).min(255) as u8;
        self.mean_rgb = (
            (sum_r / t64).min(255) as u8,
            (sum_g / t64).min(255) as u8,
            (sum_b / t64).min(255) as u8,
        );
        self.clip_low_pct = ((clip_lo * 100) / t64).min(100) as u8;
        self.clip_high_pct = ((clip_hi * 100) / t64).min(100) as u8;
        self.skin_hits = skin_hits;
    }

    #[inline]
    pub fn parade_val(&self, ch: usize, col: usize, bin: usize) -> u16 {
        let idx = col * PARADE_BINS + bin;
        match ch {
            0 => self.parade_r[idx],
            1 => self.parade_g[idx],
            _ => self.parade_b[idx],
        }
    }
}
