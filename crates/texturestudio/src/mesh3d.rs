//! Real-time Cook-Torrance GGX 3D PBR software renderer (`Sphere`, `Cube`, `Cylinder`, `Torus`)
//! + Wavefront `.obj` & `.mtl` mesh/material exporter for TextureStudio Pro.
//!
//! All framebuffers live on the heap (`RgbaImage`). Evaluates tangent-space normal perturbation
//! from the Sobel normal map, metallic/dielectric Schlick Fresnel, GGX microfacet specular NDF,
//! Smith-GGX geometry attenuation, procedural studio IBL environment reflections, and emission.

use alloc::format;
use alloc::string::String;
use alloc::vec;

use studio_io::RgbaImage;

use crate::math::{
    abs_f32, asin_f32, atan2_f32, clamp_f32, cos_f32, fract_f32, lerp_f32, sin_f32, sqrt_f32, Vec3,
    PI, TAU,
};
use crate::pbr::{pack_rgba, unpack_rgba, PbrMaps, TEX_SIZE};

/// Internal heap framebuffer resolution for crisp, snappy 3D PBR preview rendering (bare-metal soft-float tuned).
pub const PREVIEW_RES: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshKind {
    Sphere,
    Cube,
    Cylinder,
    Torus,
}

impl MeshKind {
    pub const ALL: [MeshKind; 4] = [
        MeshKind::Sphere,
        MeshKind::Cube,
        MeshKind::Cylinder,
        MeshKind::Torus,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sphere => "Sphere",
            Self::Cube => "Cube",
            Self::Cylinder => "Cylinder",
            Self::Torus => "Torus",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Sphere => "Sphere",
            Self::Cube => "Cube",
            Self::Cylinder => "Cyl",
            Self::Torus => "Torus",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightRig {
    Studio,
    WarmKey,
    CyberRim,
}

impl LightRig {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::WarmKey => "Warm Key",
            Self::CyberRim => "Cyber Rim",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Studio => Self::WarmKey,
            Self::WarmKey => Self::CyberRim,
            Self::CyberRim => Self::Studio,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Camera3D {
    pub yaw_deg: i32,
    pub pitch_deg: i32,
    pub light_azim_deg: i32,
    pub light_elev_deg: i32,
    pub rig: LightRig,
    pub uv_checker: bool,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            yaw_deg: 24,
            pitch_deg: 16,
            light_azim_deg: 38,
            light_elev_deg: 36,
            rig: LightRig::Studio,
            uv_checker: false,
        }
    }
}

#[derive(Clone, Copy)]
struct SurfaceHit {
    normal: Vec3,
    tangent: Vec3,
    bitangent_up: Vec3,
    u: f32,
    v: f32,
}

#[inline]
fn rot_world_to_local(v: Vec3, sy: f32, cy: f32, sp: f32, cp: f32) -> Vec3 {
    // M^T = R_y(-yaw) * R_x(-pitch)
    let x1 = v.x;
    let y1 = v.y * cp + v.z * sp;
    let z1 = -v.y * sp + v.z * cp;
    Vec3::new(x1 * cy - z1 * sy, y1, x1 * sy + z1 * cy)
}

#[inline]
fn rot_local_to_world(v: Vec3, sy: f32, cy: f32, sp: f32, cp: f32) -> Vec3 {
    // M = R_x(pitch) * R_y(yaw)
    let x1 = v.x * cy + v.z * sy;
    let y1 = v.y;
    let z1 = -v.x * sy + v.z * cy;
    Vec3::new(x1, y1 * cp - z1 * sp, y1 * sp + z1 * cp)
}

fn intersect_sphere(ro: Vec3, rd: Vec3) -> Option<SurfaceHit> {
    const R: f32 = 1.08;
    let b = ro.dot(rd);
    let c = ro.dot(ro) - R * R;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let t = -b - sqrt_f32(disc);
    if t <= 0.0 {
        return None;
    }
    let p = ro.add(rd.scale(t));
    let n = p.scale(1.0 / R);
    let u = fract_f32(0.5 + atan2_f32(n.x, n.z) / TAU);
    let v = clamp_f32(0.5 - asin_f32(n.y) / PI, 0.0, 0.9999);
    let t_raw = Vec3::new(n.z, 0.0, -n.x);
    let tangent = if t_raw.len_sq() > 1e-5 {
        t_raw.normalize()
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    };
    let bitangent_up = n.cross(tangent).normalize();
    Some(SurfaceHit { normal: n, tangent, bitangent_up, u, v })
}

fn intersect_cube(ro: Vec3, rd: Vec3) -> Option<SurfaceHit> {
    const H: f32 = 0.80;
    let mut tmin = -1e9f32;
    let mut tmax = 1e9f32;
    let mut hit_axis = 0u8;
    let mut hit_sign = 1.0f32;

    let axes = [(ro.x, rd.x, 0u8), (ro.y, rd.y, 1u8), (ro.z, rd.z, 2u8)];
    for &(o, d, ax) in &axes {
        if abs_f32(d) < 1e-6 {
            if o < -H || o > H {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = (-H - o) * inv;
            let mut t1 = (H - o) * inv;
            let mut s = -1.0f32;
            if t0 > t1 {
                core::mem::swap(&mut t0, &mut t1);
                s = 1.0;
            }
            if t0 > tmin {
                tmin = t0;
                hit_axis = ax;
                hit_sign = s;
            }
            if t1 < tmax {
                tmax = t1;
            }
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmin <= 0.0 {
        return None;
    }
    let p = ro.add(rd.scale(tmin));
    let inv_2h = 0.5 / H;
    let (normal, tangent, u, v) = match (hit_axis, hit_sign > 0.0) {
        (0, true) => (
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
            0.5 - p.z * inv_2h,
            0.5 - p.y * inv_2h,
        ),
        (0, false) => (
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            0.5 + p.z * inv_2h,
            0.5 - p.y * inv_2h,
        ),
        (1, true) => (
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.5 + p.x * inv_2h,
            0.5 + p.z * inv_2h,
        ),
        (1, false) => (
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.5 + p.x * inv_2h,
            0.5 - p.z * inv_2h,
        ),
        (2, true) => (
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.5 + p.x * inv_2h,
            0.5 - p.y * inv_2h,
        ),
        _ => (
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(-1.0, 0.0, 0.0),
            0.5 - p.x * inv_2h,
            0.5 - p.y * inv_2h,
        ),
    };
    let bitangent_up = normal.cross(tangent).normalize();
    Some(SurfaceHit {
        normal,
        tangent,
        bitangent_up,
        u: clamp_f32(u, 0.0, 0.9999),
        v: clamp_f32(v, 0.0, 0.9999),
    })
}

fn intersect_cylinder(ro: Vec3, rd: Vec3) -> Option<SurfaceHit> {
    const R: f32 = 0.84;
    const HH: f32 = 0.92;
    let mut best_t = 1e9f32;
    let mut best: Option<SurfaceHit> = None;

    // 1. Curved side wall: x^2 + z^2 = R^2
    let a = rd.x * rd.x + rd.z * rd.z;
    if a > 1e-6 {
        let b = ro.x * rd.x + ro.z * rd.z;
        let c = ro.x * ro.x + ro.z * ro.z - R * R;
        let disc = b * b - a * c;
        if disc >= 0.0 {
            let t = (-b - sqrt_f32(disc)) / a;
            if t > 0.0 && t < best_t {
                let p = ro.add(rd.scale(t));
                if p.y >= -HH && p.y <= HH {
                    best_t = t;
                    let n = Vec3::new(p.x / R, 0.0, p.z / R);
                    let u = fract_f32(0.5 + atan2_f32(n.x, n.z) / TAU);
                    let v = clamp_f32(0.5 - p.y / (2.0 * HH), 0.0, 0.9999);
                    let tangent = Vec3::new(n.z, 0.0, -n.x).normalize();
                    let bitangent_up = Vec3::new(0.0, 1.0, 0.0);
                    best = Some(SurfaceHit { normal: n, tangent, bitangent_up, u, v });
                }
            }
        }
    }

    // 2. Top & bottom circular caps
    if abs_f32(rd.y) > 1e-6 {
        for &(cap_y, ny) in &[(HH, 1.0f32), (-HH, -1.0f32)] {
            let t = (cap_y - ro.y) / rd.y;
            if t > 0.0 && t < best_t {
                let p = ro.add(rd.scale(t));
                if p.x * p.x + p.z * p.z <= R * R {
                    best_t = t;
                    let normal = Vec3::new(0.0, ny, 0.0);
                    let tangent = Vec3::new(1.0, 0.0, 0.0);
                    let bitangent_up = normal.cross(tangent);
                    let u = clamp_f32(0.5 + p.x / (2.0 * R), 0.0, 0.9999);
                    let v = if ny > 0.0 {
                        clamp_f32(0.5 + p.z / (2.0 * R), 0.0, 0.9999)
                    } else {
                        clamp_f32(0.5 - p.z / (2.0 * R), 0.0, 0.9999)
                    };
                    best = Some(SurfaceHit { normal, tangent, bitangent_up, u, v });
                }
            }
        }
    }

    best
}

fn intersect_torus(ro: Vec3, rd: Vec3) -> Option<SurfaceHit> {
    const MAJOR: f32 = 0.78;
    const MINOR: f32 = 0.34;
    const BOUND_R: f32 = MAJOR + MINOR + 0.02;

    // Bounding sphere rejection
    let b = ro.dot(rd);
    let c = ro.dot(ro) - BOUND_R * BOUND_R;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let sd = sqrt_f32(disc);
    let mut t = (-b - sd).max(0.0);
    let t_max = -b + sd;
    if t_max <= 0.0 {
        return None;
    }

    for _ in 0..38 {
        let p = ro.add(rd.scale(t));
        let qx = sqrt_f32(p.x * p.x + p.z * p.z) - MAJOR;
        let d = sqrt_f32(qx * qx + p.y * p.y) - MINOR;
        if d < 0.0025 {
            let len_xz = sqrt_f32(p.x * p.x + p.z * p.z).max(1e-5);
            let cx = p.x * MAJOR / len_xz;
            let cz = p.z * MAJOR / len_xz;
            let normal = Vec3::new(p.x - cx, p.y, p.z - cz).normalize();
            let u = fract_f32(0.5 + atan2_f32(p.x, p.z) / TAU);
            let theta = atan2_f32(p.y, len_xz - MAJOR);
            let v = fract_f32(0.5 - theta / TAU);
            let tangent = Vec3::new(p.z, 0.0, -p.x).normalize();
            let bitangent_up = normal.cross(tangent).normalize();
            return Some(SurfaceHit { normal, tangent, bitangent_up, u, v });
        }
        t += d;
        if t > t_max {
            break;
        }
    }
    None
}

/// Procedural studio softbox IBL reflection environment for realistic metallic sheen.
#[inline]
fn sample_studio_env(dir: Vec3, roughness: f32, rig: LightRig) -> Vec3 {
    let y = clamp_f32(dir.y, -1.0, 1.0);
    let horizon = 1.0 - abs_f32(y);
    let h2 = horizon * horizon;

    let (sky_top, mid, floor, box_col) = match rig {
        LightRig::Studio => (
            Vec3::new(0.42, 0.56, 0.78),
            Vec3::new(0.24, 0.29, 0.38),
            Vec3::new(0.07, 0.09, 0.13),
            Vec3::new(1.55, 1.62, 1.72),
        ),
        LightRig::WarmKey => (
            Vec3::new(0.48, 0.42, 0.56),
            Vec3::new(0.34, 0.25, 0.20),
            Vec3::new(0.09, 0.07, 0.08),
            Vec3::new(1.80, 1.45, 1.08),
        ),
        LightRig::CyberRim => (
            Vec3::new(0.18, 0.44, 0.68),
            Vec3::new(0.22, 0.16, 0.36),
            Vec3::new(0.05, 0.08, 0.14),
            Vec3::new(0.85, 1.65, 1.85),
        ),
    };

    let base = if y >= 0.0 {
        mid.lerp(sky_top, y)
    } else {
        mid.lerp(floor, -y)
    };
    let mut env = base.add(Vec3::new(0.18, 0.22, 0.28).scale(h2 * (1.0 - roughness * 0.5)));

    // Overhead studio softbox strip — blurs smoothly as roughness increases!
    let sharpness = lerp_f32(1.0, 0.18, roughness);
    if y > 0.30 && dir.z > -0.3 {
        let strip = clamp_f32((y - 0.30) * 2.2, 0.0, 1.0) * sharpness;
        env = env.add(box_col.scale(strip * strip * 0.85));
    }
    // Side fill strip for metallic silhouette separation
    if dir.x < -0.45 && y > -0.2 {
        let side = clamp_f32((-dir.x - 0.45) * 1.8, 0.0, 1.0) * sharpness;
        env = env.add(Vec3::new(0.45, 0.65, 0.95).scale(side * 0.45));
    }
    env
}

/// Evaluate Cook-Torrance GGX direct light contribution (zero `pow()`, pure mul/div!).
#[inline]
fn eval_cook_torrance(
    n: Vec3,
    v: Vec3,
    l: Vec3,
    light_radiance: Vec3,
    albedo: Vec3,
    f0: Vec3,
    roughness: f32,
    metallic: f32,
) -> Vec3 {
    let n_dot_l = n.dot(l).max(0.0);
    if n_dot_l <= 0.0001 {
        return Vec3::ZERO;
    }
    let n_dot_v = n.dot(v).max(0.001);
    let h = l.add(v).normalize();
    let n_dot_h = n.dot(h).max(0.0);
    let h_dot_v = h.dot(v).clamp(0.0, 1.0);

    // GGX Normal Distribution Function
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * denom * denom + 1e-5);

    // Schlick Fresnel F0 + (1 - F0) * (1 - H.V)^5
    let om = 1.0 - h_dot_v;
    let om2 = om * om;
    let om5 = om2 * om2 * om;
    let fresnel = Vec3::new(
        f0.x + (1.0 - f0.x) * om5,
        f0.y + (1.0 - f0.y) * om5,
        f0.z + (1.0 - f0.z) * om5,
    );

    // Smith-Schlick Geometry term
    let r1 = roughness + 1.0;
    let k = (r1 * r1) * 0.125;
    let gv = n_dot_v / (n_dot_v * (1.0 - k) + k);
    let gl = n_dot_l / (n_dot_l * (1.0 - k) + k);
    let g = gv * gl;

    let spec_scale = (d * g) / (4.0 * n_dot_v * n_dot_l + 0.001);
    let spec = fresnel.scale(spec_scale);

    let kd_scale = (1.0 - metallic) / PI;
    let diff = Vec3::new(
        (1.0 - fresnel.x) * kd_scale * albedo.x,
        (1.0 - fresnel.y) * kd_scale * albedo.y,
        (1.0 - fresnel.z) * kd_scale * albedo.z,
    );

    diff.add(spec).mul_comp(light_radiance).scale(n_dot_l)
}

/// Render the live-lit 3D PBR mesh preview into a heap-allocated `RgbaImage` (`size x size`).
pub fn render_pbr_preview(maps: &PbrMaps, mesh: MeshKind, cam: Camera3D, size: usize) -> RgbaImage {
    let dim = size.max(16);
    let mut pixels = vec![0u32; dim * dim];

    let yaw = (cam.yaw_deg as f32) * (PI / 180.0);
    let pitch = (cam.pitch_deg as f32) * (PI / 180.0);
    let sy = sin_f32(yaw);
    let cy = cos_f32(yaw);
    let sp = sin_f32(pitch);
    let cp = cos_f32(pitch);

    // Key light direction from light azimuth & elevation
    let la = (cam.light_azim_deg as f32) * (PI / 180.0);
    let le = (cam.light_elev_deg as f32) * (PI / 180.0);
    let ce = cos_f32(le);
    let key_dir = Vec3::new(sin_f32(la) * ce, sin_f32(le), cos_f32(la) * ce).normalize();
    let rim_dir = Vec3::new(-key_dir.x * 0.7 - 0.4, 0.35, -0.55).normalize();

    let (key_col, rim_col, bg_top, bg_bot) = match cam.rig {
        LightRig::Studio => (
            Vec3::new(2.75, 2.70, 2.65),
            Vec3::new(0.65, 0.92, 1.35),
            (18i32, 24i32, 38i32),
            (9i32, 13i32, 22i32),
        ),
        LightRig::WarmKey => (
            Vec3::new(3.00, 2.35, 1.85),
            Vec3::new(0.55, 0.72, 1.25),
            (26, 20, 32),
            (11, 10, 18),
        ),
        LightRig::CyberRim => (
            Vec3::new(1.90, 2.65, 3.10),
            Vec3::new(1.55, 0.45, 1.35),
            (12, 20, 36),
            (8, 10, 22),
        ),
    };

    let cam_origin = Vec3::new(0.0, 0.0, 3.15);
    let ro_local = rot_world_to_local(cam_origin, sy, cy, sp, cp);
    let inv_dim = 2.0 / (dim as f32);

    for py in 0..dim {
        let ndc_y = 1.0 - (py as f32 + 0.5) * inv_dim;
        let bg_t = (py as i32) * 255 / (dim as i32);
        let bg_r = (bg_top.0 + ((bg_bot.0 - bg_top.0) * bg_t) / 255) as u8;
        let bg_g = (bg_top.1 + ((bg_bot.1 - bg_top.1) * bg_t) / 255) as u8;
        let bg_b = (bg_top.2 + ((bg_bot.2 - bg_top.2) * bg_t) / 255) as u8;
        let row_off = py * dim;

        for px in 0..dim {
            let ndc_x = (px as f32 + 0.5) * inv_dim - 1.0;
            let rd_world = Vec3::new(ndc_x * 0.62, ndc_y * 0.62, -1.0).normalize();
            let rd_local = rot_world_to_local(rd_world, sy, cy, sp, cp);

            let hit = match mesh {
                MeshKind::Sphere => intersect_sphere(ro_local, rd_local),
                MeshKind::Cube => intersect_cube(ro_local, rd_local),
                MeshKind::Cylinder => intersect_cylinder(ro_local, rd_local),
                MeshKind::Torus => intersect_torus(ro_local, rd_local),
            };

            let Some(h) = hit else {
                // Subtle radial studio vignette in background
                let r2 = ndc_x * ndc_x + ndc_y * ndc_y;
                let glow = ((1.0 - clamp_f32(r2 * 0.65, 0.0, 1.0)) * 18.0) as u8;
                pixels[row_off + px] = pack_rgba(
                    bg_r.saturating_add(glow / 2),
                    bg_g.saturating_add(glow * 2 / 3),
                    bg_b.saturating_add(glow),
                    255,
                );
                continue;
            };

            // Sample 256x256 PBR texture maps at (u, v)
            let tx = ((h.u * (TEX_SIZE as f32)) as usize) & 255;
            let ty = ((h.v * (TEX_SIZE as f32)) as usize) & 255;
            let tidx = ty * TEX_SIZE + tx;

            let (ar, ag, ab, _) = unpack_rgba(maps.albedo[tidx]);
            let mut albedo = Vec3::new(ar as f32 / 255.0, ag as f32 / 255.0, ab as f32 / 255.0);
            // Approximate sRGB -> linear for physically richer metallic contrast
            albedo = albedo.mul_comp(albedo);

            if cam.uv_checker {
                let chk = (((tx >> 4) + (ty >> 4)) & 1) == 0;
                let tint = if chk { Vec3::new(0.85, 0.92, 1.0) } else { Vec3::new(0.18, 0.24, 0.34) };
                albedo = albedo.lerp(tint, 0.55);
            }

            let rough = clamp_f32(maps.roughness[tidx] as f32 / 255.0, 0.07, 1.0);
            let metal = maps.metallic[tidx] as f32 / 255.0;
            let em_s = maps.emission[tidx] as f32 / 255.0;

            // Sample tangent-space normal map and perturb geometric normal in world space
            let (nr, ng, nb, _) = unpack_rgba(maps.normal[tidx]);
            let tnx = (nr as f32 / 255.0) * 2.0 - 1.0;
            let tny = (ng as f32 / 255.0) * 2.0 - 1.0;
            let tnz = (nb as f32 / 255.0) * 2.0 - 1.0;

            let n_local = h
                .tangent
                .scale(tnx)
                .add(h.bitangent_up.scale(tny))
                .add(h.normal.scale(tnz))
                .normalize();
            let n_world = rot_local_to_world(n_local, sy, cy, sp, cp).normalize();
            let v_world = rd_world.scale(-1.0);

            // Dielectric F0 = 0.04, metallic F0 = albedo
            let f0 = Vec3::new(0.04, 0.04, 0.04).lerp(albedo, metal);

            // Direct key + rim Cook-Torrance GGX shading
            let mut color = eval_cook_torrance(n_world, v_world, key_dir, key_col, albedo, f0, rough, metal);
            color = color.add(eval_cook_torrance(n_world, v_world, rim_dir, rim_col, albedo, f0, rough, metal));

            // Studio Environment IBL specular reflection + hemisphere diffuse ambient
            let n_dot_v = n_world.dot(v_world).max(0.001);
            let refl = n_world.scale(2.0 * n_dot_v).sub(v_world).normalize();
            let env_spec = sample_studio_env(refl, rough, cam.rig);
            let env_diff = sample_studio_env(n_world, 1.0, cam.rig);

            let omv = 1.0 - n_dot_v;
            let omv2 = omv * omv;
            let omv5 = omv2 * omv2 * omv;
            let one_minus_r = 1.0 - rough;
            let f_ibl = Vec3::new(
                f0.x + ((if one_minus_r > f0.x { one_minus_r } else { f0.x }) - f0.x) * omv5,
                f0.y + ((if one_minus_r > f0.y { one_minus_r } else { f0.y }) - f0.y) * omv5,
                f0.z + ((if one_minus_r > f0.z { one_minus_r } else { f0.z }) - f0.z) * omv5,
            );

            let ibl_diff = albedo.mul_comp(env_diff).scale((1.0 - metal) * 0.42);
            let ibl_spec = env_spec.mul_comp(f_ibl).scale(lerp_f32(0.95, 0.22, rough));
            color = color.add(ibl_diff).add(ibl_spec);

            // Self-illuminated neon emission glow
            if em_s > 0.001 {
                let raw_albedo = Vec3::new(ar as f32 / 255.0, ag as f32 / 255.0, ab as f32 / 255.0);
                color = color.add(raw_albedo.scale(em_s * 1.9));
            }

            // Reinhard tone mapping + fast sRGB sqrt gamma
            let tr = sqrt_f32(color.x / (color.x + 0.85));
            let tg = sqrt_f32(color.y / (color.y + 0.85));
            let tb = sqrt_f32(color.z / (color.z + 0.85));
            pixels[row_off + px] = pack_rgba(
                clamp_f32(tr * 255.0 + 0.5, 0.0, 255.0) as u8,
                clamp_f32(tg * 255.0 + 0.5, 0.0, 255.0) as u8,
                clamp_f32(tb * 255.0 + 0.5, 0.0, 255.0) as u8,
                255,
            );
        }
    }

    RgbaImage {
        width: dim as u32,
        height: dim as u32,
        pixels,
    }
}

// ============================================================================
// Wavefront .OBJ + .MTL PBR Mesh & Material Exporter
// ============================================================================

/// Generate a standards-compliant Wavefront `.obj` mesh + matching `.mtl` PBR material
/// referencing `<base>_albedo.png`, `<base>_roughness.png`, `<base>_metallic.png`, and
/// `<base>_normal.png`.
pub fn build_obj_and_mtl(mesh: MeshKind, base_name: &str) -> (String, String) {
    let mat_name = format!("{}_pbr", base_name);
    let mtl = format!(
        "# TextureStudio Pro PBR Material (MIT)\n\
         newmtl {mat}\n\
         Ka 0.050 0.050 0.050\n\
         Kd 1.000 1.000 1.000\n\
         Ks 0.500 0.500 0.500\n\
         Ns 250.000\n\
         Pr 0.500\n\
         Pm 0.500\n\
         d 1.000\n\
         illum 2\n\
         map_Kd {base}_albedo.png\n\
         map_Pr {base}_roughness.png\n\
         map_Ns {base}_roughness.png\n\
         map_Pm {base}_metallic.png\n\
         norm {base}_normal.png\n\
         map_Bump -bm 1.0 {base}_normal.png\n",
        mat = mat_name,
        base = base_name,
    );

    let mut obj = format!(
        "# TextureStudio Pro Wavefront OBJ Mesh ({kind})\n\
         mtllib {base}.mtl\n\
         o {base}_{kind}\n\
         usemtl {mat}\n",
        kind = mesh.label(),
        base = base_name,
        mat = mat_name,
    );

    match mesh {
        MeshKind::Cube => write_cube_obj(&mut obj),
        MeshKind::Sphere => write_sphere_obj(&mut obj, 24, 16),
        MeshKind::Cylinder => write_cylinder_obj(&mut obj, 24),
        MeshKind::Torus => write_torus_obj(&mut obj, 28, 16),
    }

    (obj, mtl)
}

fn write_cube_obj(obj: &mut String) {
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]]),
        ([0.0, 0.0, -1.0], [[1.0, -1.0, -1.0], [-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, -1.0]]),
        ([1.0, 0.0, 0.0], [[1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0]]),
        ([-1.0, 0.0, 0.0], [[-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, 1.0, -1.0]]),
        ([0.0, 1.0, 0.0], [[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]]),
        ([0.0, -1.0, 0.0], [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]]),
    ];
    let uvs = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for uv in &uvs {
        obj.push_str(&format!("vt {:.4} {:.4}\n", uv[0], uv[1]));
    }
    let mut v_idx = 1usize;
    for (fi, (n, corners)) in faces.iter().enumerate() {
        obj.push_str(&format!("vn {:.4} {:.4} {:.4}\n", n[0], n[1], n[2]));
        for c in corners {
            obj.push_str(&format!("v {:.4} {:.4} {:.4}\n", c[0], c[1], c[2]));
        }
        let ni = fi + 1;
        obj.push_str(&format!(
            "f {v0}/1/{ni} {v1}/2/{ni} {v2}/3/{ni}\n\
             f {v0}/1/{ni} {v2}/3/{ni} {v3}/4/{ni}\n",
            v0 = v_idx,
            v1 = v_idx + 1,
            v2 = v_idx + 2,
            v3 = v_idx + 3,
            ni = ni
        ));
        v_idx += 4;
    }
}

