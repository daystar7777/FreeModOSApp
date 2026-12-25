//! Real-time software-rendered 3D lit PBR sphere (Cook-Torrance GGX + tangent-space normal
//! mapping + procedural studio IBL) and seamless 1x1 / 2x2 tile preview helper.
//!
//! Static sphere geometry (`nx, ny, nz, u, v, tx, ty, tz, bx, by, bz, edge_alpha, bg`) is
//! precomputed ONCE into `SphereLut`, and the per-pixel PBR shading loop runs 100% in Q12
//! fixed-point integer arithmetic (`Q12 = 4096`) with zero soft-float trig or `sqrtf`.

use alloc::vec::Vec;

use studio_io::RgbaImage;

use crate::math::{
    asin_turns_q12, atan2_turns_q12, clamp01_q12, cos_q12, dot3_q12, isqrt_u32, lerp_q12,
    normalize3_q12, sin_q12, Q12,
};
use crate::proc_eval::{PbrChannel, PbrMaps};

pub const SPHERE_RENDER_SIZE: u32 = 160;

/// Exact compile-time gamma 2.0 linearization LUT: `srgb_u8 -> Q12` (`(v/255)^2 * 4096`).
const SRGB_TO_LIN_Q12: [u16; 256] = {
    let mut t = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        t[i] = ((i * i * 4096 + 32512) / 65025) as u16;
        i += 1;
    }
    t
};

/// Precomputed static geometry for one pixel of the 3D PBR sphere viewport.
#[derive(Debug, Clone, Copy)]
pub struct SpherePixel {
    pub bg_packed: u32,
    pub bg_r: u8,
    pub bg_g: u8,
    pub bg_b: u8,
    /// `0` = outside sphere (skip lighting!), `1..=255` = anti-aliased edge coverage.
    pub edge_alpha: u8,
    /// Base spherical UV in Q12 (`u_base_q12` = 2x horizontal tile base, `v_q12` = vertical).
    pub u_base_q12: i16,
    pub v_q12: i16,
    /// Geometric normal `N`, tangent `T`, bitangent `B` in Q12 (`-4096..=4096`).
    pub nx: i16,
    pub ny: i16,
    pub nz: i16,
    pub tx: i16,
    pub ty: i16,
    pub tz: i16,
    pub bx: i16,
    pub by: i16,
    pub bz: i16,
}

/// Cached static sphere geometry LUT, built ONCE per viewport resolution.
#[derive(Debug, Clone)]
pub struct SphereLut {
    pub size: u32,
    pub pixels: Vec<SpherePixel>,
}

