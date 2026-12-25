//! Real-time software-rendered 3D lit PBR sphere (Cook-Torrance GGX + tangent-space normal
//! mapping + procedural studio IBL) and seamless 1x1 / 2x2 tile preview helper.

use studio_io::RgbaImage;

use crate::math::{
    asinf, atan2f, clamp01, clampf, cosf, dot3, fractf, lerp, lerp_rgb, normalize3, pow5, sinf,
    sqrtf, u8_from_f32, PI, TAU,
};
use crate::proc_eval::{PbrChannel, PbrMaps};

pub const SPHERE_RENDER_SIZE: u32 = 160;

#[inline]
fn sample_rgba_nearest(img: &RgbaImage, u: f32, v: f32) -> (u8, u8, u8) {
    let w = img.width.max(1);
    let h = img.height.max(1);
    let fu = fractf(u);
    let fv = fractf(v);
    let x = ((fu * w as f32) as u32).min(w - 1);
    let y = ((fv * h as f32) as u32).min(h - 1);
    let (r, g, b, _) = RgbaImage::unpack(img.pixels[(y * w + x) as usize]);
    (r, g, b)
}

#[inline]
fn srgb_u8_to_linear(v: u8) -> f32 {
    let f = (v as f32) * (1.0 / 255.0);
    f * f // fast gamma 2.0 linearization
}

#[inline]
fn linear_to_srgb_u8(v: f32) -> u8 {
    // Reinhard tone mapping + gamma 2.0 encoding
    let mapped = v / (1.0 + v);
    u8_from_f32(sqrtf(clamp01(mapped)))
}

/// Procedural studio HDR environment map (sky dome + softbox highlight + dark studio floor)
/// so metallic materials reflect believable studio gradients modulated by roughness.
#[inline]
fn sample_studio_env(dir: [f32; 3], roughness: f32) -> [f32; 3] {
    let up = dir[1]; // -1..1
    let horizon = clamp01(1.0 - (if up < 0.0 { -up } else { up }) * 2.4);
    let sky = [0.22, 0.36, 0.62];
    let ground = [0.07, 0.08, 0.11];
    let mut env = if up >= 0.0 {
        lerp_rgb([0.32, 0.38, 0.48], sky, clamp01(up * 1.4))
    } else {
        lerp_rgb([0.22, 0.25, 0.32], ground, clamp01(-up * 1.8))
    };
    // Subtle warm studio horizon band
    env[0] += horizon * 0.16;
    env[1] += horizon * 0.14;
    env[2] += horizon * 0.12;

    // Overhead softbox reflection (sharper at low roughness)
    let box_dir = normalize3(-0.35, 0.78, 0.52);
    let d_box = clamp01(dot3(dir, box_dir));
    let sharpness = lerp(42.0, 2.5, roughness);
    // Approximate d_box^sharpness cleanly without expensive powf
    let spec_soft = if d_box > 0.2 {
        let mut p = d_box * d_box;
        if sharpness > 16.0 {
            p = p * p * p * p;
        } else if sharpness > 8.0 {
            p = p * p * p;
        } else if sharpness > 4.0 {
            p = p * p;
        }
        p * lerp(1.6, 0.25, roughness)
    } else {
        0.0
    };
    env[0] += spec_soft * 1.05;
    env[1] += spec_soft * 1.02;
    env[2] += spec_soft * 0.96;
    env
}

