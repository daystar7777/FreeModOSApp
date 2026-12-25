//! Seamless tileable procedural generators, filters/combiners, Sobel Height-to-Normal baking,
//! and topological DAG evaluator for MaterialStudio Pro.
//!
//! All buffers live strictly on the heap (`Vec`), keeping stack frames tiny for FreeModOS 64 KiB stacks.

use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

use crate::graph::{MaterialGraph, NodeKind, NodeParams};
use crate::math::{
    clamp01, clampf, cosf, fabsf, floorf, fractf, hash2_f32, hash2_u32, lerp, lerp_rgb, luma,
    normalize3, powf, rgb_u32_to_f32, sinf, smootherstep, smoothstep, sqrtf, u8_from_f32, TAU,
};

#[derive(Debug, Clone)]
pub enum MapBuffer {
    Scalar(Vec<f32>),
    Color(Vec<[f32; 3]>),
    Normal(Vec<[f32; 3]>),
}

impl MapBuffer {
    pub fn as_scalar(&self) -> Vec<f32> {
        match self {
            MapBuffer::Scalar(v) => v.clone(),
            MapBuffer::Color(v) => v.iter().map(|&c| luma(c)).collect(),
            MapBuffer::Normal(v) => v.iter().map(|&n| clamp01(n[2] * 0.5 + 0.5)).collect(),
        }
    }

    pub fn as_color(&self) -> Vec<[f32; 3]> {
        match self {
            MapBuffer::Color(v) => v.clone(),
            MapBuffer::Scalar(v) => v.iter().map(|&s| [s, s, s]).collect(),
            MapBuffer::Normal(v) => v
                .iter()
                .map(|&n| [clamp01(n[0] * 0.5 + 0.5), clamp01(n[1] * 0.5 + 0.5), clamp01(n[2] * 0.5 + 0.5)])
                .collect(),
        }
    }

