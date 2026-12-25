//! Real-time Cook-Torrance GGX 3D PBR software renderer (`Sphere`, `Cube`, `Cylinder`, `Torus`)
//! + Wavefront `.obj` & `.mtl` mesh/material exporter for TextureStudio Pro.
//!
//! All framebuffers live on the heap (`RgbaImage`). Static per-mesh ray-intersection geometry
//! (world-space orthonormal TBN frame, view direction, and UV coordinates) is lazily cached in
//! `MeshLutCache` per `(mesh, yaw_deg, pitch_deg)`, and BOTH geometry building and the per-pixel
//! Cook-Torrance GGX + tangent-space normal perturbation + studio IBL + emission + Reinhard gamma
//! shading loop run **100% in pure-integer Q12 fixed-point arithmetic (`Q12 = 4096`)** with ZERO
//! soft-float trig or `sqrtf` so bare-metal `x86_64-unknown-none` (`+soft-float`) updates in <30ms.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

use crate::math::{
    asin_turns_q12, atan2_turns_q12, clamp01_q12, cos_f32, cos_q12, cross3_q12, deg_to_turns_q12,
    dot3_q12, isqrt_u32, isqrt_u64, lerp_q12, normalize3_q12, sin_f32, sin_q12, PI, Q12, TAU,
};
use crate::pbr::{pack_rgba, unpack_rgba, PbrMaps, TEX_SIZE};

/// Internal heap framebuffer resolution for crisp, snappy 3D PBR preview rendering.
pub const PREVIEW_RES: usize = 96;

/// Exact compile-time sRGB -> linear Q12 LUT (`(v/255)^2 * 4096`).
const SRGB_TO_LIN_Q12: [u16; 256] = {
    let mut t = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        t[i] = ((i * i * 4096 + 32512) / 65025) as u16;
        i += 1;
    }
    t
};

/// Exact compile-time `u8 -> Q12` LUT (`round(v / 255 * 4096)`).
const U8_TO_Q12: [u16; 256] = {
    let mut t = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        t[i] = ((i * 4096 + 127) / 255) as u16;
        i += 1;
    }
    t
};

/// Exact compile-time normal channel `u8 -> Q12` LUT (`round((v/255 * 2 - 1) * 4096)`).
const NORM_U8_TO_Q12: [i16; 256] = {
    let mut t = [0i16; 256];
    let mut i = 0usize;
    while i < 256 {
        let v = (((i as i32) * 8192 + 127) / 255) - 4096;
        t[i] = v as i16;
        i += 1;
    }
    t
};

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

    pub const fn index(self) -> usize {
        match self {
            Self::Sphere => 0,
            Self::Cube => 1,
            Self::Cylinder => 2,
            Self::Torus => 3,
        }
    }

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

/// Precomputed camera ray direction (world-space Q12 unit vector) and background vignette glow.
#[derive(Debug, Clone, Copy)]
struct CameraRay {
    rd: [i16; 3],
    bg_glow: u8,
}

#[derive(Debug, Clone)]
struct CameraRays {
    size: usize,
    rays: Vec<CameraRay>,
}

impl CameraRays {
    fn new(size: usize) -> Self {
        let dim = size.max(16);
        let dim_i = dim as i32;
        let mut rays = Vec::with_capacity(dim * dim);
        for py in 0..dim {
            let ndc_y = ((dim_i - (2 * py as i32 + 1)) * Q12) / dim_i;
            let ry = (ndc_y * 2540) >> 12; // * 0.62
            let ny2 = (ndc_y * ndc_y) >> 12;
            for px in 0..dim {
                let ndc_x = ((2 * px as i32 + 1 - dim_i) * Q12) / dim_i;
                let rx = (ndc_x * 2540) >> 12; // * 0.62
                let rd = normalize3_q12(rx, ry, -Q12);
                let r2 = ((ndc_x * ndc_x) >> 12) + ny2;
                let att = clamp01_q12((r2 * 2662) >> 12); // * 0.65
                let bg_glow = (((Q12 - att) * 18) >> 12).clamp(0, 18) as u8;
                rays.push(CameraRay {
                    rd: [rd[0] as i16, rd[1] as i16, rd[2] as i16],
                    bg_glow,
                });
            }
        }
        Self { size: dim, rays }
    }
}

/// Precomputed per-pixel 3D geometry in world-space Q12 fixed-point.
#[derive(Debug, Clone, Copy)]
pub struct MeshPixel {
    /// `0` = background miss, `1` = hit surface
    pub hit: u8,
    /// Precomputed radial background glow (`0..=18`)
    pub bg_glow: u8,
    /// Texture UV in Q12 (`0..=4095`)
    pub u_q12: u16,
    pub v_q12: u16,
    /// World-space orthonormal surface normal `N`, tangent `T`, bitangent `B` in Q12
    pub nx: i16,
    pub ny: i16,
    pub nz: i16,
    pub tx: i16,
    pub ty: i16,
    pub tz: i16,
    pub bx: i16,
    pub by: i16,
    pub bz: i16,
    /// World-space view vector `V = -rd_world` in Q12
    pub vx: i16,
    pub vy: i16,
    pub vz: i16,
}