impl SphereLut {
    pub fn new(render_size: u32) -> Self {
        let sz = render_size.clamp(64, 256);
        let mut pixels = Vec::with_capacity((sz * sz) as usize);

        // Work in fixed-point Q12 screen coords: radius = sz * 0.44 = (sz * 44) / 100
        // Using 2x coordinates `(2*px + 1 - sz)` gives half-pixel centers cleanly in integer!
        let r2_denom = ((sz as i64) * 88) / 100; // 2 * radius in pixels (sz * 0.88)
        let inv_r_q12 = ((Q12 as i64) << 12) / r2_denom.max(1); // Q12 / (2*radius) in Q12

        for py in 0..sz {
            let sy2 = (sz as i64) - (2 * py as i64 + 1); // 2 * (half - (py + 0.5))
            let ny_screen = ((sy2 * inv_r_q12) >> 12) as i32; // Q12
            let ny_sq = (ny_screen as i64) * (ny_screen as i64);

            for px in 0..sz {
                let sx2 = (2 * px as i64 + 1) - (sz as i64); // 2 * ((px + 0.5) - half)
                let nx_screen = ((sx2 * inv_r_q12) >> 12) as i32; // Q12
                let r2_q24 = (nx_screen as i64) * (nx_screen as i64) + ny_sq;
                let r2_q12 = (r2_q24 >> 12) as i32; // 4096 == 1.0

                // Background studio radial gradient vignette
                let r_q12 = isqrt_u32((r2_q24.min(u32::MAX as i64)) as u32) as i32;
                let bg_d = clamp01_q12((r_q12 * 3482) >> 12); // * 0.85
                let bg_r = (26 - ((16 * bg_d + 2048) >> 12)).clamp(0, 255) as u8;
                let bg_g = (34 - ((21 * bg_d + 2048) >> 12)).clamp(0, 255) as u8;
                let bg_b = (52 - ((30 * bg_d + 2048) >> 12)).clamp(0, 255) as u8;
                let bg_packed = RgbaImage::pack(bg_r, bg_g, bg_b, 255);

                // Outside sphere (`r2 > 1.03` == 4219 in Q12)
                if r2_q12 > 4219 {
                    pixels.push(SpherePixel {
                        bg_packed,
                        bg_r,
                        bg_g,
                        bg_b,
                        edge_alpha: 0,
                        u_base_q12: 0,
                        v_q12: 0,
                        nx: 0,
                        ny: 0,
                        nz: Q12 as i16,
                        tx: Q12 as i16,
                        ty: 0,
                        tz: 0,
                        bx: 0,
                        by: Q12 as i16,
                        bz: 0,
                    });
                    continue;
                }

                // Anti-aliased silhouette coverage near sphere edge (`0.96..1.03` == `3932..4219`)
                let edge_alpha = if r2_q12 > 3932 {
                    (((4219 - r2_q12) * 255) / 287).clamp(1, 255) as u8
                } else {
                    255u8
                };

                let z_sq_q24 = ((Q12 as i64 * Q12 as i64) - r2_q24).max(0) as u32;
                let nz_raw = isqrt_u32(z_sq_q24) as i32;
                let n_geom = normalize3_q12(nx_screen, ny_screen, nz_raw);

                // Spherical UV: phi in [-2048..2048] (-PI..PI), theta in [-1024..1024] (-PI/2..PI/2)
                let phi = atan2_turns_q12(n_geom[0], n_geom[2]);
                let theta = asin_turns_q12(n_geom[1]);
                // u = (phi/TAU + 0.5) * 2.0  => in Q12: (phi + 2048) * 2
                let u_base_q12 = ((phi + 2048) << 1) & 4095;
                // v = 0.5 - theta/PI => since theta in [-1024..1024] == [-0.5*PI..0.5*PI], theta/PI == theta/2048
                let v_q12 = (2048 - (theta << 1)).clamp(0, 4095);

                // Orthonormal Tangent (T), Bitangent (B), Normal (N) on sphere
                let t_vec = normalize3_q12(n_geom[2], 0, -n_geom[0]);
                let b_vec = [
                    (n_geom[1] * t_vec[2] - n_geom[2] * t_vec[1]) >> 12,
                    (n_geom[2] * t_vec[0] - n_geom[0] * t_vec[2]) >> 12,
                    (n_geom[0] * t_vec[1] - n_geom[1] * t_vec[0]) >> 12,
                ];

                pixels.push(SpherePixel {
                    bg_packed,
                    bg_r,
                    bg_g,
                    bg_b,
                    edge_alpha,
                    u_base_q12: u_base_q12 as i16,
                    v_q12: v_q12 as i16,
                    nx: n_geom[0] as i16,
                    ny: n_geom[1] as i16,
                    nz: n_geom[2] as i16,
                    tx: t_vec[0] as i16,
                    ty: t_vec[1] as i16,
                    tz: t_vec[2] as i16,
                    bx: b_vec[0] as i16,
                    by: b_vec[1] as i16,
                    bz: b_vec[2] as i16,
                });
            }
        }

        Self { size: sz, pixels }
    }
}

#[inline(always)]
fn pow5_q12(x: i32) -> i32 {
    let c = clamp01_q12(x);
    let x2 = (c * c) >> 12;
    let x4 = (x2 * x2) >> 12;
    (x4 * c) >> 12
}

/// Reinhard tone mapping + gamma 2.0 sRGB encoding in pure integer math.
#[inline(always)]
fn linear_q12_to_srgb_u8(v_q12: i32) -> u8 {
    if v_q12 <= 0 {
        return 0;
    }
    let v = v_q12 as u64;
    // mapped in [0, 65536] => isqrt_u32 gives sqrt(mapped) * 256 in [0, 256]
    let mapped_q16 = ((v << 16) / (4096 + v)) as u32;
    let s = isqrt_u32(mapped_q16);
    ((s * 255 + 128) >> 8).min(255) as u8
}