fn write_sphere_obj(obj: &mut String, segs: usize, rings: usize) {
    let stride = segs + 1;
    for iy in 0..=rings {
        let v = (iy as f32) / (rings as f32);
        let phi = v * PI;
        let sp = sin_f32(phi);
        let cp = cos_f32(phi);
        for ix in 0..=segs {
            let u = (ix as f32) / (segs as f32);
            let theta = u * TAU;
            let nx = sp * sin_f32(theta);
            let ny = cp;
            let nz = sp * cos_f32(theta);
            obj.push_str(&format!("v {:.4} {:.4} {:.4}\n", nx, ny, nz));
            obj.push_str(&format!("vt {:.4} {:.4}\n", u, 1.0 - v));
            obj.push_str(&format!("vn {:.4} {:.4} {:.4}\n", nx, ny, nz));
        }
    }
    for iy in 0..rings {
        for ix in 0..segs {
            let a = iy * stride + ix + 1;
            let b = a + 1;
            let c = (iy + 1) * stride + ix + 1;
            let d = c + 1;
            obj.push_str(&format!("f {a}/{a}/{a} {c}/{c}/{c} {b}/{b}/{b}\n"));
            obj.push_str(&format!("f {b}/{b}/{b} {c}/{c}/{c} {d}/{d}/{d}\n"));
        }
    }
}