impl MeshPixel {
    #[inline(always)]
    const fn miss(bg_glow: u8) -> Self {
        Self {
            hit: 0,
            bg_glow,
            u_q12: 0,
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
            vx: 0,
            vy: 0,
            vz: Q12 as i16,
        }
    }
}

/// Cached per-pixel geometry LUT for one `(mesh, yaw_deg, pitch_deg, size)` configuration.
#[derive(Debug, Clone)]
pub struct MeshLut {
    pub yaw_deg: i32,
    pub pitch_deg: i32,
    pub size: usize,
    pub pixels: Vec<MeshPixel>,
}

/// Lazy per-mesh geometry LUT cache (one slot per `MeshKind` + shared `CameraRays`).
/// Switching between `Sphere`/`Cube`/`Cylinder`/`Torus`, painting 2D strokes, or rotating
/// lights reuses cached geometry in O(1) without re-running ray intersections.
#[derive(Debug, Clone)]
pub struct MeshLutCache {
    size: usize,
    rays: CameraRays,
    slots: [Option<MeshLut>; 4],
}

impl MeshLutCache {
    pub fn new(size: usize) -> Self {
        let dim = size.max(16);
        Self {
            size: dim,
            rays: CameraRays::new(dim),
            slots: [None, None, None, None],
        }
    }

    /// Inspect whether a geometry LUT for `(mesh, yaw_deg, pitch_deg)` is already cached.
    #[cfg(test)]
    pub fn get_cached(&self, mesh: MeshKind, yaw_deg: i32, pitch_deg: i32) -> Option<&MeshLut> {
        let slot = self.slots[mesh.index()].as_ref()?;
        if slot.yaw_deg == yaw_deg && slot.pitch_deg == pitch_deg && slot.size == self.size {
            Some(slot)
        } else {
            None
        }
    }

    /// Return the cached geometry LUT for `(mesh, yaw_deg, pitch_deg)`, lazily building it in
    /// pure-integer Q12 arithmetic on first access or after camera orbit changes.
    pub fn get_or_build(&mut self, mesh: MeshKind, yaw_deg: i32, pitch_deg: i32) -> &MeshLut {
        let idx = mesh.index();
        let hit = match &self.slots[idx] {
            Some(lut) => lut.yaw_deg == yaw_deg && lut.pitch_deg == pitch_deg && lut.size == self.size,
            None => false,
        };
        if !hit {
            let built = MeshLut::build_with_rays(mesh, yaw_deg, pitch_deg, &self.rays);
            self.slots[idx] = Some(built);
        }
        self.slots[idx].as_ref().unwrap()
    }
}

#[derive(Clone, Copy)]
struct SurfaceHitQ12 {
    normal: [i32; 3],
    tangent: [i32; 3],
    bitangent_up: [i32; 3],
    u_q12: u16,
    v_q12: u16,
}

#[inline(always)]
fn rot_world_to_local_q12(v: [i32; 3], sy: i32, cy: i32, sp: i32, cp: i32) -> [i32; 3] {
    // M^T = R_y(-yaw) * R_x(-pitch)
    let x1 = v[0];
    let y1 = (v[1] * cp + v[2] * sp) >> 12;
    let z1 = (-v[1] * sp + v[2] * cp) >> 12;
    [(x1 * cy - z1 * sy) >> 12, y1, (x1 * sy + z1 * cy) >> 12]
}

#[inline(always)]
fn rot_local_to_world_q12(v: [i32; 3], sy: i32, cy: i32, sp: i32, cp: i32) -> [i32; 3] {
    // M = R_x(pitch) * R_y(yaw)
    let x1 = (v[0] * cy + v[2] * sy) >> 12;
    let y1 = v[1];
    let z1 = (-v[0] * sy + v[2] * cy) >> 12;
    [x1, (y1 * cp - z1 * sp) >> 12, (y1 * sp + z1 * cp) >> 12]
}

#[inline]
fn intersect_sphere_q12(ro: [i32; 3], ro_sq_q12: i32, rd: [i32; 3]) -> Option<SurfaceHitQ12> {
    // R = 1.08 -> R^2 = 1.1664 -> 4778 in Q12, 1/R = 0.925926 -> 3793 in Q12
    const R2_Q12: i32 = 4778;
    const INV_R_Q12: i32 = 3793;

    let b = dot3_q12(ro, rd);
    let c = ro_sq_q12 - R2_Q12;
    let disc_q24 = (b as i64) * (b as i64) - (c as i64) * (Q12 as i64);
    if disc_q24 < 0 {
        return None;
    }
    let sd = isqrt_u64(disc_q24 as u64) as i32;
    let t = -b - sd;
    if t <= 0 {
        return None;
    }
    let px = ro[0] + ((rd[0] * t) >> 12);
    let py = ro[1] + ((rd[1] * t) >> 12);
    let pz = ro[2] + ((rd[2] * t) >> 12);
    let n = [
        ((px * INV_R_Q12) >> 12).clamp(-Q12, Q12),
        ((py * INV_R_Q12) >> 12).clamp(-Q12, Q12),
        ((pz * INV_R_Q12) >> 12).clamp(-Q12, Q12),
    ];
    let u_q12 = ((2048 + atan2_turns_q12(n[0], n[2])) & 4095) as u16;
    let v_q12 = (2048 - (asin_turns_q12(n[1]) << 1)).clamp(0, 4095) as u16;
    let t_len_sq = n[2] * n[2] + n[0] * n[0];
    let tangent = if t_len_sq > 64 {
        normalize3_q12(n[2], 0, -n[0])
    } else {
        [Q12, 0, 0]
    };
    let bitangent_up = cross3_q12(n, tangent);
    Some(SurfaceHitQ12 { normal: n, tangent, bitangent_up, u_q12, v_q12 })
}