/// Procedural studio HDR environment map in pure Q12 fixed-point.
/// Overhead softbox direction `normalize(-0.35, 0.78, 0.52)` is precomputed as `[-1434, 3195, 2130]`.
#[inline]
fn sample_studio_env_q12(dir: [i32; 3], roughness: i32) -> [i32; 3] {
    let up = dir[1]; // -4096..=4096
    let horizon = clamp01_q12(Q12 - ((up.abs() * 9830) >> 12)); // 1 - |up| * 2.4

    let mut env = if up >= 0 {
        let t = clamp01_q12((up * 5734) >> 12); // up * 1.4
        [
            lerp_q12(1311, 901, t),  // 0.32 -> 0.22
            lerp_q12(1556, 1475, t), // 0.38 -> 0.36
            lerp_q12(1966, 2540, t), // 0.48 -> 0.62
        ]
    } else {
        let t = clamp01_q12((-up * 7373) >> 12); // -up * 1.8
        [
            lerp_q12(901, 287, t),  // 0.22 -> 0.07
            lerp_q12(1024, 328, t), // 0.25 -> 0.08
            lerp_q12(1311, 451, t), // 0.32 -> 0.11
        ]
    };

    // Subtle warm studio horizon band
    env[0] += (horizon * 655) >> 12; // 0.16
    env[1] += (horizon * 573) >> 12; // 0.14
    env[2] += (horizon * 492) >> 12; // 0.12

    // Overhead softbox reflection (constant unit direction [-1434, 3195, 2130])
    let d_box = clamp01_q12((-1434 * dir[0] + 3195 * dir[1] + 2130 * dir[2]) >> 12);
    if d_box > 819 {
        let mut p = (d_box * d_box) >> 12;
        if roughness < 2690 {
            // sharpness > 16.0 -> p^4
            let p2 = (p * p) >> 12;
            p = (p2 * p2) >> 12;
        } else if roughness < 3525 {
            // sharpness > 8.0 -> p^3
            let p2 = (p * p) >> 12;
            p = (p2 * p) >> 12;
        } else if roughness < 3940 {
            // sharpness > 4.0 -> p^2
            p = (p * p) >> 12;
        }
        // lerp(1.6, 0.25, roughness) in Q12 = lerp(6554, 1024, roughness)
        let gain = lerp_q12(6554, 1024, roughness);
        let spec_soft = (p * gain) >> 12;
        env[0] += (spec_soft * 4301) >> 12; // 1.05
        env[1] += (spec_soft * 4178) >> 12; // 1.02
        env[2] += (spec_soft * 3932) >> 12; // 0.96
    }
    env
}