fn write_cylinder_obj(obj: &mut String, segs: usize) {
    let r = 0.85f32;
    let hh = 1.0f32;
    let mut idx = 1usize;
    let side_start = idx;
    for ring in 0..=1 {
        let y = if ring == 0 { hh } else { -hh };
        let v = if ring == 0 { 1.0f32 } else { 0.0 };
        for ix in 0..=segs {
            let u = (ix as f32) / (segs as f32);
            let th = u * TAU;
            let nx = sin_f32(th);
            let nz = cos_f32(th);
            obj.push_str(&format!("v {:.4} {:.4} {:.4}\n", nx * r, y, nz * r));
            obj.push_str(&format!("vt {:.4} {:.4}\n", u, v));
            obj.push_str(&format!("vn {:.4} 0.0000 {:.4}\n", nx, nz));
            idx += 1;
        }
    }
    let stride = segs + 1;
    for ix in 0..segs {
        let a = side_start + ix;
        let b = a + 1;
        let c = side_start + stride + ix;
        let d = c + 1;
        obj.push_str(&format!("f {a}/{a}/{a} {c}/{c}/{c} {b}/{b}/{b}\n"));
        obj.push_str(&format!("f {b}/{b}/{b} {c}/{c}/{c} {d}/{d}/{d}\n"));
    }
    // Top & bottom cap fans
    for &(y, ny) in &[(hh, 1.0f32), (-hh, -1.0f32)] {
        let center = idx;
        obj.push_str(&format!("v 0.0000 {:.4} 0.0000\nvt 0.5000 0.5000\nvn 0.0000 {:.4} 0.0000\n", y, ny));
        idx += 1;
        let ring_start = idx;
        for ix in 0..=segs {
            let th = (ix as f32) / (segs as f32) * TAU;
            let sx = sin_f32(th);
            let cz = cos_f32(th);
            obj.push_str(&format!("v {:.4} {:.4} {:.4}\n", sx * r, y, cz * r));
            obj.push_str(&format!("vt {:.4} {:.4}\n", 0.5 + sx * 0.5, 0.5 + cz * 0.5));
            obj.push_str(&format!("vn 0.0000 {:.4} 0.0000\n", ny));
            idx += 1;
        }
        for ix in 0..segs {
            let p0 = ring_start + ix;
            let p1 = p0 + 1;
            if ny > 0.0 {
                obj.push_str(&format!("f {center}/{center}/{center} {p0}/{p0}/{p0} {p1}/{p1}/{p1}\n"));
            } else {
                obj.push_str(&format!("f {center}/{center}/{center} {p1}/{p1}/{p1} {p0}/{p0}/{p0}\n"));
            }
        }
    }
}