/// Render a real-time Cook-Torrance GGX lit 3D PBR sphere using the evaluated material maps.
/// `light_yaw_deg` controls key-light azimuth & sphere rotation feel.
pub fn render_pbr_sphere(maps: &PbrMaps, render_size: u32, light_yaw_deg: i32) -> RgbaImage {
    let sz = render_size.clamp(64, 256);
    let mut img = RgbaImage::new(sz, sz, RgbaImage::pack(14, 18, 28, 255)).unwrap();

    let yaw = (light_yaw_deg as f32) * (PI / 180.0);
    let key_dir = normalize3(0.75 * cosf(yaw), 0.55, 0.65 * sinf(yaw) + 0.48);
    let rim_dir = normalize3(-0.72 * cosf(yaw), 0.35, -0.45);
    let key_col = [3.1f32, 2.95, 2.75];
    let rim_col = [0.65f32, 0.85, 1.25];
    let view_dir = [0.0f32, 0.0, 1.0];

    let half = (sz as f32) * 0.5;
    let radius = half * 0.88;
    let inv_r = 1.0 / radius;

    for py in 0..sz {
        let ny_screen = (half - (py as f32 + 0.5)) * inv_r;
        let row = (py * sz) as usize;
        for px in 0..sz {
            let nx_screen = ((px as f32 + 0.5) - half) * inv_r;
            let r2 = nx_screen * nx_screen + ny_screen * ny_screen;

            // Background studio radial gradient vignette
            let bg_d = clamp01(sqrtf(r2) * 0.85);
            let bg_r = lerp(26.0, 10.0, bg_d);
            let bg_g = lerp(34.0, 13.0, bg_d);
            let bg_b = lerp(52.0, 22.0, bg_d);

            if r2 > 1.03 {
                img.pixels[row + px as usize] = RgbaImage::pack(bg_r as u8, bg_g as u8, bg_b as u8, 255);
                continue;
            }

            // Anti-aliased silhouette coverage near sphere edge
            let edge_alpha = if r2 > 0.96 {
                clamp01((1.03 - r2) / 0.07)
            } else {
                1.0
            };

            let z_sq = clampf(1.0 - r2, 0.0, 1.0);
            let nz = sqrtf(z_sq);
            let n_geom = normalize3(nx_screen, ny_screen, nz);

            // Spherical UV (tiled 2x horizontally, 1x vertically, slowly shifted by yaw*0.15)
            let phi = atan2f(n_geom[0], n_geom[2]); // -PI..PI
            let theta = asinf(clampf(n_geom[1], -1.0, 1.0)); // -PI/2..PI/2
            let u = (phi / TAU + 0.5) * 2.0 + yaw * 0.08;
            let v = (0.5 - theta / PI) * 1.0;

            // Sample evaluated PBR maps
            let (ar, ag, ab) = sample_rgba_nearest(&maps.albedo, u, v);
            let albedo = [
                srgb_u8_to_linear(ar),
                srgb_u8_to_linear(ag),
                srgb_u8_to_linear(ab),
            ];
            let (rr, _, _) = sample_rgba_nearest(&maps.roughness, u, v);
            let roughness = clampf((rr as f32) * (1.0 / 255.0), 0.06, 0.99);
            let (mr, _, _) = sample_rgba_nearest(&maps.metallic, u, v);
            let metallic = clamp01((mr as f32) * (1.0 / 255.0));
            let (nr, ng, nb) = sample_rgba_nearest(&maps.normal, u, v);
            let tn = normalize3(
                (nr as f32) * (2.0 / 255.0) - 1.0,
                (ng as f32) * (2.0 / 255.0) - 1.0,
                ((nb as f32) * (2.0 / 255.0) - 1.0).max(0.05),
            );

            // Orthonormal Tangent (T), Bitangent (B), Normal (N) on sphere
            let t_vec = normalize3(n_geom[2], 0.0, -n_geom[0]);
            let b_vec = [
                n_geom[1] * t_vec[2] - n_geom[2] * t_vec[1],
                n_geom[2] * t_vec[0] - n_geom[0] * t_vec[2],
                n_geom[0] * t_vec[1] - n_geom[1] * t_vec[0],
            ];
            let n = normalize3(
                t_vec[0] * tn[0] - b_vec[0] * tn[1] + n_geom[0] * tn[2],
                t_vec[1] * tn[0] - b_vec[1] * tn[1] + n_geom[1] * tn[2],
                t_vec[2] * tn[0] - b_vec[2] * tn[1] + n_geom[2] * tn[2],
            );

            // Base reflectivity F0: 0.04 for dielectrics, albedo for metals
            let f0 = [
                lerp(0.04, albedo[0], metallic),
                lerp(0.04, albedo[1], metallic),
                lerp(0.04, albedo[2], metallic),
            ];
            let a_rough = roughness * roughness;
            let a2 = (a_rough * a_rough).max(0.001);
            let n_dot_v = dot3(n, view_dir).max(0.001);
            let k_g = ((roughness + 1.0) * (roughness + 1.0)) * 0.125;
            let g_v = n_dot_v / (n_dot_v * (1.0 - k_g) + k_g);

            let eval_light = |l_dir: [f32; 3], l_col: [f32; 3]| -> [f32; 3] {
                let n_dot_l = dot3(n, l_dir);
                if n_dot_l <= 0.0 {
                    return [0.0, 0.0, 0.0];
                }
                let h = normalize3(l_dir[0] + view_dir[0], l_dir[1] + view_dir[1], l_dir[2] + view_dir[2]);
                let n_dot_h = dot3(n, h).max(0.0);
                let h_dot_v = dot3(h, view_dir).max(0.0);

                // GGX Normal Distribution Function D
                let denom_d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
                let d_ggx = a2 / (PI * denom_d * denom_d).max(1e-5);

                // Smith Geometry G
                let g_l = n_dot_l / (n_dot_l * (1.0 - k_g) + k_g);
                let g = g_v * g_l;

                // Schlick Fresnel F
                let f_pow = pow5(clamp01(1.0 - h_dot_v));
                let f = [
                    f0[0] + (1.0 - f0[0]) * f_pow,
                    f0[1] + (1.0 - f0[1]) * f_pow,
                    f0[2] + (1.0 - f0[2]) * f_pow,
                ];

                let spec_denom = (4.0 * n_dot_v * n_dot_l).max(0.001);
                let spec_fac = (d_ggx * g) / spec_denom;
                let kd_scale = (1.0 - metallic) * (1.0 / PI);

                [
                    (kd_scale * (1.0 - f[0]) * albedo[0] + f[0] * spec_fac) * l_col[0] * n_dot_l,
                    (kd_scale * (1.0 - f[1]) * albedo[1] + f[1] * spec_fac) * l_col[1] * n_dot_l,
                    (kd_scale * (1.0 - f[2]) * albedo[2] + f[2] * spec_fac) * l_col[2] * n_dot_l,
                ]
            };

            let direct_key = eval_light(key_dir, key_col);
            let direct_rim = eval_light(rim_dir, rim_col);

            // IBL reflection + hemisphere ambient
            let two_ndv = 2.0 * dot3(n, view_dir);
            let refl = normalize3(
                two_ndv * n[0] - view_dir[0],
                two_ndv * n[1] - view_dir[1],
                two_ndv * n[2] - view_dir[2],
            );
            let env_spec = sample_studio_env(refl, roughness);
            let env_diff = sample_studio_env(n, 0.95);
            let fres_ibl = pow5(clamp01(1.0 - n_dot_v));
            let spec_atten = lerp(1.0, 0.28, roughness);

            let mut col = [0.0f32; 3];
            for c in 0..3 {
                let f_env = f0[c] + (clampf(1.0 - roughness, f0[c], 1.0) - f0[c]) * fres_ibl;
                let amb_diff = (1.0 - metallic) * (1.0 - f_env) * albedo[c] * env_diff[c] * 0.55;
                let amb_spec = f_env * env_spec[c] * spec_atten * 0.92;
                col[c] = direct_key[c] + direct_rim[c] + amb_diff + amb_spec;
            }

            let sr = linear_to_srgb_u8(col[0]) as f32;
            let sg = linear_to_srgb_u8(col[1]) as f32;
            let sb = linear_to_srgb_u8(col[2]) as f32;

            let out_r = lerp(bg_r, sr, edge_alpha) as u8;
            let out_g = lerp(bg_g, sg, edge_alpha) as u8;
            let out_b = lerp(bg_b, sb, edge_alpha) as u8;
            img.pixels[row + px as usize] = RgbaImage::pack(out_r, out_g, out_b, 255);
        }
    }

    img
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