/// Render a real-time Cook-Torrance GGX lit 3D PBR sphere using a precomputed `SphereLut`.
/// Runs 100% in integer Q12 fixed-point (`< 20ms` even under `+soft-float`).
pub fn render_pbr_sphere_with_lut(
    maps: &PbrMaps,
    lut: &SphereLut,
    light_yaw_deg: i32,
) -> RgbaImage {
    let sz = lut.size;
    let mut img = RgbaImage::new(sz, sz, RgbaImage::pack(14, 18, 28, 255)).unwrap();

    // Yaw in Q12 turns (`360 deg == 4096`)
    let yaw_q12 = (light_yaw_deg.rem_euclid(360) * Q12) / 360;
    let cy = cos_q12(yaw_q12);
    let sy = sin_q12(yaw_q12);

    // key_dir = normalize(0.75 * cos(yaw), 0.55, 0.65 * sin(yaw) + 0.48)
    let key_dir = normalize3_q12((3072 * cy) >> 12, 2253, ((2662 * sy) >> 12) + 1966);
    // rim_dir = normalize(-0.72 * cos(yaw), 0.35, -0.45)
    let rim_dir = normalize3_q12((-2949 * cy) >> 12, 1434, -1843);
    let key_col = [12698i32, 12083, 11264]; // [3.1, 2.95, 2.75] in Q12
    let rim_col = [2662i32, 3482, 5120];    // [0.65, 0.85, 1.25] in Q12

    // Hoist half-vectors and Fresnel factors outside pixel loop (view_dir = [0, 0, 1] is constant!)
    let h_key = normalize3_q12(key_dir[0], key_dir[1], key_dir[2] + Q12);
    let h_rim = normalize3_q12(rim_dir[0], rim_dir[1], rim_dir[2] + Q12);
    let f_pow_key = pow5_q12(Q12 - h_key[2].max(0));
    let f_pow_rim = pow5_q12(Q12 - h_rim[2].max(0));

    // UV horizontal shift: yaw_rad * 0.08 ~= yaw_deg * (PI/180) * 0.08 * 4096 ~= yaw_deg * 5.72
    let yaw_u_offset = (light_yaw_deg * 572) / 100;

    let mw = maps.albedo.width.max(1) as usize;
    let mh = maps.albedo.height.max(1) as usize;
    let alb_px = &maps.albedo.pixels;
    let rgh_px = &maps.roughness.pixels;
    let met_px = &maps.metallic.pixels;
    let nrm_px = &maps.normal.pixels;

    for (idx, sp) in lut.pixels.iter().enumerate() {
        if sp.edge_alpha == 0 {
            img.pixels[idx] = sp.bg_packed;
            continue;
        }

        let u_q12 = (sp.u_base_q12 as i32 + yaw_u_offset) & 4095;
        let v_q12 = sp.v_q12 as i32;
        let sx = ((u_q12 as usize * mw) >> 12).min(mw - 1);
        let sy_t = ((v_q12 as usize * mh) >> 12).min(mh - 1);
        let t_idx = sy_t * mw + sx;

        let (ar, ag, ab, _) = RgbaImage::unpack(alb_px[t_idx]);
        let albedo = [
            SRGB_TO_LIN_Q12[ar as usize] as i32,
            SRGB_TO_LIN_Q12[ag as usize] as i32,
            SRGB_TO_LIN_Q12[ab as usize] as i32,
        ];
        let (rr, _, _, _) = RgbaImage::unpack(rgh_px[t_idx]);
        let roughness = ((rr as i32 * Q12) / 255).clamp(246, 4055); // [0.06, 0.99]
        let (mr, _, _, _) = RgbaImage::unpack(met_px[t_idx]);
        let metallic = ((mr as i32 * Q12) / 255).clamp(0, Q12);
        let (nr, ng, nb, _) = RgbaImage::unpack(nrm_px[t_idx]);

        // Unpack tangent-space normal and transform by precomputed TBN
        let tn = normalize3_q12(
            (nr as i32 * 32) - Q12,
            (ng as i32 * 32) - Q12,
            ((nb as i32 * 32) - Q12).max(205),
        );
        let n = normalize3_q12(
            (sp.tx as i32 * tn[0] - sp.bx as i32 * tn[1] + sp.nx as i32 * tn[2]) >> 12,
            (sp.ty as i32 * tn[0] - sp.by as i32 * tn[1] + sp.ny as i32 * tn[2]) >> 12,
            (sp.tz as i32 * tn[0] - sp.bz as i32 * tn[1] + sp.nz as i32 * tn[2]) >> 12,
        );

        let f0 = [
            lerp_q12(164, albedo[0], metallic),
            lerp_q12(164, albedo[1], metallic),
            lerp_q12(164, albedo[2], metallic),
        ];
        let a_rough = (roughness * roughness) >> 12;
        let a2 = ((a_rough * a_rough) >> 12).max(4);
        let n_dot_v = n[2].max(4);
        let rp1 = roughness + Q12;
        let k_g = (rp1 * rp1) >> 15; // (r + 1)^2 / 8 in Q12
        let one_minus_k = Q12 - k_g;
        let g_v = (n_dot_v * Q12) / (((n_dot_v * one_minus_k) >> 12) + k_g).max(1);
        let kd_scale = ((Q12 - metallic) * 1304) >> 12; // (1 - metallic) / PI in Q12

        let mut col = [0i32; 3];

        // Direct Key + Rim Cook-Torrance GGX lights
        let lights = [
            (key_dir, key_col, h_key, f_pow_key),
            (rim_dir, rim_col, h_rim, f_pow_rim),
        ];
        for &(l_dir, l_col, h_vec, f_pow) in &lights {
            let n_dot_l = dot3_q12(n, l_dir);
            if n_dot_l <= 0 {
                continue;
            }
            let n_dot_h = dot3_q12(n, h_vec).max(0);
            let ndh2 = (n_dot_h * n_dot_h) >> 12;
            let denom_d = ((ndh2 * (a2 - Q12)) >> 12) + Q12;
            let denom_d2 = ((denom_d as i64 * denom_d as i64) >> 12).max(1);
            // d_ggx = a2 / (PI * denom^2) -> in Q12: (a2 * 1304) / denom_d2
            let d_ggx = ((a2 as i64 * 1304) / denom_d2).min(65536) as i32;

            let g_l = (n_dot_l * Q12) / (((n_dot_l * one_minus_k) >> 12) + k_g).max(1);
            let g = (g_v * g_l) >> 12;

            // spec_denom = 4 * n_dot_v * n_dot_l in Q12
            let spec_denom = ((n_dot_v * n_dot_l) >> 10).max(4) as i64;
            let spec_fac = ((d_ggx as i64 * g as i64) / spec_denom).min(131072) as i32;

            for c in 0..3 {
                let fc = f0[c] + (((Q12 - f0[c]) * f_pow) >> 12);
                let diff = (((kd_scale * (Q12 - fc)) >> 12) * albedo[c]) >> 12;
                let spec = ((fc as i64 * spec_fac as i64) >> 12) as i32;
                let light_c = (((diff + spec) as i64 * l_col[c] as i64) >> 12) as i64;
                col[c] += ((light_c * n_dot_l as i64) >> 12) as i32;
            }
        }

        // IBL reflection + hemisphere ambient (`refl` is unit length since `n` and `view` are unit!)
        let two_ndv = n[2] << 1;
        let refl = [
            (two_ndv * n[0]) >> 12,
            (two_ndv * n[1]) >> 12,
            ((two_ndv * n[2]) >> 12) - Q12,
        ];
        let env_spec = sample_studio_env_q12(refl, roughness);
        let env_diff = sample_studio_env_q12(n, 3891); // 0.95
        let fres_ibl = pow5_q12(Q12 - n_dot_v);
        let spec_atten = lerp_q12(Q12, 1147, roughness); // 1.0 -> 0.28
        let one_minus_r = Q12 - roughness;
        let one_minus_m = Q12 - metallic;

        for c in 0..3 {
            let max_f = one_minus_r.max(f0[c]).min(Q12);
            let f_env = f0[c] + (((max_f - f0[c]) * fres_ibl) >> 12);
            let amb_diff_base = (((one_minus_m * (Q12 - f_env)) >> 12) * albedo[c]) >> 12;
            let amb_diff = (((amb_diff_base * env_diff[c]) >> 12) * 2253) >> 12; // * 0.55
            let amb_spec_base = (f_env * env_spec[c]) >> 12;
            let amb_spec = (((amb_spec_base * spec_atten) >> 12) * 3768) >> 12; // * 0.92
            col[c] += amb_diff + amb_spec;
        }

        let sr = linear_q12_to_srgb_u8(col[0]);
        let sg = linear_q12_to_srgb_u8(col[1]);
        let sb = linear_q12_to_srgb_u8(col[2]);

        if sp.edge_alpha == 255 {
            img.pixels[idx] = RgbaImage::pack(sr, sg, sb, 255);
        } else {
            let a = sp.edge_alpha as u32;
            let inv = 255 - a;
            let out_r = ((sr as u32 * a + sp.bg_r as u32 * inv + 127) / 255) as u8;
            let out_g = ((sg as u32 * a + sp.bg_g as u32 * inv + 127) / 255) as u8;
            let out_b = ((sb as u32 * a + sp.bg_b as u32 * inv + 127) / 255) as u8;
            img.pixels[idx] = RgbaImage::pack(out_r, out_g, out_b, 255);
        }
    }

    img
}