fn write_torus_obj(obj: &mut String, major_segs: usize, minor_segs: usize) {
    let major = 0.78f32;
    let minor = 0.34f32;
    let stride = minor_segs + 1;
    for i in 0..=major_segs {
        let u = (i as f32) / (major_segs as f32);
        let phi = u * TAU;
        let sp = sin_f32(phi);
        let cp = cos_f32(phi);
        for j in 0..=minor_segs {
            let v = (j as f32) / (minor_segs as f32);
            let th = v * TAU;
            let st = sin_f32(th);
            let ct = cos_f32(th);
            let rr = major + minor * ct;
            let x = rr * sp;
            let y = minor * st;
            let z = rr * cp;
            let nx = ct * sp;
            let ny = st;
            let nz = ct * cp;
            obj.push_str(&format!("v {:.4} {:.4} {:.4}\n", x, y, z));
            obj.push_str(&format!("vt {:.4} {:.4}\n", u, 1.0 - v));
            obj.push_str(&format!("vn {:.4} {:.4} {:.4}\n", nx, ny, nz));
        }
    }
    for i in 0..major_segs {
        for j in 0..minor_segs {
            let a = i * stride + j + 1;
            let b = (i + 1) * stride + j + 1;
            let c = a + 1;
            let d = b + 1;
            obj.push_str(&format!("f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}\n"));
            obj.push_str(&format!("f {b}/{b}/{b} {d}/{d}/{d} {c}/{c}/{c}\n"));
        }
    }
}