    pub fn as_normal(&self, size: usize) -> Vec<[f32; 3]> {
        match self {
            MapBuffer::Normal(v) => v.clone(),
            MapBuffer::Scalar(v) => sobel_height_to_normal(v, size, 4.5),
            MapBuffer::Color(v) => {
                let h: Vec<f32> = v.iter().map(|&c| luma(c)).collect();
                sobel_height_to_normal(&h, size, 4.5)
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
// Seamless Tileable Periodic Noise Primitives
// ============================================================================

/// 2D seamless periodic gradient Perlin noise on `[0, 1) x [0, 1)` with integer tile period `(px, py)`.
#[inline]
fn periodic_perlin_2d(u: f32, v: f32, px: i32, py: i32, seed: u32) -> f32 {
    let gx = u * (px as f32);
    let gy = v * (py as f32);
    let fx = floorf(gx);
    let fy = floorf(gy);
    let tx = gx - fx;
    let ty = gy - fy;

    let ix0 = (fx as i32).rem_euclid(px);
    let iy0 = (fy as i32).rem_euclid(py);
    let ix1 = (ix0 + 1) % px;
    let iy1 = (iy0 + 1) % py;

    let grad_dot = |ix: i32, iy: i32, dx: f32, dy: f32| -> f32 {
        let h = hash2_u32(ix, iy, seed) & 7;
        match h {
            0 => dx + dy,
            1 => -dx + dy,
            2 => dx - dy,
            3 => -dx - dy,
            4 => dx * 1.4142,
            5 => -dx * 1.4142,
            6 => dy * 1.4142,
            _ => -dy * 1.4142,
        }
    };

    let n00 = grad_dot(ix0, iy0, tx, ty);
    let n10 = grad_dot(ix1, iy0, tx - 1.0, ty);
    let n01 = grad_dot(ix0, iy1, tx, ty - 1.0);
    let n11 = grad_dot(ix1, iy1, tx - 1.0, ty - 1.0);

    let sx = smootherstep(tx);
    let sy = smootherstep(ty);
    let nx0 = lerp(n00, n10, sx);
    let nx1 = lerp(n01, n11, sx);
    clamp01(lerp(nx0, nx1, sy) * 0.5 + 0.5)
}

/// Seamless periodic FBM with optional anisotropic period `(px, py)` and ridged mode.
#[inline]
fn periodic_fbm(
    u: f32,
    v: f32,
    px: i32,
    py: i32,
    octaves: i32,
    persistence: f32,
    seed: u32,
    ridged: bool,
) -> f32 {
    let oct = octaves.clamp(1, 6);
    let mut amp = 1.0f32;
    let mut sum = 0.0f32;
    let mut norm = 0.0f32;
    let mut freq_x = px.max(1);
    let mut freq_y = py.max(1);
    for o in 0..oct {
        let mut n = periodic_perlin_2d(u, v, freq_x, freq_y, seed.wrapping_add((o as u32) * 97));
        if ridged {
            n = 1.0 - fabsf(n * 2.0 - 1.0);
            n = n * n;
        }
        sum += n * amp;
        norm += amp;
        amp *= persistence;
        freq_x = (freq_x * 2).min(256);
        freq_y = (freq_y * 2).min(256);
    }
    if norm > 0.0 {
        clamp01(sum / norm)
    } else {
        0.5
    }
}

#[inline]
fn apply_contrast_scalar(v: f32, contrast_param: i32) -> f32 {
    // contrast_param = 50 -> gain 1.0; 0 -> 0.2; 100 -> 2.4; 200 -> 5.0
    let gain = if contrast_param <= 50 {
        0.2 + (contrast_param as f32) * (0.8 / 50.0)
    } else {
        1.0 + ((contrast_param - 50) as f32) * (2.6 / 100.0)
    };
    clamp01((v - 0.5) * gain + 0.5)
}

// ============================================================================
// Seamless Generators
// ============================================================================

pub fn gen_perlin_fbm(size: usize, p: &NodeParams) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let inv = 1.0 / (size as f32);
    let scale = p.scale.max(1);
    let persistence = clampf(0.25 + (p.roughness as f32) * 0.005, 0.2, 0.8);
    let ridged = (p.mode % 2) == 1;
    let seed = p.seed as u32;
    for y in 0..size {
        let v = (y as f32) * inv;
        let row = y * size;
        for x in 0..size {
            let u = (x as f32) * inv;
            let val = periodic_fbm(u, v, scale, scale, p.octaves, persistence, seed, ridged);
            out[row + x] = apply_contrast_scalar(val, p.contrast);
        }
    }
    out
}

pub fn gen_voronoi(size: usize, p: &NodeParams) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let inv = 1.0 / (size as f32);
    let period = p.scale.clamp(1, 32);
    let seed = p.seed as u32;
    let jitter = clampf(0.35 + (p.roughness as f32) * 0.006, 0.2, 0.95);
    let mode = p.mode % 3;

    // Precompute cell feature points on heap for blazing-fast tileable Voronoi!
    let p_usize = period as usize;
    let mut pts_x = vec![0.0f32; p_usize * p_usize];
    let mut pts_y = vec![0.0f32; p_usize * p_usize];
    for cy in 0..p_usize {
        for cx in 0..p_usize {
            let rx = hash2_f32(cx as i32, cy as i32, seed.wrapping_add(11));
            let ry = hash2_f32(cx as i32, cy as i32, seed.wrapping_add(29));
            pts_x[cy * p_usize + cx] = 0.5 + (rx - 0.5) * jitter;
            pts_y[cy * p_usize + cx] = 0.5 + (ry - 0.5) * jitter;
        }
    }

    for y in 0..size {
        let gy = (y as f32) * inv * (period as f32);
        let iy = floorf(gy) as i32;
        let fy = gy - (iy as f32);
        let row = y * size;
        for x in 0..size {
            let gx = (x as f32) * inv * (period as f32);
            let ix = floorf(gx) as i32;
            let fx = gx - (ix as f32);

            let mut d1 = 100.0f32;
            let mut d2 = 100.0f32;
            let mut cell_id = 0u32;

            for dy in -1..=1 {
                let ncy = (iy + dy).rem_euclid(period) as usize;
                let r_off = ncy * p_usize;
                for dx in -1..=1 {
                    let ncx = (ix + dx).rem_euclid(period) as usize;
                    let idx = r_off + ncx;
                    let px = (dx as f32) + pts_x[idx] - fx;
                    let py = (dy as f32) + pts_y[idx] - fy;
                    let d = sqrtf(px * px + py * py);
                    if d < d1 {
                        d2 = d1;
                        d1 = d;
                        cell_id = idx as u32;
                    } else if d < d2 {
                        d2 = d;
                    }
                }
            }

            let raw = match mode {
                0 => clamp01(d1 * 1.15),
                1 => {
                    // F2 - F1 beveled armor plates with crisp grooves + subtle per-plate height
                    let edge = smoothstep(clamp01((d2 - d1) * 5.2));
                    let plate_var = 0.84 + 0.16 * hash2_f32(cell_id as i32, 3, seed);
                    clamp01(edge * plate_var)
                }
                _ => clamp01(1.0 - d1 * 1.2),
            };
            out[row + x] = apply_contrast_scalar(raw, p.contrast);
        }
    }
    out
}

pub fn gen_brick_wall(size: usize, p: &NodeParams) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let inv = 1.0 / (size as f32);
    let cols = p.scale.clamp(1, 24);
    let rows = (cols * 2).clamp(2, 48); // Always even for seamless running-bond stagger!
    let mortar_x = clampf((p.roughness as f32) * 0.0045, 0.015, 0.22);
    let mortar_y = clampf((p.roughness as f32) * 0.009, 0.03, 0.34);
    let bevel = clampf(0.18 - (p.contrast as f32) * 0.0011, 0.025, 0.16);
    let seed = p.seed as u32;

    for y in 0..size {
        let v = (y as f32) * inv;
        let gy = v * (rows as f32);
        let row_idx = (floorf(gy) as i32).rem_euclid(rows);
        let ly = fractf(gy);
        let stagger = if (row_idx & 1) == 1 { 0.5 } else { 0.0 };
        let r_off = y * size;

        let dy_edge = if ly < 0.5 { ly } else { 1.0 - ly };
        let vy = smoothstep((dy_edge - mortar_y * 0.5) / bevel);

        for x in 0..size {
            let u = (x as f32) * inv;
            let gx = u * (cols as f32) + stagger;
            let col_idx = (floorf(gx) as i32).rem_euclid(cols);
            let lx = fractf(gx);

            let dx_edge = if lx < 0.5 { lx } else { 1.0 - lx };
            let vx = smoothstep((dx_edge - mortar_x * 0.5) / (bevel * 0.65));

            let mask = vx * vy;
            let brick_var = 0.72 + 0.28 * hash2_f32(col_idx, row_idx, seed);
            let mortar_h = 0.08 + 0.06 * periodic_perlin_2d(u, v, cols * 3, rows * 2, seed + 5);
            out[r_off + x] = clamp01(lerp(mortar_h, brick_var, mask));
        }
    }
    out
}

pub fn gen_checker_tiles(size: usize, p: &NodeParams) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let inv = 1.0 / (size as f32);
    let scale = p.scale.clamp(1, 32);
    let mode = p.mode % 3;