/// Standalone convenience entry point (used in tests and non-cached callers).
#[cfg(test)]
pub fn render_pbr_sphere(maps: &PbrMaps, render_size: u32, light_yaw_deg: i32) -> RgbaImage {
    let lut = SphereLut::new(render_size);
    render_pbr_sphere_with_lut(maps, &lut, light_yaw_deg)
}

/// Build a 2D preview image of the selected channel, either 1x1 or tiled 2x2 for seam inspection.
pub fn build_2d_preview(maps: &PbrMaps, channel: PbrChannel, tile_2x2: bool, out_size: u32) -> RgbaImage {
    let src = maps.channel_image(channel);
    let sz = out_size.clamp(64, 256);
    let mut dst = RgbaImage::new(sz, sz, RgbaImage::pack(0, 0, 0, 255)).unwrap();
    let sw = src.width.max(1) as usize;
    let sh = src.height.max(1) as usize;
    let tiles = if tile_2x2 { 2usize } else { 1usize };
    let dsz = sz as usize;

    for y in 0..dsz {
        let sy = ((y * sh * tiles) / dsz) % sh;
        let srow = sy * sw;
        let drow = y * dsz;
        for x in 0..dsz {
            let sx = ((x * sw * tiles) / dsz) % sw;
            dst.pixels[drow + x] = src.pixels[srow + sx];
        }
    }
    dst
}