#[inline]
fn intersect_cube_q12(ro: [i32; 3], rd: [i32; 3]) -> Option<SurfaceHitQ12> {
    // H = 0.80 -> 3277 in Q12; 1 / (2*H) = 0.625 -> 2560 in Q12 (exact)
    const H: i32 = 3277;
    const INV_2H: i32 = 2560;

    let mut tmin = i32::MIN / 2;
    let mut tmax = i32::MAX / 2;
    let mut hit_axis = 0u8;
    let mut hit_pos = true;

    let axes = [(ro[0], rd[0], 0u8), (ro[1], rd[1], 1u8), (ro[2], rd[2], 2u8)];
    for &(o, d, ax) in &axes {
        if d.abs() < 4 {
            if o < -H || o > H {
                return None;
            }
        } else {
            let mut t0 = (((-H - o) as i64) << 12) / (d as i64);
            let mut t1 = (((H - o) as i64) << 12) / (d as i64);
            let mut pos = false;
            if t0 > t1 {
                core::mem::swap(&mut t0, &mut t1);
                pos = true;
            }
            let t0i = t0.clamp((i32::MIN / 2) as i64, (i32::MAX / 2) as i64) as i32;
            let t1i = t1.clamp((i32::MIN / 2) as i64, (i32::MAX / 2) as i64) as i32;
            if t0i > tmin {
                tmin = t0i;
                hit_axis = ax;
                hit_pos = pos;
            }
            if t1i < tmax {
                tmax = t1i;
            }
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmin <= 0 {
        return None;
    }

    let px = ro[0] + (((rd[0] as i64) * (tmin as i64)) >> 12) as i32;
    let py = ro[1] + (((rd[1] as i64) * (tmin as i64)) >> 12) as i32;
    let pz = ro[2] + (((rd[2] as i64) * (tmin as i64)) >> 12) as i32;

    let (normal, tangent, bitangent_up, u, v) = match (hit_axis, hit_pos) {
        (0, true) => (
            [Q12, 0, 0],
            [0, 0, -Q12],
            [0, Q12, 0],
            2048 - ((pz * INV_2H) >> 12),
            2048 - ((py * INV_2H) >> 12),
        ),
        (0, false) => (
            [-Q12, 0, 0],
            [0, 0, Q12],
            [0, Q12, 0],
            2048 + ((pz * INV_2H) >> 12),
            2048 - ((py * INV_2H) >> 12),
        ),
        (1, true) => (
            [0, Q12, 0],
            [Q12, 0, 0],
            [0, 0, -Q12],
            2048 + ((px * INV_2H) >> 12),
            2048 + ((pz * INV_2H) >> 12),
        ),
        (1, false) => (
            [0, -Q12, 0],
            [Q12, 0, 0],
            [0, 0, Q12],
            2048 + ((px * INV_2H) >> 12),
            2048 - ((pz * INV_2H) >> 12),
        ),
        (2, true) => (
            [0, 0, Q12],
            [Q12, 0, 0],
            [0, Q12, 0],
            2048 + ((px * INV_2H) >> 12),
            2048 - ((py * INV_2H) >> 12),
        ),
        _ => (
            [0, 0, -Q12],
            [-Q12, 0, 0],
            [0, Q12, 0],
            2048 - ((px * INV_2H) >> 12),
            2048 - ((py * INV_2H) >> 12),
        ),
    };

    Some(SurfaceHitQ12 {
        normal,
        tangent,
        bitangent_up,
        u_q12: u.clamp(0, 4095) as u16,
        v_q12: v.clamp(0, 4095) as u16,
    })
}

#[inline]
fn intersect_cylinder_q12(ro: [i32; 3], ro_xz_sq_q12: i64, rd: [i32; 3]) -> Option<SurfaceHitQ12> {
    // R = 0.84 -> R^2 = 0.7056 -> 2890 in Q12; HH = 0.92 -> 3768 in Q12
    const R2_Q12: i64 = 2890;
    const HH: i32 = 3768;
    const INV_R_Q12: i32 = 4876;
    const INV_2HH_Q12: i32 = 2226;
    const INV_2R_Q12: i32 = 2438;

    let mut best_t: i64 = 65536; // 16.0 units upper bound prevents grazing-ray overflow
    let mut best: Option<SurfaceHitQ12> = None;

    // 1. Curved side wall: x^2 + z^2 = R^2
    let a = ((rd[0] as i64) * (rd[0] as i64) + (rd[2] as i64) * (rd[2] as i64)) >> 12;
    if a > 4 {
        let b = ((ro[0] as i64) * (rd[0] as i64) + (ro[2] as i64) * (rd[2] as i64)) >> 12;
        let c = ro_xz_sq_q12 - R2_Q12;
        let disc = b * b - a * c;
        if disc >= 0 {
            let sd = isqrt_u64(disc as u64) as i64;
            let t = ((-b - sd) << 12) / a;
            if t > 0 && t < best_t {
                let py = ro[1] + (((rd[1] as i64) * t) >> 12) as i32;
                if py >= -HH && py <= HH {
                    best_t = t;
                    let px = ro[0] + (((rd[0] as i64) * t) >> 12) as i32;
                    let pz = ro[2] + (((rd[2] as i64) * t) >> 12) as i32;
                    let nx = ((px * INV_R_Q12) >> 12).clamp(-Q12, Q12);
                    let nz = ((pz * INV_R_Q12) >> 12).clamp(-Q12, Q12);
                    let u_q12 = ((2048 + atan2_turns_q12(nx, nz)) & 4095) as u16;
                    let v_q12 = (2048 - ((py * INV_2HH_Q12) >> 12)).clamp(0, 4095) as u16;
                    best = Some(SurfaceHitQ12 {
                        normal: [nx, 0, nz],
                        tangent: [nz, 0, -nx],
                        bitangent_up: [0, Q12, 0],
                        u_q12,
                        v_q12,
                    });
                }
            }
        }
    }

    // 2. Top & bottom circular caps
    if rd[1].abs() > 4 {
        for &(cap_y, ny) in &[(HH, Q12), (-HH, -Q12)] {
            let t = (((cap_y - ro[1]) as i64) << 12) / (rd[1] as i64);
            if t > 0 && t < best_t {
                let px = ro[0] + (((rd[0] as i64) * t) >> 12) as i32;
                let pz = ro[2] + (((rd[2] as i64) * t) >> 12) as i32;
                let r2 = ((px as i64) * (px as i64) + (pz as i64) * (pz as i64)) >> 12;
                if r2 <= R2_Q12 {
                    best_t = t;
                    let u_q12 = (2048 + ((px * INV_2R_Q12) >> 12)).clamp(0, 4095) as u16;
                    let v_q12 = if ny > 0 {
                        (2048 + ((pz * INV_2R_Q12) >> 12)).clamp(0, 4095) as u16
                    } else {
                        (2048 - ((pz * INV_2R_Q12) >> 12)).clamp(0, 4095) as u16
                    };
                    best = Some(SurfaceHitQ12 {
                        normal: [0, ny, 0],
                        tangent: [Q12, 0, 0],
                        bitangent_up: [0, 0, -ny],
                        u_q12,
                        v_q12,
                    });
                }
            }
        }
    }

    best
}

#[inline]
fn intersect_torus_q12(ro: [i32; 3], ro_sq_q12: i32, rd: [i32; 3]) -> Option<SurfaceHitQ12> {
    // MAJOR = 0.78 -> 3195; MINOR = 0.34 -> 1393; BOUND_R = 1.14 -> BOUND_R^2 = 5323
    const MAJOR: i32 = 3195;
    const MINOR: i32 = 1393;
    const SLAB_Y: i32 = MINOR + 32;
    const BOUND_R2_Q12: i32 = 5323;

    // 1. Bounding sphere rejection
    let b = dot3_q12(ro, rd);
    let c = ro_sq_q12 - BOUND_R2_Q12;
    let disc_q24 = (b as i64) * (b as i64) - (c as i64) * (Q12 as i64);
    if disc_q24 < 0 {
        return None;
    }
    let sd = isqrt_u64(disc_q24 as u64) as i64;
    let mut t = (-(b as i64) - sd).max(0);
    let mut t_max = -(b as i64) + sd;
    if t_max <= 0 {
        return None;
    }

    // 2. Vertical y-slab tightening (|y| <= MINOR + epsilon) skips empty space fast
    if rd[1].abs() < 4 {
        if ro[1].abs() > SLAB_Y {
            return None;
        }
    } else {
        let ty0 = (((-SLAB_Y - ro[1]) as i64) << 12) / (rd[1] as i64);
        let ty1 = (((SLAB_Y - ro[1]) as i64) << 12) / (rd[1] as i64);
        let (s_min, s_max) = if ty0 < ty1 { (ty0, ty1) } else { (ty1, ty0) };
        if s_min > t {
            t = s_min;
        }
        if s_max < t_max {
            t_max = s_max;
        }
        if t > t_max {
            return None;
        }
    }

    // 3. Pure-integer Q12 sphere-tracing
    for _ in 0..24 {
        let px = ro[0] + (((rd[0] as i64) * t) >> 12) as i32;
        let py = ro[1] + (((rd[1] as i64) * t) >> 12) as i32;
        let pz = ro[2] + (((rd[2] as i64) * t) >> 12) as i32;
        let xz_sq = ((px as i64) * (px as i64) + (pz as i64) * (pz as i64)) as u64;
        let len_xz = isqrt_u64(xz_sq) as i32;
        let qx = len_xz - MAJOR;
        let d_sq = ((qx as i64) * (qx as i64) + (py as i64) * (py as i64)) as u64;
        let d = (isqrt_u64(d_sq) as i32) - MINOR;
        if d < 17 {
            let lxz = len_xz.max(1);
            let cx = ((px as i64 * MAJOR as i64) / lxz as i64) as i32;
            let cz = ((pz as i64 * MAJOR as i64) / lxz as i64) as i32;
            let normal = normalize3_q12(px - cx, py, pz - cz);
            let u_q12 = ((2048 + atan2_turns_q12(px, pz)) & 4095) as u16;
            let theta = atan2_turns_q12(py, lxz - MAJOR);
            let v_q12 = ((2048 - theta) & 4095) as u16;
            let tangent = normalize3_q12(pz, 0, -px);
            let bitangent_up = cross3_q12(normal, tangent);
            return Some(SurfaceHitQ12 { normal, tangent, bitangent_up, u_q12, v_q12 });
        }
        t += d as i64;
        if t > t_max {
            break;
        }
    }
    None
}

impl MeshLut {
    #[cfg(test)]
    pub fn build(mesh: MeshKind, yaw_deg: i32, pitch_deg: i32, size: usize) -> Self {
        let rays = CameraRays::new(size);
        Self::build_with_rays(mesh, yaw_deg, pitch_deg, &rays)
    }

    fn build_with_rays(mesh: MeshKind, yaw_deg: i32, pitch_deg: i32, cam_rays: &CameraRays) -> Self {
        let dim = cam_rays.size;
        let yaw_q12 = deg_to_turns_q12(yaw_deg);
        let pitch_q12 = deg_to_turns_q12(pitch_deg);
        let sy = sin_q12(yaw_q12);
        let cy = cos_q12(yaw_q12);
        let sp = sin_q12(pitch_q12);
        let cp = cos_q12(pitch_q12);

        // Camera origin = (0, 0, 3.15) -> 12902 in Q12
        let cam_origin = [0, 0, 12902];
        let ro_local = rot_world_to_local_q12(cam_origin, sy, cy, sp, cp);
        let ro_sq_q12 = (((ro_local[0] as i64) * (ro_local[0] as i64)
            + (ro_local[1] as i64) * (ro_local[1] as i64)
            + (ro_local[2] as i64) * (ro_local[2] as i64))
            >> 12) as i32;
        let ro_xz_sq_q12 =
            ((ro_local[0] as i64) * (ro_local[0] as i64) + (ro_local[2] as i64) * (ro_local[2] as i64))
                >> 12;

        let mut pixels = Vec::with_capacity(dim * dim);
        for ray in &cam_rays.rays {
            let rd_world = [ray.rd[0] as i32, ray.rd[1] as i32, ray.rd[2] as i32];
            let rd_local = rot_world_to_local_q12(rd_world, sy, cy, sp, cp);

            let hit = match mesh {
                MeshKind::Sphere => intersect_sphere_q12(ro_local, ro_sq_q12, rd_local),
                MeshKind::Cube => intersect_cube_q12(ro_local, rd_local),
                MeshKind::Cylinder => intersect_cylinder_q12(ro_local, ro_xz_sq_q12, rd_local),
                MeshKind::Torus => intersect_torus_q12(ro_local, ro_sq_q12, rd_local),
            };

            match hit {
                Some(h) => {
                    let nw = rot_local_to_world_q12(h.normal, sy, cy, sp, cp);
                    let tw = rot_local_to_world_q12(h.tangent, sy, cy, sp, cp);
                    let bw = rot_local_to_world_q12(h.bitangent_up, sy, cy, sp, cp);
                    pixels.push(MeshPixel {
                        hit: 1,
                        bg_glow: ray.bg_glow,
                        u_q12: h.u_q12,
                        v_q12: h.v_q12,
                        nx: nw[0] as i16,
                        ny: nw[1] as i16,
                        nz: nw[2] as i16,
                        tx: tw[0] as i16,
                        ty: tw[1] as i16,
                        tz: tw[2] as i16,
                        bx: bw[0] as i16,
                        by: bw[1] as i16,
                        bz: bw[2] as i16,
                        vx: (-rd_world[0]) as i16,
                        vy: (-rd_world[1]) as i16,
                        vz: (-rd_world[2]) as i16,
                    });
                }
                None => pixels.push(MeshPixel::miss(ray.bg_glow)),
            }
        }

        Self {
            yaw_deg,
            pitch_deg,
            size: dim,
            pixels,
        }
    }
}

/// Procedural studio softbox IBL reflection environment in pure Q12 fixed-point.
#[inline]
fn sample_studio_env_q12(dir: [i32; 3], roughness: i32, rig: LightRig) -> [i32; 3] {
    let y = dir[1].clamp(-Q12, Q12);
    let horizon = Q12 - y.abs();
    let h2 = (horizon * horizon) >> 12;

    let (sky_top, mid, floor, box_col) = match rig {
        LightRig::Studio => (
            [1720i32, 2294, 3195], // (0.42, 0.56, 0.78)
            [983, 1188, 1556],     // (0.24, 0.29, 0.38)
            [287, 369, 532],       // (0.07, 0.09, 0.13)
            [6349, 6636, 7045],    // (1.55, 1.62, 1.72)
        ),
        LightRig::WarmKey => (
            [1966, 1720, 2294],    // (0.48, 0.42, 0.56)
            [1393, 1024, 819],     // (0.34, 0.25, 0.20)
            [369, 287, 328],       // (0.09, 0.07, 0.08)
            [7373, 5939, 4424],    // (1.80, 1.45, 1.08)
        ),
        LightRig::CyberRim => (
            [737, 1802, 2785],     // (0.18, 0.44, 0.68)
            [901, 655, 1475],      // (0.22, 0.16, 0.36)
            [205, 328, 573],       // (0.05, 0.08, 0.14)
            [3482, 6758, 7578],    // (0.85, 1.65, 1.85)
        ),
    };

    let mut env = if y >= 0 {
        [
            lerp_q12(mid[0], sky_top[0], y),
            lerp_q12(mid[1], sky_top[1], y),
            lerp_q12(mid[2], sky_top[2], y),
        ]
    } else {
        let ny = -y;
        [
            lerp_q12(mid[0], floor[0], ny),
            lerp_q12(mid[1], floor[1], ny),
            lerp_q12(mid[2], floor[2], ny),
        ]
    };

    let h_fac = (h2 * (Q12 - (roughness >> 1))) >> 12;
    env[0] += (737 * h_fac) >> 12;  // 0.18
    env[1] += (901 * h_fac) >> 12;  // 0.22
    env[2] += (1147 * h_fac) >> 12; // 0.28

    // Overhead studio softbox strip — blurs smoothly as roughness increases
    let sharpness = lerp_q12(Q12, 737, roughness); // 1.0 -> 0.18
    if y > 1229 && dir[2] > -1229 {
        let strip = (clamp01_q12(((y - 1229) * 9011) >> 12) * sharpness) >> 12;
        let gain = (((strip * strip) >> 12) * 3482) >> 12; // * 0.85
        env[0] += (box_col[0] * gain) >> 12;
        env[1] += (box_col[1] * gain) >> 12;
        env[2] += (box_col[2] * gain) >> 12;
    }

    // Side fill strip for metallic silhouette separation
    if dir[0] < -1843 && y > -819 {
        let side = (clamp01_q12(((-dir[0] - 1843) * 7373) >> 12) * sharpness) >> 12;
        let side_w = (side * 1843) >> 12; // * 0.45
        env[0] += (1843 * side_w) >> 12;  // 0.45
        env[1] += (2662 * side_w) >> 12;  // 0.65
        env[2] += (3891 * side_w) >> 12;  // 0.95
    }
    env
}

/// Evaluate Cook-Torrance GGX direct light contribution in 100% pure-integer Q12 arithmetic.
#[inline]
#[allow(clippy::too_many_arguments)]
fn eval_cook_torrance_q12(
    n: [i32; 3],
    v: [i32; 3],
    l: [i32; 3],
    light_rad: [i32; 3],
    albedo: [i32; 3],
    f0: [i32; 3],
    n_dot_v: i32,
    a2_q16: i64,
    k_g: i32,
    one_minus_k: i32,
    g_v: i32,
    kd_scale: i32,
) -> [i32; 3] {
    let n_dot_l = dot3_q12(n, l);
    if n_dot_l <= 0 {
        return [0, 0, 0];
    }

    let h = normalize3_q12(l[0] + v[0], l[1] + v[1], l[2] + v[2]);
    let n_dot_h = dot3_q12(n, h).max(0);
    let h_dot_v = dot3_q12(h, v).clamp(0, Q12);

    // GGX Normal Distribution Function (Q16 intermediate preserves razor-sharp smooth highlights)
    let ndh2 = ((n_dot_h * n_dot_h) >> 12) as i64;
    let denom_q16 = ((ndh2 * (a2_q16 - 65536)) >> 12) + 65536;
    let denom2_q32 = denom_q16 * denom_q16 + 43_000;
    // 1304 * 65536 = 85_458_944 == (4096 / PI) * 65536
    let d_ggx = ((a2_q16 * 85_458_944) / denom2_q32).min(65536) as i32;

    // Schlick Fresnel F0 + (1 - F0) * (1 - H.V)^5
    let om = Q12 - h_dot_v;
    let om2 = (om * om) >> 12;
    let om5 = (((om2 * om2) >> 12) * om) >> 12;

    // Smith-Schlick Geometry term
    let g_l = (n_dot_l * Q12) / (((n_dot_l * one_minus_k) >> 12) + k_g).max(1);
    let g = (g_v * g_l) >> 12;

    // spec_denom = 4 * n_dot_v * n_dot_l + 0.001 in Q12
    let spec_denom = (((n_dot_v * n_dot_l) >> 10) + 4) as i64;
    let spec_scale = ((d_ggx as i64 * g as i64) / spec_denom).min(131072) as i32;

    let mut out = [0i32; 3];
    for c in 0..3 {
        let fc = f0[c] + (((Q12 - f0[c]) * om5) >> 12);
        let diff = (((kd_scale * (Q12 - fc)) >> 12) * albedo[c]) >> 12;
        let spec = ((fc as i64 * spec_scale as i64) >> 12) as i32;
        let lit = ((diff + spec) as i64 * light_rad[c] as i64) >> 12;
        out[c] = ((lit * n_dot_l as i64) >> 12) as i32;
    }
    out
}

/// Pure-integer Reinhard tone mapping (`c / (c + 0.85)`) + sRGB `sqrt` gamma encoding.
#[inline(always)]
fn tonemap_q12_to_srgb_u8(v_q12: i32) -> u8 {
    if v_q12 <= 0 {
        return 0;
    }
    let v = v_q12 as u64;
    // 0.85 * 4096 = 3482; mapped_q16 in [0, 65536) => isqrt gives [0, 256]
    let mapped_q16 = ((v << 16) / (v + 3482)) as u32;
    let s = isqrt_u32(mapped_q16);
    ((s * 255 + 128) >> 8).min(255) as u8
}

/// Render the live-lit 3D PBR mesh preview from a precomputed `MeshLut` in 100% pure-integer Q12.
pub fn render_pbr_preview_with_lut(maps: &PbrMaps, lut: &MeshLut, cam: Camera3D) -> RgbaImage {
    let dim = lut.size;
    let mut pixels = vec![0u32; dim * dim];

    // Key & rim light directions in Q12
    let la_q12 = deg_to_turns_q12(cam.light_azim_deg);
    let le_q12 = deg_to_turns_q12(cam.light_elev_deg);
    let ce = cos_q12(le_q12);
    let key_dir = normalize3_q12(
        (sin_q12(la_q12) * ce) >> 12,
        sin_q12(le_q12),
        (cos_q12(la_q12) * ce) >> 12,
    );
    let rim_dir = normalize3_q12(((-key_dir[0] * 2867) >> 12) - 1638, 1434, -2253);

    let (key_col, rim_col, bg_top, bg_bot) = match cam.rig {
        LightRig::Studio => (
            [11264i32, 11059, 10854], // (2.75, 2.70, 2.65)
            [2662i32, 3768, 5530],    // (0.65, 0.92, 1.35)
            (18i32, 24i32, 38i32),
            (9i32, 13i32, 22i32),
        ),
        LightRig::WarmKey => (
            [12288, 9626, 7578],      // (3.00, 2.35, 1.85)
            [2253, 2949, 5120],       // (0.55, 0.72, 1.25)
            (26, 20, 32),
            (11, 10, 18),
        ),
        LightRig::CyberRim => (
            [7782, 10854, 12698],     // (1.90, 2.65, 3.10)
            [6349, 1843, 5530],       // (1.55, 0.45, 1.35)
            (12, 20, 36),
            (8, 10, 22),
        ),
    };

    let dim_i = dim as i32;
    for py in 0..dim {
        let bg_t = (py as i32) * 255 / dim_i;
        let bg_r = (bg_top.0 + ((bg_bot.0 - bg_top.0) * bg_t) / 255) as u8;
        let bg_g = (bg_top.1 + ((bg_bot.1 - bg_top.1) * bg_t) / 255) as u8;
        let bg_b = (bg_top.2 + ((bg_bot.2 - bg_top.2) * bg_t) / 255) as u8;
        let row_off = py * dim;

        for px in 0..dim {
            let idx = row_off + px;
            let mp = lut.pixels[idx];
            if mp.hit == 0 {
                let glow = mp.bg_glow;
                pixels[idx] = pack_rgba(
                    bg_r.saturating_add(glow >> 1),
                    bg_g.saturating_add(((glow as u16) * 2 / 3) as u8),
                    bg_b.saturating_add(glow),
                    255,
                );
                continue;
            }

            // Sample 256x256 PBR texture maps at (u, v) via exact Q12 >> 4 shift
            let tx = ((mp.u_q12 as usize) >> 4) & 255;
            let ty = ((mp.v_q12 as usize) >> 4) & 255;
            let tidx = ty * TEX_SIZE + tx;

            let (ar, ag, ab, _) = unpack_rgba(maps.albedo[tidx]);
            let mut albedo = [
                SRGB_TO_LIN_Q12[ar as usize] as i32,
                SRGB_TO_LIN_Q12[ag as usize] as i32,
                SRGB_TO_LIN_Q12[ab as usize] as i32,
            ];

            if cam.uv_checker {
                let chk = (((tx >> 4) + (ty >> 4)) & 1) == 0;
                let tint = if chk { [3482, 3768, 4096] } else { [737, 983, 1393] };
                albedo[0] = lerp_q12(albedo[0], tint[0], 2253); // 0.55
                albedo[1] = lerp_q12(albedo[1], tint[1], 2253);
                albedo[2] = lerp_q12(albedo[2], tint[2], 2253);
            }

            let rough = (U8_TO_Q12[maps.roughness[tidx] as usize] as i32).clamp(287, Q12); // [0.07, 1.0]
            let metal = U8_TO_Q12[maps.metallic[tidx] as usize] as i32;
            let em_u8 = maps.emission[tidx];

            // Perturb world-space TBN frame directly with tangent-space Sobel normal map
            let (nr, ng, nb, _) = unpack_rgba(maps.normal[tidx]);
            let n_world = if nr == 128 && ng == 128 && nb == 255 {
                [mp.nx as i32, mp.ny as i32, mp.nz as i32]
            } else {
                let tnx = NORM_U8_TO_Q12[nr as usize] as i32;
                let tny = NORM_U8_TO_Q12[ng as usize] as i32;
                let tnz = NORM_U8_TO_Q12[nb as usize] as i32;
                normalize3_q12(
                    (mp.tx as i32 * tnx + mp.bx as i32 * tny + mp.nx as i32 * tnz) >> 12,
                    (mp.ty as i32 * tnx + mp.by as i32 * tny + mp.ny as i32 * tnz) >> 12,
                    (mp.tz as i32 * tnx + mp.bz as i32 * tny + mp.nz as i32 * tnz) >> 12,
                )
            };
            let v_world = [mp.vx as i32, mp.vy as i32, mp.vz as i32];

            // Dielectric F0 = 0.04 (164 in Q12), metallic F0 = albedo
            let f0 = [
                lerp_q12(164, albedo[0], metal),
                lerp_q12(164, albedo[1], metal),
                lerp_q12(164, albedo[2], metal),
            ];

            // Shared Cook-Torrance GGX pre-terms for key + rim lights
            let n_dot_v = dot3_q12(n_world, v_world).max(4);
            let a_q12 = (rough * rough) >> 12;
            let a2_q16 = ((((a_q12 as i64) * (a_q12 as i64)) + 128) >> 8).max(1);
            let rp1 = rough + Q12;
            let k_g = (rp1 * rp1) >> 15; // (r + 1)^2 / 8
            let one_minus_k = Q12 - k_g;
            let g_v = (n_dot_v * Q12) / (((n_dot_v * one_minus_k) >> 12) + k_g).max(1);
            let kd_scale = ((Q12 - metal) * 1304) >> 12; // (1 - metallic) / PI

            let key_c = eval_cook_torrance_q12(
                n_world, v_world, key_dir, key_col, albedo, f0, n_dot_v, a2_q16, k_g, one_minus_k, g_v,
                kd_scale,
            );
            let rim_c = eval_cook_torrance_q12(
                n_world, v_world, rim_dir, rim_col, albedo, f0, n_dot_v, a2_q16, k_g, one_minus_k, g_v,
                kd_scale,
            );
            let mut color = [key_c[0] + rim_c[0], key_c[1] + rim_c[1], key_c[2] + rim_c[2]];

            // Studio Environment IBL specular reflection + hemisphere diffuse ambient
            let two_ndv = n_dot_v << 1;
            let refl = [
                ((two_ndv * n_world[0]) >> 12) - v_world[0],
                ((two_ndv * n_world[1]) >> 12) - v_world[1],
                ((two_ndv * n_world[2]) >> 12) - v_world[2],
            ];
            let env_spec = sample_studio_env_q12(refl, rough, cam.rig);
            let env_diff = sample_studio_env_q12(n_world, Q12, cam.rig);

            let omv = Q12 - n_dot_v;
            let omv2 = (omv * omv) >> 12;
            let omv5 = (((omv2 * omv2) >> 12) * omv) >> 12;
            let one_minus_r = Q12 - rough;
            let diff_w = ((Q12 - metal) * 1720) >> 12; // (1 - metal) * 0.42
            let spec_w = lerp_q12(3891, 901, rough); // lerp(0.95, 0.22, rough)

            for c in 0..3 {
                let max_f = if one_minus_r > f0[c] { one_minus_r } else { f0[c] };
                let f_ibl = f0[c] + (((max_f - f0[c]) * omv5) >> 12);
                let ibl_diff = (((albedo[c] * env_diff[c]) >> 12) * diff_w) >> 12;
                let ibl_spec = (((env_spec[c] * f_ibl) >> 12) * spec_w) >> 12;
                color[c] += ibl_diff + ibl_spec;
            }

            // Self-illuminated neon emission glow
            if em_u8 > 0 {
                let em_gain = ((U8_TO_Q12[em_u8 as usize] as i32) * 7782) >> 12; // * 1.9
                color[0] += ((U8_TO_Q12[ar as usize] as i32) * em_gain) >> 12;
                color[1] += ((U8_TO_Q12[ag as usize] as i32) * em_gain) >> 12;
                color[2] += ((U8_TO_Q12[ab as usize] as i32) * em_gain) >> 12;
            }

            pixels[idx] = pack_rgba(
                tonemap_q12_to_srgb_u8(color[0]),
                tonemap_q12_to_srgb_u8(color[1]),
                tonemap_q12_to_srgb_u8(color[2]),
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

/// Render the live-lit 3D PBR mesh preview using a lazy per-mesh `MeshLutCache`.
pub fn render_pbr_preview_cached(
    maps: &PbrMaps,
    mesh: MeshKind,
    cam: Camera3D,
    cache: &mut MeshLutCache,
) -> RgbaImage {
    let lut = cache.get_or_build(mesh, cam.yaw_deg, cam.pitch_deg);
    render_pbr_preview_with_lut(maps, lut, cam)
}

/// Standalone convenience entry point: render 3D PBR mesh preview into a heap-allocated `RgbaImage`.
#[cfg(test)]
pub fn render_pbr_preview(maps: &PbrMaps, mesh: MeshKind, cam: Camera3D, size: usize) -> RgbaImage {
    let lut = MeshLut::build(mesh, cam.yaw_deg, cam.pitch_deg, size);
    render_pbr_preview_with_lut(maps, &lut, cam)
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