    for y in 0..size {
        let v = (y as f32) * inv;
        let r_off = y * size;
        for x in 0..size {
            let u = (x as f32) * inv;
            let raw = match mode {
                0 => {
                    // Seamless beveled Checker (2*scale period)
                    let gx = u * ((scale * 2) as f32);
                    let gy = v * ((scale * 2) as f32);
                    let ix = (floorf(gx) as i32).rem_euclid(scale * 2);
                    let iy = (floorf(gy) as i32).rem_euclid(scale * 2);
                    let fx = fractf(gx);
                    let fy = fractf(gy);
                    let edge = (if fx < 0.5 { fx } else { 1.0 - fx })
                        .min(if fy < 0.5 { fy } else { 1.0 - fy });
                    let bev = smoothstep(edge * 8.0);
                    if ((ix + iy) & 1) == 0 {
                        0.75 + 0.25 * bev
                    } else {
                        0.15 + 0.10 * bev
                    }
                }
                1 => {
                    // Seamless 2x2 Twill Carbon Fiber Weave (period = 4 * max(1, scale/2))
                    let period = (scale.max(2) * 2).min(64);
                    let gx = u * (period as f32);
                    let gy = v * (period as f32);
                    let ix = (floorf(gx) as i32).rem_euclid(period);
                    let iy = (floorf(gy) as i32).rem_euclid(period);
                    let fx = fractf(gx);
                    let fy = fractf(gy);
                    let phase = (ix + iy) & 3;
                    let warp = phase < 2; // 2x2 diagonal twill!
                    let (along, across) = if warp { (fx, fy) } else { (fy, fx) };
                    // Elliptical arched carbon tow bundle with micro-filament ripples
                    let arch_across = sinf(across * core::f32::consts::PI);
                    let arch_along = 0.55 + 0.45 * sinf(along * core::f32::consts::PI);
                    let micro = 0.90 + 0.10 * sinf(across * TAU * 5.0);
                    let strand = arch_across * arch_along * micro;
                    let base = if warp { 0.88 } else { 0.64 };
                    clamp01(0.10 + base * strand)
                }
                _ => {
                    // Seamless Grout Tiles
                    let gx = u * (scale as f32);
                    let gy = v * (scale as f32);
                    let fx = fractf(gx);
                    let fy = fractf(gy);
                    let grout = clampf(0.03 + (p.roughness as f32) * 0.002, 0.02, 0.22);
                    let dx = if fx < 0.5 { fx } else { 1.0 - fx };
                    let dy = if fy < 0.5 { fy } else { 1.0 - fy };
                    let mask = smoothstep((dx - grout) * 14.0) * smoothstep((dy - grout) * 14.0);
                    0.12 + 0.84 * mask
                }
            };
            out[r_off + x] = apply_contrast_scalar(raw, p.contrast);
        }
    }
    out
}

