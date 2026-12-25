//! Seamless tileable procedural generators, filters/combiners, Sobel Height-to-Normal baking,
//! and topological DAG evaluator for MaterialStudio Pro.
//!
//! All hot per-pixel loops run in pure integer Q12 fixed-point (`4096 == 1.0`) with zero
//! soft-float math in inner loops and zero unnecessary `Vec` clones, keeping 128x128 & 256x256
//! procedural graph evaluation fast on bare-metal `+soft-float` FreeModOS.

use alloc::borrow::Cow;
use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

use crate::graph::{MaterialGraph, NodeKind, NodeParams};
use crate::math::{
    clamp01_q12, cos_q12, hash2_q12, hash2_u32, isqrt_u32, isqrt_u64, lerp_q12, luma_q12,
    pow042_q12, pow072_q12, rgb_u32_to_q12, sin_q12, smootherstep_q12, smoothstep_q12,
    u8_from_q12, Q12,
};

#[derive(Debug, Clone)]
pub enum MapBuffer {
    Scalar(Vec<i32>),
    Color(Vec<[i16; 3]>),
    Normal(Vec<[i16; 3]>),
}

impl MapBuffer {
    pub fn as_scalar_cow(&self) -> Cow<'_, [i32]> {
        match self {
            MapBuffer::Scalar(v) => Cow::Borrowed(v.as_slice()),
            MapBuffer::Color(v) => Cow::Owned(v.iter().map(|&c| luma_q12(c)).collect()),
            MapBuffer::Normal(v) => {
                Cow::Owned(v.iter().map(|&n| clamp01_q12((n[2] as i32 >> 1) + 2048)).collect())
            }
        }
    }

    pub fn as_color_cow(&self) -> Cow<'_, [[i16; 3]]> {
        match self {
            MapBuffer::Color(v) => Cow::Borrowed(v.as_slice()),
            MapBuffer::Scalar(v) => Cow::Owned(
                v.iter()
                    .map(|&s| {
                        let c = clamp01_q12(s) as i16;
                        [c, c, c]
                    })
                    .collect(),
            ),
            MapBuffer::Normal(v) => Cow::Owned(
                v.iter()
                    .map(|&n| {
                        [
                            clamp01_q12((n[0] as i32 >> 1) + 2048) as i16,
                            clamp01_q12((n[1] as i32 >> 1) + 2048) as i16,
                            clamp01_q12((n[2] as i32 >> 1) + 2048) as i16,
                        ]
                    })
                    .collect(),
            ),
        }
    }

    pub fn as_normal_cow(&self, size: usize) -> Cow<'_, [[i16; 3]]> {
        match self {
            MapBuffer::Normal(v) => Cow::Borrowed(v.as_slice()),
            MapBuffer::Scalar(v) => Cow::Owned(sobel_height_to_normal_q12(v, size, 45 * 256 / 10)),
            MapBuffer::Color(v) => {
                let h: Vec<i32> = v.iter().map(|&c| luma_q12(c)).collect();
                Cow::Owned(sobel_height_to_normal_q12(&h, size, 45 * 256 / 10))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct PbrMaps {
    pub size: u32,
    pub albedo: RgbaImage,
    pub roughness: RgbaImage,
    pub metallic: RgbaImage,
    pub normal: RgbaImage,
    pub height: RgbaImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PbrChannel {
    Albedo,
    Roughness,
    Metallic,
    Normal,
    Height,
}

impl PbrChannel {
    pub const ALL: [PbrChannel; 5] = [
        PbrChannel::Albedo,
        PbrChannel::Roughness,
        PbrChannel::Metallic,
        PbrChannel::Normal,
        PbrChannel::Height,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PbrChannel::Albedo => "Albedo",
            PbrChannel::Roughness => "Roughness",
            PbrChannel::Metallic => "Metallic",
            PbrChannel::Normal => "Normal",
            PbrChannel::Height => "Height",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            PbrChannel::Albedo => "Alb",
            PbrChannel::Roughness => "Rgh",
            PbrChannel::Metallic => "Met",
            PbrChannel::Normal => "Nrm",
            PbrChannel::Height => "Hgt",
        }
    }
}

impl PbrMaps {
    pub fn channel_image(&self, ch: PbrChannel) -> &RgbaImage {
        match ch {
            PbrChannel::Albedo => &self.albedo,
            PbrChannel::Roughness => &self.roughness,
            PbrChannel::Metallic => &self.metallic,
            PbrChannel::Normal => &self.normal,
            PbrChannel::Height => &self.height,
        }
    }
}

// ============================================================================
// Seamless Tileable Periodic Noise Primitives (Pure Integer Q12)
// ============================================================================

#[inline(always)]
fn grad_dot_q12(h: u8, dx: i32, dy: i32) -> i32 {
    match h {
        0 => dx + dy,
        1 => -dx + dy,
        2 => dx - dy,
        3 => -dx - dy,
        4 => (dx * 5793) >> 12,
        5 => (-dx * 5793) >> 12,
        6 => (dy * 5793) >> 12,
        _ => (-dy * 5793) >> 12,
    }
}

/// Single-sample seamless 2D periodic Perlin noise on Q16 coordinates `(u_q16, v_q16)` in `[0, 65536)`.
#[inline]
fn periodic_perlin_2d_q12(u_q16: i32, v_q16: i32, px: i32, py: i32, seed: u32) -> i32 {
    let gx_q12 = (u_q16 * px) >> 4;
    let gy_q12 = (v_q16 * py) >> 4;
    let ix0 = (gx_q12 >> 12) % px;
    let iy0 = (gy_q12 >> 12) % py;
    let ix1 = if ix0 + 1 == px { 0 } else { ix0 + 1 };
    let iy1 = if iy0 + 1 == py { 0 } else { iy0 + 1 };
    let tx = gx_q12 & 4095;
    let ty = gy_q12 & 4095;

    let h00 = (hash2_u32(ix0, iy0, seed) & 7) as u8;
    let h10 = (hash2_u32(ix1, iy0, seed) & 7) as u8;
    let h01 = (hash2_u32(ix0, iy1, seed) & 7) as u8;
    let h11 = (hash2_u32(ix1, iy1, seed) & 7) as u8;

    let n00 = grad_dot_q12(h00, tx, ty);
    let n10 = grad_dot_q12(h10, tx - Q12, ty);
    let n01 = grad_dot_q12(h01, tx, ty - Q12);
    let n11 = grad_dot_q12(h11, tx - Q12, ty - Q12);

    let sx = smootherstep_q12(tx);
    let sy = smootherstep_q12(ty);
    let nx0 = lerp_q12(n00, n10, sx);
    let nx1 = lerp_q12(n01, n11, sx);
    clamp01_q12((lerp_q12(nx0, nx1, sy) >> 1) + 2048)
}

/// Fast field-wide seamless periodic FBM generator in pure integer Q12.
/// Hoists X-axis cell/smootherstep tables per octave and Y-row gradient hashes per row so
/// the inner X loop executes ZERO hashes, ZERO modulos, and ZERO floats!
fn fill_periodic_fbm_field_q12(
    size: usize,
    px_base: i32,
    py_base: i32,
    octaves: i32,
    persistence_q12: i32,
    seed: u32,
    ridged: bool,
) -> Vec<i32> {
    let n_px = size * size;
    let mut sum_buf = vec![0i32; n_px];
    let oct = octaves.clamp(1, 6);
    let mut amp = Q12;
    let mut norm = 0i32;
    let mut freq_x = px_base.max(1);
    let mut freq_y = py_base.max(1);

    let mut x_ix0 = vec![0usize; size];
    let mut x_ix1 = vec![0usize; size];
    let mut x_tx = vec![0i32; size];
    let mut x_sx = vec![0i32; size];
    let mut h_row0 = Vec::with_capacity(256);
    let mut h_row1 = Vec::with_capacity(256);

    for o in 0..oct {
        let o_seed = seed.wrapping_add((o as u32) * 97);
        let fx_u = freq_x as usize;

        for x in 0..size {
            let gx_q12 = (((x as i64 * freq_x as i64) << 12) / size as i64) as i32;
            let ix0 = ((gx_q12 >> 12) % freq_x) as usize;
            let ix1 = if ix0 + 1 == fx_u { 0 } else { ix0 + 1 };
            let tx = gx_q12 & 4095;
            x_ix0[x] = ix0;
            x_ix1[x] = ix1;
            x_tx[x] = tx;
            x_sx[x] = smootherstep_q12(tx);
        }

        h_row0.resize(fx_u, 0u8);
        h_row1.resize(fx_u, 0u8);

        let mut last_iy0 = -1i32;
        for y in 0..size {
            let gy_q12 = (((y as i64 * freq_y as i64) << 12) / size as i64) as i32;
            let iy0 = (gy_q12 >> 12) % freq_y;
            let iy1 = if iy0 + 1 == freq_y { 0 } else { iy0 + 1 };
            let ty = gy_q12 & 4095;
            let ty_m1 = ty - Q12;
            let sy = smootherstep_q12(ty);

            if iy0 != last_iy0 {
                for ix in 0..fx_u {
                    h_row0[ix] = (hash2_u32(ix as i32, iy0, o_seed) & 7) as u8;
                    h_row1[ix] = (hash2_u32(ix as i32, iy1, o_seed) & 7) as u8;
                }
                last_iy0 = iy0;
            }

            let row = y * size;
            for x in 0..size {
                let ix0 = x_ix0[x];
                let ix1 = x_ix1[x];
                let tx = x_tx[x];
                let tx_m1 = tx - Q12;
                let n00 = grad_dot_q12(h_row0[ix0], tx, ty);
                let n10 = grad_dot_q12(h_row0[ix1], tx_m1, ty);
                let n01 = grad_dot_q12(h_row1[ix0], tx, ty_m1);
                let n11 = grad_dot_q12(h_row1[ix1], tx_m1, ty_m1);
                let nx0 = lerp_q12(n00, n10, x_sx[x]);
                let nx1 = lerp_q12(n01, n11, x_sx[x]);
                let mut n = clamp01_q12((lerp_q12(nx0, nx1, sy) >> 1) + 2048);
                if ridged {
                    let r = Q12 - ((n << 1) - Q12).abs();
                    n = (r * r) >> 12;
                }
                sum_buf[row + x] += (n * amp) >> 12;
            }
        }

        norm += amp;
        amp = (amp * persistence_q12) >> 12;
        freq_x = (freq_x * 2).min(256);
        freq_y = (freq_y * 2).min(256);
    }

    if norm > 0 {
        let inv_norm_q16 = ((Q12 as i64) << 16) / (norm as i64);
        for v in &mut sum_buf {
            *v = clamp01_q12(((*v as i64 * inv_norm_q16) >> 16) as i32);
        }
    } else {
        sum_buf.fill(2048);
    }
    sum_buf
}

#[inline(always)]
fn contrast_gain_q12(contrast_param: i32) -> i32 {
    // contrast_param = 50 -> gain 1.0 (4096); 0 -> 0.2 (819); 100 -> 2.3 (9421); 200 -> 4.9
    if contrast_param <= 50 {
        819 + (contrast_param * 3277) / 50
    } else {
        Q12 + ((contrast_param - 50) * 10650) / 100
    }
}

#[inline(always)]
fn apply_contrast_q12(v: i32, gain_q12: i32) -> i32 {
    clamp01_q12((((v - 2048) * gain_q12) >> 12) + 2048)
}

// ============================================================================
// Seamless Generators (Pure Integer Q12 Internal + f32 Test Wrappers)
// ============================================================================

pub fn gen_perlin_fbm_q12(size: usize, p: &NodeParams) -> Vec<i32> {
    let scale = p.scale.max(1);
    let persistence_q12 = (1024 + (p.roughness * 2048) / 100).clamp(819, 3277);
    let ridged = (p.mode % 2) == 1;
    let mut out = fill_periodic_fbm_field_q12(
        size,
        scale,
        scale,
        p.octaves,
        persistence_q12,
        p.seed as u32,
        ridged,
    );
    let gain = contrast_gain_q12(p.contrast);
    for v in &mut out {
        *v = apply_contrast_q12(*v, gain);
    }
    out
}

pub fn gen_voronoi_q12(size: usize, p: &NodeParams) -> Vec<i32> {
    let mut out = vec![0i32; size * size];
    let period = p.scale.clamp(1, 32);
    let p_usize = period as usize;
    let seed = p.seed as u32;
    let jitter_q12 = (1434 + (p.roughness * 2458) / 100).clamp(819, 3891);
    let mode = p.mode % 3;
    let gain = contrast_gain_q12(p.contrast);

    let mut pts_x = vec![0i32; p_usize * p_usize];
    let mut pts_y = vec![0i32; p_usize * p_usize];
    let mut cell_var = vec![0i32; p_usize * p_usize];
    for cy in 0..p_usize {
        for cx in 0..p_usize {
            let idx = cy * p_usize + cx;
            let rx = hash2_q12(cx as i32, cy as i32, seed.wrapping_add(11));
            let ry = hash2_q12(cx as i32, cy as i32, seed.wrapping_add(29));
            pts_x[idx] = 2048 + (((rx - 2048) * jitter_q12) >> 12);
            pts_y[idx] = 2048 + (((ry - 2048) * jitter_q12) >> 12);
            let pv = hash2_q12(idx as i32, 3, seed);
            cell_var[idx] = 3441 + ((pv * 655) >> 12); // 0.84 + 0.16 * hash
        }
    }

    // Precompute X cell & fraction arrays once
    let mut x_ix = vec![0i32; size];
    let mut x_fx = vec![0i32; size];
    for x in 0..size {
        let gx_q12 = (((x as i64 * period as i64) << 12) / size as i64) as i32;
        x_ix[x] = gx_q12 >> 12;
        x_fx[x] = gx_q12 & 4095;
    }

    for y in 0..size {
        let gy_q12 = (((y as i64 * period as i64) << 12) / size as i64) as i32;
        let iy = gy_q12 >> 12;
        let fy = gy_q12 & 4095;
        let row = y * size;

        // Precompute wrapped neighbor row offsets for dy in -1..=1
        let ny0 = ((iy - 1).rem_euclid(period) as usize) * p_usize;
        let ny1 = (iy.rem_euclid(period) as usize) * p_usize;
        let ny2 = ((iy + 1).rem_euclid(period) as usize) * p_usize;
        let n_rows = [(-Q12, ny0), (0, ny1), (Q12, ny2)];

        for x in 0..size {
            let ix = x_ix[x];
            let fx = x_fx[x];
            let nx0 = (ix - 1).rem_euclid(period) as usize;
            let nx1 = ix.rem_euclid(period) as usize;
            let nx2 = (ix + 1).rem_euclid(period) as usize;
            let n_cols = [(-Q12, nx0), (0, nx1), (Q12, nx2)];

            let mut d1_sq = u32::MAX;
            let mut d2_sq = u32::MAX;
            let mut best_cell = 0usize;

            for &(dy_q12, r_off) in &n_rows {
                for &(dx_q12, ncx) in &n_cols {
                    let idx = r_off + ncx;
                    let px = dx_q12 + pts_x[idx] - fx;
                    let py = dy_q12 + pts_y[idx] - fy;
                    let d_sq = (px * px + py * py) as u32;
                    if d_sq < d1_sq {
                        d2_sq = d1_sq;
                        d1_sq = d_sq;
                        best_cell = idx;
                    } else if d_sq < d2_sq {
                        d2_sq = d_sq;
                    }
                }
            }

            let d1 = isqrt_u32(d1_sq) as i32;
            let raw = match mode {
                0 => clamp01_q12((d1 * 4710) >> 12), // d1 * 1.15
                1 => {
                    let d2 = isqrt_u32(d2_sq) as i32;
                    let edge = smoothstep_q12(clamp01_q12(((d2 - d1) * 21299) >> 12)); // * 5.2
                    clamp01_q12((edge * cell_var[best_cell]) >> 12)
                }
                _ => clamp01_q12(Q12 - ((d1 * 4915) >> 12)), // 1 - d1 * 1.2
            };
            out[row + x] = apply_contrast_q12(raw, gain);
        }
    }
    out
}

pub fn gen_brick_wall_q12(size: usize, p: &NodeParams) -> Vec<i32> {
    let mut out = vec![0i32; size * size];
    let cols = p.scale.clamp(1, 24);
    let rows = (cols * 2).clamp(2, 48); // Always even for seamless running-bond stagger!
    let mortar_x_half = ((p.roughness * 184) / 20).clamp(31, 450); // mortar_x * 0.5 in Q12
    let mortar_y_half = ((p.roughness * 369) / 20).clamp(61, 696); // mortar_y * 0.5 in Q12
    let bevel_y = (737 - (p.contrast * 45) / 10).clamp(102, 655); // [0.025, 0.16] in Q12
    let bevel_x = ((bevel_y * 2662) >> 12).max(66); // bevel * 0.65
    let inv_bevel_y = (Q12 << 12) / bevel_y; // Q12 / bevel_y (in Q12)
    let inv_bevel_x = (Q12 << 12) / bevel_x;
    let seed = p.seed as u32;

    // Precompute per-brick height variation once (`rows * cols <= 1152`)
    let cols_u = cols as usize;
    let rows_u = rows as usize;
    let mut brick_vars = vec![0i32; rows_u * cols_u];
    for r in 0..rows_u {
        for c in 0..cols_u {
            let h = hash2_q12(c as i32, r as i32, seed);
            brick_vars[r * cols_u + c] = 2949 + ((h * 1147) >> 12); // 0.72 + 0.28 * hash
        }
    }

    let mut u_table = vec![0i32; size];
    for x in 0..size {
        u_table[x] = (((x as i64) << 16) / size as i64) as i32;
    }

    let mortar_px = cols * 3;
    let mortar_py = rows * 2;
    let mortar_seed = seed.wrapping_add(5);

    for y in 0..size {
        let v_q16 = (((y as i64) << 16) / size as i64) as i32;
        let gy_q12 = (((y as i64 * rows as i64) << 12) / size as i64) as i32;
        let row_idx = ((gy_q12 >> 12) % rows) as usize;
        let ly = gy_q12 & 4095;
        let stagger_q12 = if (row_idx & 1) == 1 { 2048 } else { 0 };
        let r_off = y * size;
        let bv_row = row_idx * cols_u;

        let dy_edge = if ly < 2048 { ly } else { Q12 - ly };
        let vy = smoothstep_q12(((dy_edge - mortar_y_half) * inv_bevel_y) >> 12);

        for x in 0..size {
            let gx_q12 = ((((x as i64 * cols as i64) << 12) / size as i64) as i32) + stagger_q12;
            let col_idx = ((gx_q12 >> 12) % cols) as usize;
            let lx = gx_q12 & 4095;

            let dx_edge = if lx < 2048 { lx } else { Q12 - lx };
            let vx = smoothstep_q12(((dx_edge - mortar_x_half) * inv_bevel_x) >> 12);

            let mask = (vx * vy) >> 12;
            let brick_var = brick_vars[bv_row + col_idx];
            if mask >= Q12 {
                out[r_off + x] = brick_var;
            } else {
                let mp = periodic_perlin_2d_q12(u_table[x], v_q16, mortar_px, mortar_py, mortar_seed);
                let mortar_h = 328 + ((mp * 246) >> 12); // 0.08 + 0.06 * perlin
                out[r_off + x] = clamp01_q12(lerp_q12(mortar_h, brick_var, mask));
            }
        }
    }
    out
}

pub fn gen_checker_tiles_q12(size: usize, p: &NodeParams) -> Vec<i32> {
    let mut out = vec![0i32; size * size];
    let scale = p.scale.clamp(1, 32);
    let mode = p.mode % 3;
    let gain = contrast_gain_q12(p.contrast);
    let grout_q12 = (123 + (p.roughness * 82) / 10).clamp(82, 901);

    for y in 0..size {
        let r_off = y * size;
        match mode {
            0 => {
                let period = scale * 2;
                let gy_q12 = (((y as i64 * period as i64) << 12) / size as i64) as i32;
                let iy = (gy_q12 >> 12) % period;
                let fy = gy_q12 & 4095;
                let dy = if fy < 2048 { fy } else { Q12 - fy };
                for x in 0..size {
                    let gx_q12 = (((x as i64 * period as i64) << 12) / size as i64) as i32;
                    let ix = (gx_q12 >> 12) % period;
                    let fx = gx_q12 & 4095;
                    let dx = if fx < 2048 { fx } else { Q12 - fx };
                    let edge = dx.min(dy);
                    let bev = smoothstep_q12(edge << 3);
                    let raw = if ((ix + iy) & 1) == 0 {
                        3072 + (bev >> 2)
                    } else {
                        614 + ((bev * 410) >> 12)
                    };
                    out[r_off + x] = apply_contrast_q12(raw, gain);
                }
            }
            1 => {
                // Seamless 2x2 Twill Carbon Fiber Weave
                let period = (scale.max(2) * 2).min(64);
                let gy_q12 = (((y as i64 * period as i64) << 12) / size as i64) as i32;
                let iy = (gy_q12 >> 12) % period;
                let fy = gy_q12 & 4095;
                for x in 0..size {
                    let gx_q12 = (((x as i64 * period as i64) << 12) / size as i64) as i32;
                    let ix = (gx_q12 >> 12) % period;
                    let fx = gx_q12 & 4095;
                    let warp = ((ix + iy) & 3) < 2;
                    let (along, across) = if warp { (fx, fy) } else { (fy, fx) };
                    // sin(across * PI) -> phase_q12 = across >> 1 (since 2048 == PI)
                    let arch_across = sin_q12(across >> 1);
                    let arch_along = 2253 + ((1843 * sin_q12(along >> 1)) >> 12);
                    let micro = 3686 + ((410 * sin_q12(across * 5)) >> 12);
                    let strand = (((arch_across * arch_along) >> 12) * micro) >> 12;
                    let base = if warp { 3604 } else { 2621 };
                    let raw = clamp01_q12(410 + ((base * strand) >> 12));
                    out[r_off + x] = apply_contrast_q12(raw, gain);
                }
            }
            _ => {
                let gy_q12 = (((y as i64 * scale as i64) << 12) / size as i64) as i32;
                let fy = gy_q12 & 4095;
                let dy = if fy < 2048 { fy } else { Q12 - fy };
                let my = smoothstep_q12((dy - grout_q12) * 14);
                for x in 0..size {
                    let gx_q12 = (((x as i64 * scale as i64) << 12) / size as i64) as i32;
                    let fx = gx_q12 & 4095;
                    let dx = if fx < 2048 { fx } else { Q12 - fx };
                    let mx = smoothstep_q12((dx - grout_q12) * 14);
                    let mask = (mx * my) >> 12;
                    let raw = 492 + ((3441 * mask) >> 12);
                    out[r_off + x] = apply_contrast_q12(raw, gain);
                }
            }
        }
    }
    out
}

pub fn gen_wood_grain_q12(size: usize, p: &NodeParams) -> Vec<i32> {
    let scale = p.scale.clamp(1, 32);
    let seed = p.seed as u32;
    let persistence_q12 = (1434 + (p.roughness * 1638) / 100).clamp(1024, 3195);
    let brushed_aniso = p.metallic >= 70;
    let gain = contrast_gain_q12(p.contrast);

    if brushed_aniso {
        let s1 = fill_periodic_fbm_field_q12(
            size,
            2,
            (scale * 4).min(96),
            p.octaves,
            persistence_q12,
            seed,
            false,
        );
        let s2 = fill_periodic_fbm_field_q12(
            size,
            4,
            (scale * 8).min(128),
            1,
            2048,
            seed.wrapping_add(31),
            false,
        );
        let mut out = vec![0i32; size * size];
        for i in 0..out.len() {
            let v = clamp01_q12((s1[i] * 2662 + s2[i] * 1434) >> 12);
            out[i] = apply_contrast_q12(v, gain);
        }
        out
    } else {
        let warp = fill_periodic_fbm_field_q12(
            size,
            scale.max(2),
            (scale / 2).max(1),
            p.octaves,
            persistence_q12,
            seed,
            false,
        );
        let fibers = fill_periodic_fbm_field_q12(
            size,
            (scale * 6).min(96),
            scale.max(2),
            1,
            2048,
            seed.wrapping_add(73),
            false,
        );
        let mut out = vec![0i32; size * size];
        let mut u_phase = vec![0i32; size];
        for x in 0..size {
            u_phase[x] = (((x as i64 * (scale * 2) as i64) << 12) / size as i64) as i32;
        }
        for y in 0..size {
            let row = y * size;
            for x in 0..size {
                let idx = row + x;
                // rings_in = u * scale * 2 + (warp - 0.5) * 3.4 (in Q12 turns)
                let phase = u_phase[x] + (((warp[idx] - 2048) * 13926) >> 12);
                let rings = 2048 + (sin_q12(phase) >> 1);
                let ring_sharp = pow072_q12(rings.max(4));
                let v = clamp01_q12((ring_sharp * 3031 + fibers[idx] * 1065) >> 12);
                out[idx] = apply_contrast_q12(v, gain);
            }
        }
        out
    }
}

pub fn gen_marble_veins_q12(size: usize, p: &NodeParams) -> Vec<i32> {
    let scale = p.scale.clamp(1, 24);
    let seed = p.seed as u32;
    let persistence_q12 = (1638 + (p.roughness * 1434) / 100).clamp(1229, 3195);
    let gain = contrast_gain_q12(p.contrast);

    let turb = fill_periodic_fbm_field_q12(
        size,
        scale * 2,
        scale * 2,
        p.octaves,
        persistence_q12,
        seed,
        true,
    );
    let turb2 = fill_periodic_fbm_field_q12(
        size,
        scale,
        scale,
        (p.octaves - 1).max(1),
        2253, // 0.55
        seed.wrapping_add(41),
        false,
    );

    let mut out = vec![0i32; size * size];
    let mut u_phase = vec![0i32; size];
    for x in 0..size {
        u_phase[x] = (((x as i64 * scale as i64) << 12) / size as i64) as i32;
    }
    for y in 0..size {
        let v_phase = (((y as i64 * scale as i64) << 12) / size as i64) as i32;
        let row = y * size;
        for x in 0..size {
            let idx = row + x;
            // phase = (u + v) * scale + turb * 2.1 + turb2 * 0.8 (in Q12 turns)
            let phase = u_phase[x]
                + v_phase
                + ((turb[idx] * 8602) >> 12)
                + ((turb2[idx] * 3277) >> 12);
            let vein = sin_q12(phase).abs();
            let stone = pow042_q12(vein.max(4));
            let secondary = 3482 + ((turb2[idx] * 614) >> 12); // 0.85 + 0.15 * turb2
            let val = clamp01_q12((stone * secondary) >> 12);
            out[idx] = apply_contrast_q12(val, gain);
        }
    }
    out
}

pub fn gen_gradient_q12(size: usize, p: &NodeParams) -> Vec<i32> {
    let mut out = vec![0i32; size * size];
    let scale = p.scale.clamp(1, 32);
    let mode = p.mode % 4;
    let gain = contrast_gain_q12(p.contrast);

    for y in 0..size {
        let gy_q12 = (((y as i64 * scale as i64) << 12) / size as i64) as i32;
        let r_off = y * size;
        match mode {
            0 => {
                for x in 0..size {
                    let gx_q12 = (((x as i64 * scale as i64) << 12) / size as i64) as i32;
                    let raw = 2048 - (cos_q12(gx_q12) >> 1);
                    out[r_off + x] = apply_contrast_q12(raw, gain);
                }
            }
            1 => {
                let raw = apply_contrast_q12(2048 - (cos_q12(gy_q12) >> 1), gain);
                out[r_off..r_off + size].fill(raw);
            }
            2 => {
                let dy = (gy_q12 & 4095) - 2048;
                let dy_sq = dy * dy;
                for x in 0..size {
                    let gx_q12 = (((x as i64 * scale as i64) << 12) / size as i64) as i32;
                    let dx = (gx_q12 & 4095) - 2048;
                    let r = (isqrt_u32((dx * dx + dy_sq) as u32) as i32) << 1;
                    let raw = Q12 - smoothstep_q12(clamp01_q12(r));
                    out[r_off + x] = apply_contrast_q12(raw, gain);
                }
            }
            _ => {
                let dy = (((gy_q12 & 4095) << 1) - Q12).abs();
                for x in 0..size {
                    let gx_q12 = (((x as i64 * scale as i64) << 12) / size as i64) as i32;
                    let dx = (((gx_q12 & 4095) << 1) - Q12).abs();
                    let raw = clamp01_q12(Q12 - ((dx + dy) >> 1));
                    out[r_off + x] = apply_contrast_q12(raw, gain);
                }
            }
        }
    }
    out
}

// Public f32 wrappers for host tests (delegate directly to Q12 fixed-point engines!)
#[cfg(test)]
fn q12_vec_to_f32(v: Vec<i32>) -> Vec<f32> {
    v.into_iter().map(|x| (x as f32) * (1.0 / 4096.0)).collect()
}

#[cfg(test)]
pub fn gen_perlin_fbm(size: usize, p: &NodeParams) -> Vec<f32> {
    q12_vec_to_f32(gen_perlin_fbm_q12(size, p))
}

#[cfg(test)]
pub fn gen_voronoi(size: usize, p: &NodeParams) -> Vec<f32> {
    q12_vec_to_f32(gen_voronoi_q12(size, p))
}

#[cfg(test)]
pub fn gen_brick_wall(size: usize, p: &NodeParams) -> Vec<f32> {
    q12_vec_to_f32(gen_brick_wall_q12(size, p))
}

#[cfg(test)]
pub fn gen_checker_tiles(size: usize, p: &NodeParams) -> Vec<f32> {
    q12_vec_to_f32(gen_checker_tiles_q12(size, p))
}

#[cfg(test)]
pub fn gen_wood_grain(size: usize, p: &NodeParams) -> Vec<f32> {
    q12_vec_to_f32(gen_wood_grain_q12(size, p))
}

#[cfg(test)]
pub fn gen_marble_veins(size: usize, p: &NodeParams) -> Vec<f32> {
    q12_vec_to_f32(gen_marble_veins_q12(size, p))
}

#[cfg(test)]
pub fn gen_gradient(size: usize, p: &NodeParams) -> Vec<f32> {
    q12_vec_to_f32(gen_gradient_q12(size, p))
}

// ============================================================================
// Seamless Filters & Combiners (Pure Integer Q12)
// ============================================================================

#[inline(always)]
fn blend_op_q12(va: i32, vb: i32, mode: u8, fac: i32) -> i32 {
    let res = match mode {
        0 => vb,
        1 => (va * vb) >> 12,
        2 => clamp01_q12(va + vb),
        _ => Q12 - (((Q12 - va) * (Q12 - vb)) >> 12),
    };
    clamp01_q12(lerp_q12(va, res, fac))
}

pub fn filter_blend(a: &MapBuffer, b: &MapBuffer, p: &NodeParams) -> MapBuffer {
    let fac = clamp01_q12((p.contrast * Q12) / 100);
    let mode = p.mode % 4;

    if matches!(a, MapBuffer::Color(_)) || matches!(b, MapBuffer::Color(_)) {
        let ca = a.as_color_cow();
        let cb = b.as_color_cow();
        let out = ca
            .iter()
            .zip(cb.iter())
            .map(|(&pa, &pb)| {
                [
                    blend_op_q12(pa[0] as i32, pb[0] as i32, mode, fac) as i16,
                    blend_op_q12(pa[1] as i32, pb[1] as i32, mode, fac) as i16,
                    blend_op_q12(pa[2] as i32, pb[2] as i32, mode, fac) as i16,
                ]
            })
            .collect();
        MapBuffer::Color(out)
    } else {
        let sa = a.as_scalar_cow();
        let sb = b.as_scalar_cow();
        let out = sa
            .iter()
            .zip(sb.iter())
            .map(|(&va, &vb)| blend_op_q12(va, vb, mode, fac))
            .collect();
        MapBuffer::Scalar(out)
    }
}

pub fn filter_levels(input: &MapBuffer, p: &NodeParams) -> MapBuffer {
    let target_mid = (p.roughness * Q12) / 100;
    let gain = (p.contrast * (Q12 * 2)) / 100; // 50 -> 4096 (1.0)
    let map_v = |v: i32| -> i32 { clamp01_q12((((v - 2048) * gain) >> 12) + target_mid) };

    match input {
        MapBuffer::Color(c) => MapBuffer::Color(
            c.iter()
                .map(|&rgb| {
                    [
                        map_v(rgb[0] as i32) as i16,
                        map_v(rgb[1] as i32) as i16,
                        map_v(rgb[2] as i32) as i16,
                    ]
                })
                .collect(),
        ),
        _ => {
            let s = input.as_scalar_cow();
            MapBuffer::Scalar(s.iter().map(|&v| map_v(v)).collect())
        }
    }
}

/// O(size^2) sliding-window separable seamless box blur in pure integer Q12.
pub fn filter_box_blur(input: &MapBuffer, size: usize, p: &NodeParams) -> MapBuffer {
    let radius = p.scale.clamp(1, 6) as usize;
    let win = (radius * 2 + 1) as i64;
    let inv_w_q16 = (65536i64 + win / 2) / win;

    match input {
        MapBuffer::Color(src) => {
            let mut tmp = vec![[0i16; 3]; size * size];
            let mut dst = vec![[0i16; 3]; size * size];
            for y in 0..size {
                let row = y * size;
                let mut acc = [0i32; 3];
                for d in 0..=(radius * 2) {
                    let sx = (size + d - radius) % size;
                    let c = src[row + sx];
                    acc[0] += c[0] as i32;
                    acc[1] += c[1] as i32;
                    acc[2] += c[2] as i32;
                }
                for x in 0..size {
                    tmp[row + x] = [
                        ((acc[0] as i64 * inv_w_q16) >> 16) as i16,
                        ((acc[1] as i64 * inv_w_q16) >> 16) as i16,
                        ((acc[2] as i64 * inv_w_q16) >> 16) as i16,
                    ];
                    let rem_x = (size + x - radius) % size;
                    let add_x = (x + radius + 1) % size;
                    let cr = src[row + rem_x];
                    let ca = src[row + add_x];
                    acc[0] += ca[0] as i32 - cr[0] as i32;
                    acc[1] += ca[1] as i32 - cr[1] as i32;
                    acc[2] += ca[2] as i32 - cr[2] as i32;
                }
            }
            for x in 0..size {
                let mut acc = [0i32; 3];
                for d in 0..=(radius * 2) {
                    let sy = (size + d - radius) % size;
                    let c = tmp[sy * size + x];
                    acc[0] += c[0] as i32;
                    acc[1] += c[1] as i32;
                    acc[2] += c[2] as i32;
                }
                for y in 0..size {
                    dst[y * size + x] = [
                        ((acc[0] as i64 * inv_w_q16) >> 16) as i16,
                        ((acc[1] as i64 * inv_w_q16) >> 16) as i16,
                        ((acc[2] as i64 * inv_w_q16) >> 16) as i16,
                    ];
                    let rem_y = (size + y - radius) % size;
                    let add_y = (y + radius + 1) % size;
                    let cr = tmp[rem_y * size + x];
                    let ca = tmp[add_y * size + x];
                    acc[0] += ca[0] as i32 - cr[0] as i32;
                    acc[1] += ca[1] as i32 - cr[1] as i32;
                    acc[2] += ca[2] as i32 - cr[2] as i32;
                }
            }
            MapBuffer::Color(dst)
        }
        _ => {
            let src = input.as_scalar_cow();
            let mut tmp = vec![0i32; size * size];
            let mut dst = vec![0i32; size * size];
            for y in 0..size {
                let row = y * size;
                let mut acc = 0i32;
                for d in 0..=(radius * 2) {
                    let sx = (size + d - radius) % size;
                    acc += src[row + sx];
                }
                for x in 0..size {
                    tmp[row + x] = ((acc as i64 * inv_w_q16) >> 16) as i32;
                    let rem_x = (size + x - radius) % size;
                    let add_x = (x + radius + 1) % size;
                    acc += src[row + add_x] - src[row + rem_x];
                }
            }
            for x in 0..size {
                let mut acc = 0i32;
                for d in 0..=(radius * 2) {
                    let sy = (size + d - radius) % size;
                    acc += tmp[sy * size + x];
                }
                for y in 0..size {
                    dst[y * size + x] = ((acc as i64 * inv_w_q16) >> 16) as i32;
                    let rem_y = (size + y - radius) % size;
                    let add_y = (y + radius + 1) % size;
                    acc += tmp[add_y * size + x] - tmp[rem_y * size + x];
                }
            }
            MapBuffer::Scalar(dst)
        }
    }
}

pub fn filter_invert(input: &MapBuffer, p: &NodeParams) -> MapBuffer {
    let bias = (p.roughness - 50) * 33; // 0.008 * 4096 ~= 32.77
    match input {
        MapBuffer::Color(c) => MapBuffer::Color(
            c.iter()
                .map(|&rgb| {
                    [
                        clamp01_q12(Q12 - rgb[0] as i32 + bias) as i16,
                        clamp01_q12(Q12 - rgb[1] as i32 + bias) as i16,
                        clamp01_q12(Q12 - rgb[2] as i32 + bias) as i16,
                    ]
                })
                .collect(),
        ),
        _ => {
            let s = input.as_scalar_cow();
            MapBuffer::Scalar(s.iter().map(|&v| clamp01_q12(Q12 - v + bias)).collect())
        }
    }
}

pub fn filter_color_ramp(input: &MapBuffer, p: &NodeParams) -> MapBuffer {
    let s = input.as_scalar_cow();
    let ca = rgb_u32_to_q12(p.color_a);
    let cb = rgb_u32_to_q12(p.color_b);
    let cc = rgb_u32_to_q12(p.color_c);
    let gain = contrast_gain_q12(p.contrast);
    let out = s
        .iter()
        .map(|&v| {
            let t = apply_contrast_q12(v, gain);
            if t < 2048 {
                let u = t << 1;
                [
                    lerp_q12(ca[0], cb[0], u) as i16,
                    lerp_q12(ca[1], cb[1], u) as i16,
                    lerp_q12(ca[2], cb[2], u) as i16,
                ]
            } else {
                let u = (t - 2048) << 1;
                [
                    lerp_q12(cb[0], cc[0], u) as i16,
                    lerp_q12(cb[1], cc[1], u) as i16,
                    lerp_q12(cb[2], cc[2], u) as i16,
                ]
            }
        })
        .collect();
    MapBuffer::Color(out)
}

/// Seamless wrap-around 3x3 Sobel Height-to-Normal baking into unit Q12 tangent-space normals
/// (`strength_q8 = round(strength * 256)`). Zero floats!
pub fn sobel_height_to_normal_q12(height: &[i32], size: usize, strength_q8: i32) -> Vec<[i16; 3]> {
    let mut out = vec![[0i16, 0, Q12 as i16]; size * size];
    if size == 0 {
        return out;
    }
    for y in 0..size {
        let ym = if y == 0 { size - 1 } else { y - 1 };
        let yp = if y + 1 == size { 0 } else { y + 1 };
        let row_m = ym * size;
        let row_c = y * size;
        let row_p = yp * size;
        for x in 0..size {
            let xm = if x == 0 { size - 1 } else { x - 1 };
            let xp = if x + 1 == size { 0 } else { x + 1 };

            let tl = height[row_m + xm];
            let tm = height[row_m + x];
            let tr = height[row_m + xp];
            let ml = height[row_c + xm];
            let mr = height[row_c + xp];
            let bl = height[row_p + xm];
            let bm = height[row_p + x];
            let br = height[row_p + xp];

            let dx = (tr + (mr << 1) + br) - (tl + (ml << 1) + bl);
            let dy = (bl + (bm << 1) + br) - (tl + (tm << 1) + tr);
            if dx == 0 && dy == 0 {
                continue; // Already initialized to [0, 0, 4096]
            }
            // strength * 0.25 = strength_q8 / 1024
            let nx = (-dx * strength_q8) >> 10;
            let ny = (-dy * strength_q8) >> 10;
            let len_sq = (nx as i64) * (nx as i64) + (ny as i64) * (ny as i64) + (Q12 as i64 * Q12 as i64);
            let len = isqrt_u64(len_sq as u64).max(1) as i64;
            out[row_c + x] = [
                ((nx as i64 * Q12 as i64) / len) as i16,
                ((ny as i64 * Q12 as i64) / len) as i16,
                ((Q12 as i64 * Q12 as i64) / len) as i16,
            ];
        }
    }
    out
}

/// Public f32 wrapper for host unit tests (delegates directly to fixed-point Sobel).
#[cfg(test)]
pub fn sobel_height_to_normal(height: &[f32], size: usize, strength: f32) -> Vec<[f32; 3]> {
    let h_q12: Vec<i32> = height.iter().map(|&v| clamp01_q12((v * 4096.0 + 0.5) as i32)).collect();
    let str_q8 = (strength * 256.0 + 0.5) as i32;
    let normals = sobel_height_to_normal_q12(&h_q12, size, str_q8);
    normals
        .into_iter()
        .map(|n| [n[0] as f32 * (1.0 / 4096.0), n[1] as f32 * (1.0 / 4096.0), n[2] as f32 * (1.0 / 4096.0)])
        .collect()
}

// ============================================================================
// Topological DAG Evaluator -> 5 Seamless PBR Maps (100% Pure Integer Q12)
// ============================================================================

pub fn evaluate_graph(graph: &MaterialGraph) -> PbrMaps {
    let size = if graph.map_size >= 256 { 256usize } else { 128usize };
    let n_px = size * size;
    let order = graph.topo_order();

    let mut results: Vec<(u32, MapBuffer)> = Vec::with_capacity(graph.nodes.len());
    let default_scalar = MapBuffer::Scalar(vec![2048i32; n_px]);

    fn get_input<'a>(
        graph: &MaterialGraph,
        results: &'a [(u32, MapBuffer)],
        to_node: u32,
        to_pin: u8,
    ) -> Option<&'a MapBuffer> {
        let edge = graph
            .edges
            .iter()
            .find(|e| e.to_node == to_node && e.to_pin == to_pin)?;
        results
            .iter()
            .find(|(id, _)| *id == edge.from_node)
            .map(|(_, buf)| buf)
    }

    let mut out_node_id: Option<u32> = None;
    let mut out_params = NodeParams::default_for(NodeKind::PbrOutput);

    for node_id in order {
        let Some(node) = graph.find_node(node_id) else {
            continue;
        };
        let p = &node.params;
        match node.kind {
            NodeKind::PerlinFbm => {
                results.push((node_id, MapBuffer::Scalar(gen_perlin_fbm_q12(size, p))));
            }
            NodeKind::Voronoi => {
                results.push((node_id, MapBuffer::Scalar(gen_voronoi_q12(size, p))));
            }
            NodeKind::BrickWall => {
                results.push((node_id, MapBuffer::Scalar(gen_brick_wall_q12(size, p))));
            }
            NodeKind::CheckerTiles => {
                results.push((node_id, MapBuffer::Scalar(gen_checker_tiles_q12(size, p))));
            }
            NodeKind::WoodGrain => {
                results.push((node_id, MapBuffer::Scalar(gen_wood_grain_q12(size, p))));
            }
            NodeKind::MarbleVeins => {
                results.push((node_id, MapBuffer::Scalar(gen_marble_veins_q12(size, p))));
            }
            NodeKind::Gradient => {
                results.push((node_id, MapBuffer::Scalar(gen_gradient_q12(size, p))));
            }
            NodeKind::Blend => {
                let a = get_input(graph, &results, node_id, 0).unwrap_or(&default_scalar);
                let b = get_input(graph, &results, node_id, 1).unwrap_or(&default_scalar);
                let res = filter_blend(a, b, p);
                results.push((node_id, res));
            }
            NodeKind::Levels => {
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_scalar);
                let res = filter_levels(inp, p);
                results.push((node_id, res));
            }
            NodeKind::BoxBlur => {
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_scalar);
                let res = filter_box_blur(inp, size, p);
                results.push((node_id, res));
            }
            NodeKind::Invert => {
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_scalar);
                let res = filter_invert(inp, p);
                results.push((node_id, res));
            }
            NodeKind::ColorRamp => {
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_scalar);
                let res = filter_color_ramp(inp, p);
                results.push((node_id, res));
            }
            NodeKind::HeightToNormal => {
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_scalar);
                let h = inp.as_scalar_cow();
                let strength_q8 = (p.normal_strength * 256) / 10;
                results.push((
                    node_id,
                    MapBuffer::Normal(sobel_height_to_normal_q12(&h, size, strength_q8)),
                ));
            }
            NodeKind::PbrOutput => {
                out_node_id = Some(node_id);
                out_params = p.clone();
            }
        }
    }

    let sz_u32 = size as u32;
    let mut albedo = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 128, 255)).unwrap();
    let mut roughness = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 128, 255)).unwrap();
    let mut metallic = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(0, 0, 0, 255)).unwrap();
    let mut normal = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 255, 255)).unwrap();
    let mut height = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 128, 255)).unwrap();

    // Borrow directly from `results` (ZERO unnecessary full-buffer clones!)
    let alb_buf = out_node_id.and_then(|oid| get_input(graph, &results, oid, 0));
    let rgh_buf = out_node_id.and_then(|oid| get_input(graph, &results, oid, 1));
    let met_buf = out_node_id.and_then(|oid| get_input(graph, &results, oid, 2));
    let nrm_buf = out_node_id.and_then(|oid| get_input(graph, &results, oid, 3));
    let hgt_buf = out_node_id.and_then(|oid| get_input(graph, &results, oid, 4));

    let out_gain = contrast_gain_q12(out_params.contrast);
    let has_contrast = out_params.contrast != 50;

    // 1. Pack Albedo
    if let Some(buf) = alb_buf {
        let col = buf.as_color_cow();
        if has_contrast {
            for i in 0..n_px {
                let a = col[i];
                albedo.pixels[i] = RgbaImage::pack(
                    u8_from_q12(apply_contrast_q12(a[0] as i32, out_gain)),
                    u8_from_q12(apply_contrast_q12(a[1] as i32, out_gain)),
                    u8_from_q12(apply_contrast_q12(a[2] as i32, out_gain)),
                    255,
                );
            }
        } else {
            for i in 0..n_px {
                let a = col[i];
                albedo.pixels[i] = RgbaImage::pack(
                    u8_from_q12(a[0] as i32),
                    u8_from_q12(a[1] as i32),
                    u8_from_q12(a[2] as i32),
                    255,
                );
            }
        }
    } else {
        let fb = rgb_u32_to_q12(out_params.color_b);
        let packed = RgbaImage::pack(
            u8_from_q12(apply_contrast_q12(fb[0], out_gain)),
            u8_from_q12(apply_contrast_q12(fb[1], out_gain)),
            u8_from_q12(apply_contrast_q12(fb[2], out_gain)),
            255,
        );
        albedo.pixels.fill(packed);
    }

    // 2. Pack Roughness
    if let Some(buf) = rgh_buf {
        let r = buf.as_scalar_cow();
        for i in 0..n_px {
            let rv = u8_from_q12(r[i]);
            roughness.pixels[i] = RgbaImage::pack(rv, rv, rv, 255);
        }
    } else {
        let rv = u8_from_q12(clamp01_q12((out_params.roughness * Q12) / 100));
        roughness.pixels.fill(RgbaImage::pack(rv, rv, rv, 255));
    }

    // 3. Pack Metallic
    if let Some(buf) = met_buf {
        let m = buf.as_scalar_cow();
        for i in 0..n_px {
            let mv = u8_from_q12(m[i]);
            metallic.pixels[i] = RgbaImage::pack(mv, mv, mv, 255);
        }
    } else {
        let mv = u8_from_q12(clamp01_q12((out_params.metallic * Q12) / 100));
        metallic.pixels.fill(RgbaImage::pack(mv, mv, mv, 255));
    }

    // 4. Pack Height (and reuse for fallback Normal if Normal pin unconnected)
    let h_cow: Option<Cow<'_, [i32]>> = hgt_buf.map(|b| b.as_scalar_cow());
    if let Some(ref h) = h_cow {
        for i in 0..n_px {
            let hv = u8_from_q12(h[i]);
            height.pixels[i] = RgbaImage::pack(hv, hv, hv, 255);
        }
    } else {
        height.pixels.fill(RgbaImage::pack(128, 128, 128, 255));
    }

    // 5. Pack Normal (scaled by PbrOutput normal_strength, 50 = 1.0x)
    let n_scale_q8 = (out_params.normal_strength * 256) / 50; // 50 -> 256 (1.0x)
    let n_cow: Cow<'_, [[i16; 3]]> = if let Some(buf) = nrm_buf {
        buf.as_normal_cow(size)
    } else if let Some(ref h) = h_cow {
        Cow::Owned(sobel_height_to_normal_q12(h, size, 3 * 256))
    } else {
        Cow::Owned(vec![[0i16, 0, Q12 as i16]; n_px])
    };

    if n_scale_q8 == 256 {
        for i in 0..n_px {
            let n = n_cow[i];
            let nr = (((n[0] as i32 + Q12) * 255 + Q12) >> 13).clamp(0, 255) as u8;
            let ng = (((n[1] as i32 + Q12) * 255 + Q12) >> 13).clamp(0, 255) as u8;
            let nb = (((n[2] as i32 + Q12) * 255 + Q12) >> 13).clamp(0, 255) as u8;
            normal.pixels[i] = RgbaImage::pack(nr, ng, nb, 255);
        }
    } else {
        for i in 0..n_px {
            let n = n_cow[i];
            let nx = (n[0] as i32 * n_scale_q8) >> 8;
            let ny = (n[1] as i32 * n_scale_q8) >> 8;
            let nz = (n[2] as i32).max(205);
            let (ux, uy, uz) = if nx == 0 && ny == 0 {
                (0, 0, Q12)
            } else {
                let len_sq = (nx as i64) * (nx as i64) + (ny as i64) * (ny as i64) + (nz as i64) * (nz as i64);
                let len = isqrt_u64(len_sq as u64).max(1) as i64;
                (
                    ((nx as i64 * Q12 as i64) / len) as i32,
                    ((ny as i64 * Q12 as i64) / len) as i32,
                    ((nz as i64 * Q12 as i64) / len) as i32,
                )
            };
            let nr = (((ux + Q12) * 255 + Q12) >> 13).clamp(0, 255) as u8;
            let ng = (((uy + Q12) * 255 + Q12) >> 13).clamp(0, 255) as u8;
            let nb = (((uz + Q12) * 255 + Q12) >> 13).clamp(0, 255) as u8;
            normal.pixels[i] = RgbaImage::pack(nr, ng, nb, 255);
        }
    }

    PbrMaps {
        size: sz_u32,
        albedo,
        roughness,
        metallic,
        normal,
        height,
    }
}