pub fn gen_wood_grain(size: usize, p: &NodeParams) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let inv = 1.0 / (size as f32);
    let scale = p.scale.clamp(1, 32);
    let seed = p.seed as u32;
    let persistence = clampf(0.35 + (p.roughness as f32) * 0.004, 0.25, 0.78);
    let brushed_aniso = p.metallic >= 70; // Anisotropic horizontal brushed streaks mode!

    for y in 0..size {
        let v = (y as f32) * inv;
        let r_off = y * size;
        for x in 0..size {
            let u = (x as f32) * inv;
            let val = if brushed_aniso {
                // Seamless horizontal brushed metal streaks (low freq X, high freq Y)
                let streak1 = periodic_fbm(u, v, 2, (scale * 4).min(96), p.octaves, persistence, seed, false);
                let streak2 = periodic_perlin_2d(u, v, 4, (scale * 8).min(128), seed + 31);
                clamp01(streak1 * 0.65 + streak2 * 0.35)
            } else {
                // Seamless organic wood grain rings + longitudinal fiber streaks
                let warp = periodic_fbm(u, v, scale.max(2), (scale / 2).max(1), p.octaves, persistence, seed, false);
                let rings_in = u * (scale as f32) * 2.0 + (warp - 0.5) * 3.4;
                let rings = 0.5 + 0.5 * sinf(rings_in * TAU);
                let ring_sharp = powf(clampf(rings, 0.001, 1.0), 0.72);
                let fibers = periodic_perlin_2d(u, v, (scale * 6).min(96), scale.max(2), seed + 73);
                clamp01(ring_sharp * 0.74 + fibers * 0.26)
            };
            out[r_off + x] = apply_contrast_scalar(val, p.contrast);
        }
    }
    out
}

pub fn gen_marble_veins(size: usize, p: &NodeParams) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let inv = 1.0 / (size as f32);
    let scale = p.scale.clamp(1, 24);
    let seed = p.seed as u32;
    let persistence = clampf(0.40 + (p.roughness as f32) * 0.0035, 0.30, 0.78);

    for y in 0..size {
        let v = (y as f32) * inv;
        let r_off = y * size;
        for x in 0..size {
            let u = (x as f32) * inv;
            let turb = periodic_fbm(u, v, scale * 2, scale * 2, p.octaves, persistence, seed, true);
            let turb2 = periodic_fbm(u, v, scale, scale, (p.octaves - 1).max(1), 0.55, seed + 41, false);
            // Periodic diagonal wave + turbulent warp => seamless marble veining!
            let phase = ((u + v) * (scale as f32) + turb * 2.1 + turb2 * 0.8) * TAU;
            let vein = fabsf(sinf(phase));
            // Mostly bright stone with crisp dark veins
            let stone = powf(clampf(vein, 0.001, 1.0), 0.42);
            let secondary = 0.85 + 0.15 * turb2;
            out[r_off + x] = apply_contrast_scalar(clamp01(stone * secondary), p.contrast);
        }
    }
    out
}

pub fn gen_gradient(size: usize, p: &NodeParams) -> Vec<f32> {
    let mut out = vec![0.0f32; size * size];
    let inv = 1.0 / (size as f32);
    let scale = p.scale.clamp(1, 32) as f32;
    let mode = p.mode % 4;

    for y in 0..size {
        let v = (y as f32) * inv;
        let r_off = y * size;
        for x in 0..size {
            let u = (x as f32) * inv;
            let raw = match mode {
                0 => 0.5 - 0.5 * cosf(u * scale * TAU), // Seamless periodic Linear X
                1 => 0.5 - 0.5 * cosf(v * scale * TAU), // Seamless periodic Linear Y
                2 => {
                    // Seamless tiled Radial dome
                    let dx = fractf(u * scale) - 0.5;
                    let dy = fractf(v * scale) - 0.5;
                    let r = sqrtf(dx * dx + dy * dy) * 2.0;
                    1.0 - smoothstep(clamp01(r))
                }
                _ => {
                    // Seamless tiled Diamond
                    let dx = fabsf(fractf(u * scale) * 2.0 - 1.0);
                    let dy = fabsf(fractf(v * scale) * 2.0 - 1.0);
                    clamp01(1.0 - (dx + dy) * 0.5)
                }
            };
            out[r_off + x] = apply_contrast_scalar(raw, p.contrast);
        }
    }
    out
}

// ============================================================================
// Seamless Filters & Combiners
// ============================================================================

pub fn filter_blend(a: &MapBuffer, b: &MapBuffer, p: &NodeParams) -> MapBuffer {
    let fac = clamp01((p.contrast as f32) * 0.01);
    let mode = p.mode % 4;
    let blend_op = |va: f32, vb: f32| -> f32 {
        let res = match mode {
            0 => vb,                        // Mix
            1 => va * vb,                   // Multiply
            2 => clamp01(va + vb),          // Add
            _ => 1.0 - (1.0 - va) * (1.0 - vb), // Screen
        };
        clamp01(lerp(va, res, fac))
    };

    if matches!(a, MapBuffer::Color(_)) || matches!(b, MapBuffer::Color(_)) {
        let ca = a.as_color();
        let cb = b.as_color();
        let out = ca
            .iter()
            .zip(cb.iter())
            .map(|(&pa, &pb)| [blend_op(pa[0], pb[0]), blend_op(pa[1], pb[1]), blend_op(pa[2], pb[2])])
            .collect();
        MapBuffer::Color(out)
    } else {
        let sa = a.as_scalar();
        let sb = b.as_scalar();
        let out = sa
            .iter()
            .zip(sb.iter())
            .map(|(&va, &vb)| blend_op(va, vb))
            .collect();
        MapBuffer::Scalar(out)
    }
}

pub fn filter_levels(input: &MapBuffer, p: &NodeParams) -> MapBuffer {
    // Brightness target centered around roughness (0..100 -> 0.0..1.0), contrast centered around 50
    let target_mid = (p.roughness as f32) * 0.01;
    let gain = (p.contrast as f32) * 0.02; // 50 -> 1.0, 25 -> 0.5, 100 -> 2.0
    let map_v = |v: f32| -> f32 { clamp01((v - 0.5) * gain + target_mid) };

    match input {
        MapBuffer::Color(c) => MapBuffer::Color(
            c.iter()
                .map(|&rgb| [map_v(rgb[0]), map_v(rgb[1]), map_v(rgb[2])])
                .collect(),
        ),
        _ => {
            let s = input.as_scalar();
            MapBuffer::Scalar(s.into_iter().map(map_v).collect())
        }
    }
}

pub fn filter_box_blur(input: &MapBuffer, size: usize, p: &NodeParams) -> MapBuffer {
    let radius = p.scale.clamp(1, 6) as isize;
    let win = (radius * 2 + 1) as f32;
    let inv_w = 1.0 / win;
    let sz = size as isize;

    match input {
        MapBuffer::Color(src) => {
            let mut tmp = vec![[0.0f32; 3]; size * size];
            let mut dst = vec![[0.0f32; 3]; size * size];
            for y in 0..size {
                let row = y * size;
                for x in 0..size {
                    let mut acc = [0.0f32; 3];
                    for dx in -radius..=radius {
                        let sx = ((x as isize + dx).rem_euclid(sz)) as usize;
                        let c = src[row + sx];
                        acc[0] += c[0];
                        acc[1] += c[1];
                        acc[2] += c[2];
                    }
                    tmp[row + x] = [acc[0] * inv_w, acc[1] * inv_w, acc[2] * inv_w];
                }
            }
            for y in 0..size {
                let row = y * size;
                for x in 0..size {
                    let mut acc = [0.0f32; 3];
                    for dy in -radius..=radius {
                        let sy = ((y as isize + dy).rem_euclid(sz)) as usize;
                        let c = tmp[sy * size + x];
                        acc[0] += c[0];
                        acc[1] += c[1];
                        acc[2] += c[2];
                    }
                    dst[row + x] = [acc[0] * inv_w, acc[1] * inv_w, acc[2] * inv_w];
                }
            }
            MapBuffer::Color(dst)
        }
        _ => {
            let src = input.as_scalar();
            let mut tmp = vec![0.0f32; size * size];
            let mut dst = vec![0.0f32; size * size];
            for y in 0..size {
                let row = y * size;
                for x in 0..size {
                    let mut acc = 0.0f32;
                    for dx in -radius..=radius {
                        let sx = ((x as isize + dx).rem_euclid(sz)) as usize;
                        acc += src[row + sx];
                    }
                    tmp[row + x] = acc * inv_w;
                }
            }
            for y in 0..size {
                let row = y * size;
                for x in 0..size {
                    let mut acc = 0.0f32;
                    for dy in -radius..=radius {
                        let sy = ((y as isize + dy).rem_euclid(sz)) as usize;
                        acc += tmp[sy * size + x];
                    }
                    dst[row + x] = acc * inv_w;
                }
            }
            MapBuffer::Scalar(dst)
        }
    }
}

pub fn filter_invert(input: &MapBuffer, p: &NodeParams) -> MapBuffer {
    // Allow subtle roughness bias if roughness != 50
    let bias = ((p.roughness - 50) as f32) * 0.008;
    match input {
        MapBuffer::Color(c) => MapBuffer::Color(
            c.iter()
                .map(|&rgb| [clamp01(1.0 - rgb[0] + bias), clamp01(1.0 - rgb[1] + bias), clamp01(1.0 - rgb[2] + bias)])
                .collect(),
        ),
        _ => {
            let s = input.as_scalar();
            MapBuffer::Scalar(s.into_iter().map(|v| clamp01(1.0 - v + bias)).collect())
        }
    }
}

pub fn filter_color_ramp(input: &MapBuffer, p: &NodeParams) -> MapBuffer {
    let s = input.as_scalar();
    let ca = rgb_u32_to_f32(p.color_a);
    let cb = rgb_u32_to_f32(p.color_b);
    let cc = rgb_u32_to_f32(p.color_c);
    let out = s
        .into_iter()
        .map(|v| {
            let t = apply_contrast_scalar(v, p.contrast);
            if t < 0.5 {
                lerp_rgb(ca, cb, t * 2.0)
            } else {
                lerp_rgb(cb, cc, (t - 0.5) * 2.0)
            }
        })
        .collect();
    MapBuffer::Color(out)
}

/// Seamless wrap-around 3x3 Sobel Height-to-Normal baking into unit tangent-space normals.
pub fn sobel_height_to_normal(height: &[f32], size: usize, strength: f32) -> Vec<[f32; 3]> {
    let mut out = vec![[0.0f32, 0.0, 1.0]; size * size];
    if size == 0 {
        return out;
    }
    let scale = strength * 0.25;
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

            let dx = (tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl);
            let dy = (bl + 2.0 * bm + br) - (tl + 2.0 * tm + tr);
            out[row_c + x] = normalize3(-dx * scale, -dy * scale, 1.0);
        }
    }
    out
}

// ============================================================================
// Topological DAG Evaluator -> 5 Seamless PBR Maps
// ============================================================================

pub fn evaluate_graph(graph: &MaterialGraph) -> PbrMaps {
    let size = if graph.map_size >= 256 { 256usize } else { 128usize };
    let n_px = size * size;
    let order = graph.topo_order();

    // Store evaluated node buffers keyed by node_id (small N <= 24)
    let mut results: Vec<(u32, MapBuffer)> = Vec::with_capacity(graph.nodes.len());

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

    let mut out_albedo: Option<Vec<[f32; 3]>> = None;
    let mut out_roughness: Option<Vec<f32>> = None;
    let mut out_metallic: Option<Vec<f32>> = None;
    let mut out_normal: Option<Vec<[f32; 3]>> = None;
    let mut out_height: Option<Vec<f32>> = None;
    let mut out_params = NodeParams::default_for(NodeKind::PbrOutput);

    for node_id in order {
        let Some(node) = graph.find_node(node_id) else {
            continue;
        };
        let p = &node.params;
        match node.kind {
            NodeKind::PerlinFbm => {
                results.push((node_id, MapBuffer::Scalar(gen_perlin_fbm(size, p))));
            }
            NodeKind::Voronoi => {
                results.push((node_id, MapBuffer::Scalar(gen_voronoi(size, p))));
            }
            NodeKind::BrickWall => {
                results.push((node_id, MapBuffer::Scalar(gen_brick_wall(size, p))));
            }
            NodeKind::CheckerTiles => {
                results.push((node_id, MapBuffer::Scalar(gen_checker_tiles(size, p))));
            }
            NodeKind::WoodGrain => {
                results.push((node_id, MapBuffer::Scalar(gen_wood_grain(size, p))));
            }
            NodeKind::MarbleVeins => {
                results.push((node_id, MapBuffer::Scalar(gen_marble_veins(size, p))));
            }
            NodeKind::Gradient => {
                results.push((node_id, MapBuffer::Scalar(gen_gradient(size, p))));
            }
            NodeKind::Blend => {
                let default_buf = MapBuffer::Scalar(vec![0.5; n_px]);
                let a = get_input(graph, &results, node_id, 0).unwrap_or(&default_buf);
                let b = get_input(graph, &results, node_id, 1).unwrap_or(&default_buf);
                let res = filter_blend(a, b, p);
                results.push((node_id, res));
            }
            NodeKind::Levels => {
                let default_buf = MapBuffer::Scalar(vec![0.5; n_px]);
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_buf);
                let res = filter_levels(inp, p);
                results.push((node_id, res));
            }
            NodeKind::BoxBlur => {
                let default_buf = MapBuffer::Scalar(vec![0.5; n_px]);
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_buf);
                let res = filter_box_blur(inp, size, p);
                results.push((node_id, res));
            }
            NodeKind::Invert => {
                let default_buf = MapBuffer::Scalar(vec![0.5; n_px]);
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_buf);
                let res = filter_invert(inp, p);
                results.push((node_id, res));
            }
            NodeKind::ColorRamp => {
                let default_buf = MapBuffer::Scalar(vec![0.5; n_px]);
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_buf);
                let res = filter_color_ramp(inp, p);
                results.push((node_id, res));
            }
            NodeKind::HeightToNormal => {
                let default_buf = MapBuffer::Scalar(vec![0.5; n_px]);
                let inp = get_input(graph, &results, node_id, 0).unwrap_or(&default_buf);
                let h = inp.as_scalar();
                let strength = (p.normal_strength as f32) * 0.1;
                results.push((node_id, MapBuffer::Normal(sobel_height_to_normal(&h, size, strength))));
            }
            NodeKind::PbrOutput => {
                out_params = p.clone();
                if let Some(buf) = get_input(graph, &results, node_id, 0) {
                    out_albedo = Some(buf.as_color());
                }
                if let Some(buf) = get_input(graph, &results, node_id, 1) {
                    out_roughness = Some(buf.as_scalar());
                }
                if let Some(buf) = get_input(graph, &results, node_id, 2) {
                    out_metallic = Some(buf.as_scalar());
                }
                if let Some(buf) = get_input(graph, &results, node_id, 3) {
                    out_normal = Some(buf.as_normal(size));
                }
                if let Some(buf) = get_input(graph, &results, node_id, 4) {
                    out_height = Some(buf.as_scalar());
                }
            }
        }
    }

    // Free intermediate graph buffers early before packing RgbaImages
    drop(results);

    let fallback_col = rgb_u32_to_f32(out_params.color_b);
    let albedo_vec = out_albedo.unwrap_or_else(|| vec![fallback_col; n_px]);
    let rough_val = clamp01((out_params.roughness as f32) * 0.01);
    let rough_vec = out_roughness.unwrap_or_else(|| vec![rough_val; n_px]);
    let metal_val = clamp01((out_params.metallic as f32) * 0.01);
    let metal_vec = out_metallic.unwrap_or_else(|| vec![metal_val; n_px]);
    let height_vec = out_height.unwrap_or_else(|| vec![0.5; n_px]);

    // Scale normal XY slightly by PbrOutput normal_strength (50 = 1.0x)
    let n_scale = (out_params.normal_strength as f32) * 0.02;
    let normal_vec = out_normal.unwrap_or_else(|| sobel_height_to_normal(&height_vec, size, 3.0));

    let sz_u32 = size as u32;
    let mut albedo = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 128, 255)).unwrap();
    let mut roughness = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 128, 255)).unwrap();
    let mut metallic = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(0, 0, 0, 255)).unwrap();
    let mut normal = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 255, 255)).unwrap();
    let mut height = RgbaImage::new(sz_u32, sz_u32, RgbaImage::pack(128, 128, 128, 255)).unwrap();

    for i in 0..n_px {
        let a = albedo_vec[i];
        albedo.pixels[i] = RgbaImage::pack(
            u8_from_f32(apply_contrast_scalar(a[0], out_params.contrast)),
            u8_from_f32(apply_contrast_scalar(a[1], out_params.contrast)),
            u8_from_f32(apply_contrast_scalar(a[2], out_params.contrast)),
            255,
        );
        let rv = u8_from_f32(rough_vec[i]);
        roughness.pixels[i] = RgbaImage::pack(rv, rv, rv, 255);
        let mv = u8_from_f32(metal_vec[i]);
        metallic.pixels[i] = RgbaImage::pack(mv, mv, mv, 255);

        let n_raw = normal_vec[i];
        let n = normalize3(n_raw[0] * n_scale, n_raw[1] * n_scale, n_raw[2].max(0.05));
        let nr = u8_from_f32(n[0] * 0.5 + 0.5);
        let ng = u8_from_f32(n[1] * 0.5 + 0.5);
        let nb = u8_from_f32(n[2] * 0.5 + 0.5);
        normal.pixels[i] = RgbaImage::pack(nr, ng, nb, 255);

        let hv = u8_from_f32(height_vec[i]);
        height.pixels[i] = RgbaImage::pack(hv, hv, hv, 255);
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
