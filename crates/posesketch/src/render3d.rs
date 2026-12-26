//! PoseSketch — Pure-integer Q12 3D software renderer for the articulated artist mannequin.
//!
//! Renders into a cached `studio_io::RgbaImage` + heap `Vec<i32>` depth buffer with:
//! - Studio dark-glass cyclorama gradient (or neutral artist paper in Silhouette mode)
//! - Perspective 3D floor grid (`y = 0`) with horizon fade and subtle X/Z axes
//! - Directional key-light ground shadow projected onto `y = 0` + foot contact occlusion
//! - Painter-sorted + Z-buffered sculpted tapered capsules, ellipsoids, and bronze joint spheres
//! - Analytic per-pixel Lambertian + wrap diffuse + hemisphere fill + Blinn-Phong spec + Fresnel rim
//! - 4 Display Modes: `Shaded Clay`, `Wire Skeleton`, `Silhouette Value`, `Anatomy Proportions (7.5 Heads)`
//! - Interactive 2D joint handles + selected joint 3D XYZ axis gizmo

use alloc::vec::Vec;
use studio_io::RgbaImage;

use crate::math3d::{isqrt32, CameraBasis, LightState, ProjectedPoint, Vec3, Q12};
use crate::skeleton::{
    EvaluatedPose, JOINT_COUNT, JOINT_SPECS, J_CHEST, J_HEAD, J_L_ANKLE, J_L_ELBOW, J_L_HIP,
    J_L_KNEE, J_L_SHOULDER, J_L_WRIST, J_NECK, J_PELVIS, J_R_ANKLE, J_R_ELBOW, J_R_HIP, J_R_KNEE,
    J_R_SHOULDER, J_R_WRIST, J_SPINE, SKELETON_BONES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    ShadedClay,
    WireSkeleton,
    SilhouetteValue,
    AnatomyProportions,
}

impl DisplayMode {
    pub const ALL: [Self; 4] = [
        Self::ShadedClay,
        Self::WireSkeleton,
        Self::SilhouetteValue,
        Self::AnatomyProportions,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::ShadedClay => "Shaded Clay",
            Self::WireSkeleton => "Wire Skeleton",
            Self::SilhouetteValue => "Silhouette Value",
            Self::AnatomyProportions => "Anatomy Proportions (7.5 Heads)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ShadedClay => "Clay",
            Self::WireSkeleton => "Wire",
            Self::SilhouetteValue => "Silh",
            Self::AnatomyProportions => "7.5H",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        let k = s.trim();
        if k.eq_ignore_ascii_case("clay") || k.eq_ignore_ascii_case("shaded clay") {
            Some(Self::ShadedClay)
        } else if k.eq_ignore_ascii_case("wire") || k.eq_ignore_ascii_case("wire skeleton") {
            Some(Self::WireSkeleton)
        } else if k.eq_ignore_ascii_case("silh")
            || k.eq_ignore_ascii_case("silhouette")
            || k.eq_ignore_ascii_case("silhouette value")
        {
            Some(Self::SilhouetteValue)
        } else if k.eq_ignore_ascii_case("7.5h")
            || k.eq_ignore_ascii_case("anatomy")
            || k.eq_ignore_ascii_case("proportions")
            || k.eq_ignore_ascii_case("anatomy proportions (7.5 heads)")
        {
            Some(Self::AnatomyProportions)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Joint2D {
    pub sx: i32,
    pub sy: i32,
    pub depth: i32,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    pub mode: DisplayMode,
    pub grid_visible: bool,
    pub show_handles: bool,
    pub selected_joint: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatKind {
    /// Warm sculptural artist clay / birchwood limbs & torso
    Clay,
    /// Slightly warmer pale-ivory sculpted head cranium & face
    HeadClay,
    /// Darker machined bronze/walnut articulated joint ball-bearings
    JointBronze,
    /// Subtle warm-slate collar / pelvis trim accent
    TorsoAccent,
}

impl MatKind {
    #[inline]
    const fn base_rgb(self) -> (i32, i32, i32) {
        match self {
            Self::Clay => (220, 198, 174),
            Self::HeadClay => (230, 210, 188),
            Self::JointBronze => (124, 114, 108),
            Self::TorsoAccent => (202, 180, 158),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum PrimKind {
    Capsule {
        a: Vec3,
        b: Vec3,
        ra: i32,
        rb: i32,
    },
    Sphere {
        c: Vec3,
        r: i32,
    },
}

#[derive(Debug, Clone, Copy)]
struct Prim3D {
    kind: PrimKind,
    mat: MatKind,
    sort_depth: i32,
}

/// Pure-integer lighting parameters precomputed once per frame in camera-view coordinates.
struct FrameLight {
    /// Unit light vector in camera-view coords `(right, up, toward_cam)` in Q12.
    lx: i32,
    ly: i32,
    lv: i32,
    /// Blinn-Phong half-vector in camera-view coords in Q12.
    hx: i32,
    hy: i32,
    hv: i32,
}

impl FrameLight {
    fn from_world(light: LightState, cam: &CameraBasis) -> Self {
        let lw = light.direction_world();
        let lc = cam.dir_to_cam(lw);
        // Convert camera-forward (+Z away) to toward-camera (+V toward eye)
        let lx = lc.x;
        let ly = lc.y;
        let lv = -lc.z;
        let half = Vec3::new(lx, ly, lv + Q12).normalize_q12();
        Self {
            lx,
            ly,
            lv,
            hx: half.x,
            hy: half.y,
            hv: half.z,
        }
    }

    #[inline]
    fn shade(&self, nx: i32, ny: i32, nv: i32, mat: MatKind) -> u32 {
        let ndotl = (((nx as i64) * (self.lx as i64)
            + (ny as i64) * (self.ly as i64)
            + (nv as i64) * (self.lv as i64)) >> 12) as i32;

        // Sharp key light diffuse + subtle wrap so shadow planes remain sculpted & readable
        let key_diff = ndotl.max(0);
        let wrap = ((ndotl + Q12) >> 1).clamp(0, Q12);

        // Hemisphere ambient: cool studio skylight above, warm bounce floor below
        let sky_t = ((ny + Q12) >> 1).clamp(0, Q12);
        let amb_r = 760 + ((sky_t * 180) >> 12);
        let amb_g = 780 + ((sky_t * 260) >> 12);
        let amb_b = 840 + ((sky_t * 420) >> 12);

        // Key light tint (warm studio tungsten-daylight)
        let key_w = (key_diff * 78 + wrap * 16) / 100;
        let key_r = (key_w * 106) / 100;
        let key_g = (key_w * 99) / 100;
        let key_b = (key_w * 91) / 100;

        // Subtle cool cyan-sky Fresnel rim along grazing edges (`nv` small)
        let inv_v = (Q12 - nv.clamp(0, Q12)).max(0);
        let rim2 = ((inv_v as i64) * (inv_v as i64) >> 12) as i32;
        let rim = ((rim2 as i64) * (inv_v as i64) >> 12) as i32;
        // Boost rim slightly on the upper/back side
        let rim_boost = 700 + ((sky_t * 500) >> 12);
        let rim_w = ((rim as i64) * (rim_boost as i64) >> 12) as i32;

        // Subtle Blinn-Phong specular highlight (ndoth^8)
        let ndoth = (((nx as i64) * (self.hx as i64)
            + (ny as i64) * (self.hy as i64)
            + (nv as i64) * (self.hv as i64)) >> 12)
            .clamp(0, Q12 as i64) as i32;
        let s2 = ((ndoth as i64) * (ndoth as i64) >> 12) as i32;
        let s4 = ((s2 as i64) * (s2 as i64) >> 12) as i32;
        let s8 = ((s4 as i64) * (s4 as i64) >> 12) as i32;
        let spec_scale = match mat {
            MatKind::JointBronze => 1600,
            _ => 620,
        };
        let spec = ((s8 as i64) * (spec_scale as i64) >> 12) as i32;

        let (br, bg, bb) = mat.base_rgb();
        let lr = amb_r + key_r;
        let lg = amb_g + key_g;
        let lb = amb_b + key_b;

        let r = (((br * lr) >> 12) + ((rim_w * 85) >> 12) + ((spec * 255) >> 12)).clamp(14, 255) as u8;
        let g = (((bg * lg) >> 12) + ((rim_w * 145) >> 12) + ((spec * 246) >> 12)).clamp(16, 255) as u8;
        let b = (((bb * lb) >> 12) + ((rim_w * 205) >> 12) + ((spec * 235) >> 12)).clamp(20, 255) as u8;
        RgbaImage::pack(r, g, b, 255)
    }
}

#[inline]
fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, r: u8, g: u8, b: u8, alpha: u8) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 || alpha == 0 {
        return;
    }
    let idx = (y as usize) * (img.width as usize) + (x as usize);
    if alpha == 255 {
        img.pixels[idx] = RgbaImage::pack(r, g, b, 255);
        return;
    }
    let (dr, dg, db, _) = RgbaImage::unpack(img.pixels[idx]);
    let a = alpha as u32;
    let inv = 255 - a;
    let nr = ((r as u32 * a + dr as u32 * inv + 127) / 255) as u8;
    let ng = ((g as u32 * a + dg as u32 * inv + 127) / 255) as u8;
    let nb = ((b as u32 * a + db as u32 * inv + 127) / 255) as u8;
    img.pixels[idx] = RgbaImage::pack(nr, ng, nb, 255);
}

fn draw_line_alpha(
    img: &mut RgbaImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    r: u8,
    g: u8,
    b: u8,
    alpha: u8,
) {
    let w = img.width as i32;
    let h = img.height as i32;
    // Quick reject when completely off-screen on one side
    if (x0 < -4 && x1 < -4)
        || (x0 >= w + 4 && x1 >= w + 4)
        || (y0 < -4 && y1 < -4)
        || (y0 >= h + 4 && y1 >= h + 4)
    {
        return;
    }
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let max_steps = (dx - dy).min(w + h + 64);
    for _ in 0..=max_steps {
        if x0 >= 0 && y0 >= 0 && x0 < w && y0 < h {
            blend_pixel(img, x0, y0, r, g, b, alpha);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn draw_thick_line(
    img: &mut RgbaImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    r: u8,
    g: u8,
    b: u8,
    alpha: u8,
) {
    draw_line_alpha(img, x0, y0, x1, y1, r, g, b, alpha);
    draw_line_alpha(img, x0 + 1, y0, x1 + 1, y1, r, g, b, alpha);
    draw_line_alpha(img, x0, y0 + 1, x1, y1 + 1, r, g, b, alpha);
}

fn draw_circle_ring(
    img: &mut RgbaImage,
    cx: i32,
    cy: i32,
    radius: i32,
    r: u8,
    g: u8,
    b: u8,
    alpha: u8,
) {
    if radius <= 0 {
        blend_pixel(img, cx, cy, r, g, b, alpha);
        return;
    }
    let r_out2 = (radius + 1) * (radius + 1);
    let r_in2 = (radius - 1).max(0) * (radius - 1).max(0);
    for dy in -(radius + 1)..=(radius + 1) {
        let py = cy + dy;
        if py < 0 || py >= img.height as i32 {
            continue;
        }
        for dx in -(radius + 1)..=(radius + 1) {
            let d2 = dx * dx + dy * dy;
            if d2 <= r_out2 && d2 >= r_in2 {
                blend_pixel(img, cx + dx, py, r, g, b, alpha);
            }
        }
    }
}

fn draw_filled_disc(
    img: &mut RgbaImage,
    cx: i32,
    cy: i32,
    radius: i32,
    r: u8,
    g: u8,
    b: u8,
    alpha: u8,
) {
    let r2 = radius * radius;
    for dy in -radius..=radius {
        let py = cy + dy;
        if py < 0 || py >= img.height as i32 {
            continue;
        }
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                blend_pixel(img, cx + dx, py, r, g, b, alpha);
            }
        }
    }
}

/// Fill studio cyclorama backdrop gradient (dark studio slate or neutral silhouette paper).
fn draw_backdrop(img: &mut RgbaImage, mode: DisplayMode) {
    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2;
    let cy = (h * 44) / 100;

    if mode == DisplayMode::SilhouetteValue {
        // High-contrast light artist studio paper for silhouette value checking
        for y in 0..h {
            let t = (y * 255) / h.max(1);
            let r = (228 - (t * 22) / 255) as u8;
            let g = (232 - (t * 20) / 255) as u8;
            let b = (240 - (t * 16) / 255) as u8;
            let px = RgbaImage::pack(r, g, b, 255);
            let row_start = (y as usize) * (w as usize);
            img.pixels[row_start..row_start + (w as usize)].fill(px);
        }
        return;
    }

    let is_wire = mode == DisplayMode::WireSkeleton;
    for y in 0..h {
        let dy = y - cy;
        let dy2 = (dy as i64) * (dy as i64);
        let row_start = (y as usize) * (w as usize);
        let grad_t = (y * 255) / h.max(1);
        // Subtle horizon highlight band around y = 55%..68%
        let floor_dim = if y > (h * 62) / 100 {
            ((y - (h * 62) / 100) * 14) / ((h * 38) / 100).max(1)
        } else {
            0
        };
        for x in 0..w {
            let dx = x - cx;
            let d2 = (dx as i64) * (dx as i64) + dy2;
            // Radial soft studio spotlight glow behind figure
            let rad_max = ((w as i64) * (w as i64)) / 2;
            let glow = if d2 < rad_max {
                (((rad_max - d2) * 26) / rad_max) as i32
            } else {
                0
            };
            let (r, g, b) = if is_wire {
                (
                    (14 + glow / 2 - floor_dim / 2).clamp(10, 54) as u8,
                    (20 + (glow * 2) / 3 - floor_dim / 2).clamp(14, 68) as u8,
                    (32 + glow - floor_dim / 2).clamp(22, 88) as u8,
                )
            } else {
                (
                    (21 + glow - (grad_t * 4) / 255 - floor_dim).clamp(12, 68) as u8,
                    (26 + glow - (grad_t * 3) / 255 - floor_dim).clamp(15, 76) as u8,
                    (37 + (glow * 12) / 10 - (grad_t * 4) / 255 - floor_dim).clamp(22, 92) as u8,
                )
            };
            img.pixels[row_start + (x as usize)] = RgbaImage::pack(r, g, b, 255);
        }
    }
}

/// Draw perspective 3D studio floor grid (`y = 0`, `x, z ∈ [-5H, +5H]`).
fn draw_floor_grid(img: &mut RgbaImage, cam: &CameraBasis, mode: DisplayMode) {
    let half = 5;
    let step = Q12;
    let extent = half * step;

    for i in -half..=half {
        let coord = i * step;
        let is_axis = i == 0;

        // Line parallel to Z (constant X = coord)
        let (r, g, b, a) = if mode == DisplayMode::SilhouetteValue {
            if is_axis { (160, 166, 178, 120) } else { (185, 190, 200, 75) }
        } else if mode == DisplayMode::WireSkeleton {
            if is_axis { (56, 189, 248, 165) } else { (45, 72, 104, 115) }
        } else if is_axis {
            (92, 162, 210, 145)
        } else {
            (68, 82, 108, 92)
        };

        // Subdivide into 4 segments so lines near camera edge clip smoothly
        for seg in 0..4 {
            let z0 = -extent + (seg * 2 * extent) / 4;
            let z1 = -extent + ((seg + 1) * 2 * extent) / 4;
            if let (Some(p0), Some(p1)) = (
                cam.project(Vec3::new(coord, 0, z0)),
                cam.project(Vec3::new(coord, 0, z1)),
            ) {
                draw_line_alpha(img, p0.sx, p0.sy, p1.sx, p1.sy, r, g, b, a);
            }
        }

        // Line parallel to X (constant Z = coord)
        let (rx, gx, bx, ax) = if mode == DisplayMode::SilhouetteValue {
            if is_axis { (160, 166, 178, 120) } else { (185, 190, 200, 75) }
        } else if mode == DisplayMode::WireSkeleton {
            if is_axis { (245, 158, 11, 155) } else { (45, 72, 104, 115) }
        } else if is_axis {
            (196, 114, 118, 138)
        } else {
            (68, 82, 108, 92)
        };

        for seg in 0..4 {
            let x0 = -extent + (seg * 2 * extent) / 4;
            let x1 = -extent + ((seg + 1) * 2 * extent) / 4;
            if let (Some(p0), Some(p1)) = (
                cam.project(Vec3::new(x0, 0, coord)),
                cam.project(Vec3::new(x1, 0, coord)),
            ) {
                draw_line_alpha(img, p0.sx, p0.sy, p1.sx, p1.sy, rx, gx, bx, ax);
            }
        }
    }
}

/// Project a 3D world point onto the studio floor `y = 0` along the key light ray.
#[inline]
fn project_shadow_to_floor(p: Vec3, light_dir: Vec3) -> Vec3 {
    let ly = light_dir.y.max(820);
    let y_clamped = p.y.max(0);
    let dx = ((y_clamped as i64) * (light_dir.x as i64) / (ly as i64)) as i32;
    let dz = ((y_clamped as i64) * (light_dir.z as i64) / (ly as i64)) as i32;
    let max_off = 12 * Q12;
    Vec3::new(
        p.x - dx.clamp(-max_off, max_off),
        12,
        p.z - dz.clamp(-max_off, max_off),
    )
}

/// Rasterize a soft darkened 2D floor shadow capsule (uses a scratch stamp check via shadow mask).
fn stamp_shadow_capsule(
    mask: &mut [u8],
    w: i32,
    h: i32,
    pa: ProjectedPoint,
    pb: ProjectedPoint,
    ra_px: i32,
    rb_px: i32,
    strength: u8,
) {
    let max_r = ra_px.max(rb_px).max(2);
    let min_x = (pa.sx.min(pb.sx) - max_r).max(0);
    let max_x = (pa.sx.max(pb.sx) + max_r).min(w - 1);
    let min_y = (pa.sy.min(pb.sy) - max_r).max(0);
    let max_y = (pa.sy.max(pb.sy) + max_r).min(h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let abx = (pb.sx - pa.sx) as i64;
    let aby = (pb.sy - pa.sy) as i64;
    let ab_len2 = abx * abx + aby * aby;

    for py in min_y..=max_y {
        let apy = (py - pa.sy) as i64;
        let row = (py as usize) * (w as usize);
        for px in min_x..=max_x {
            let apx = (px - pa.sx) as i64;
            let t_q12 = if ab_len2 <= 1 {
                0i64
            } else {
                (((apx * abx + apy * aby) << 12) / ab_len2).clamp(0, 4096)
            };
            let cx = pa.sx + ((abx * t_q12) >> 12) as i32;
            let cy = pa.sy + ((aby * t_q12) >> 12) as i32;
            let r = (ra_px + (((rb_px - ra_px) as i64 * t_q12) >> 12) as i32).max(2);
            let dx = px - cx;
            // Foreshorten vertically slightly for natural perspective floor shadow ellipse
            let dy = (py - cy) * 2;
            let d2 = dx * dx + dy * dy;
            let r2 = r * r;
            if d2 <= r2 {
                // Soft feathered edge
                let falloff = ((r2 - d2) * (strength as i32)) / r2.max(1);
                let val = falloff.clamp(0, 220) as u8;
                let slot = &mut mask[row + (px as usize)];
                if val > *slot {
                    *slot = val;
                }
            }
        }
    }
}

/// Build the full list of sculpted 3D primitives for the articulated artist mannequin.
fn build_mannequin_primitives(pose: &EvaluatedPose, cam: &CameraBasis) -> Vec<Prim3D> {
    let p = &pose.pos;
    let r = &pose.rot;
    let mut list = Vec::with_capacity(42);

    let push_cap = |list: &mut Vec<Prim3D>, a: Vec3, b: Vec3, ra: i32, rb: i32, mat: MatKind| {
        let mid = a.lerp_q12(b, 2048);
        let depth = cam.world_to_cam(mid).z;
        list.push(Prim3D {
            kind: PrimKind::Capsule { a, b, ra, rb },
            mat,
            sort_depth: depth,
        });
    };
    let push_sph = |list: &mut Vec<Prim3D>, c: Vec3, rad: i32, mat: MatKind| {
        let depth = cam.world_to_cam(c).z;
        list.push(Prim3D {
            kind: PrimKind::Sphere { c, r: rad },
            mat,
            sort_depth: depth,
        });
    };

    // 1. Sculpted Pelvis Block (solid iliac crest + central core + hip bridge)
    let hip_l_top = p[J_PELVIS].add(r[J_PELVIS].mul_vec(Vec3::new(1520, 620, 40)));
    let hip_r_top = p[J_PELVIS].add(r[J_PELVIS].mul_vec(Vec3::new(-1520, 620, 40)));
    let crotch = p[J_PELVIS].add(r[J_PELVIS].mul_vec(Vec3::new(0, -1020, 40)));
    push_cap(&mut list, p[J_L_HIP], p[J_R_HIP], 1060, 1060, MatKind::TorsoAccent);
    push_cap(&mut list, hip_l_top, hip_r_top, 1040, 1040, MatKind::TorsoAccent);
    push_cap(&mut list, hip_l_top, p[J_L_HIP], 980, 1040, MatKind::TorsoAccent);
    push_cap(&mut list, hip_r_top, p[J_R_HIP], 980, 1040, MatKind::TorsoAccent);
    push_cap(&mut list, crotch, p[J_SPINE], 1120, 1260, MatKind::Clay);

    // 2. Sculpted Athletic V-Tapered Ribcage & Waist (smooth anatomical torso lobes, no protruding bulbs)
    let waist_l = p[J_SPINE].add(r[J_SPINE].mul_vec(Vec3::new(980, 420, 60)));
    let waist_r = p[J_SPINE].add(r[J_SPINE].mul_vec(Vec3::new(-980, 420, 60)));
    let pec_l = p[J_CHEST].add(r[J_CHEST].mul_vec(Vec3::new(1780, 260, 140)));
    let pec_r = p[J_CHEST].add(r[J_CHEST].mul_vec(Vec3::new(-1780, 260, 140)));
    let trap_l = p[J_CHEST].add(r[J_CHEST].mul_vec(Vec3::new(2650, 740, -20)));
    let trap_r = p[J_CHEST].add(r[J_CHEST].mul_vec(Vec3::new(-2650, 740, -20)));
    // Central abdominal-to-sternum column
    push_cap(&mut list, p[J_SPINE], p[J_CHEST], 1360, 1620, MatKind::Clay);
    // Left & right tapered ribcage/oblique lobes (creates classic DesignDoll V-taper!)
    push_cap(&mut list, waist_l, pec_l, 1060, 1340, MatKind::Clay);
    push_cap(&mut list, waist_r, pec_r, 1060, 1340, MatKind::Clay);
    // Upper pectoral / trapezius bridge connecting shoulders smoothly to neck
    push_cap(&mut list, pec_l, pec_r, 1220, 1220, MatKind::Clay);
    push_cap(&mut list, trap_l, trap_r, 840, 840, MatKind::TorsoAccent);

    // 3. Neck & Sculpted Loomis Artist Head (Cranium egg + fuller jaw + subtle facial plane nose)
    push_cap(&mut list, p[J_CHEST], p[J_NECK], 780, 660, MatKind::Clay);
    push_cap(&mut list, p[J_NECK], p[J_HEAD], 660, 700, MatKind::Clay);
    let cranium_c = p[J_HEAD].add(r[J_HEAD].mul_vec(Vec3::new(0, 380, -60)));
    let jaw_mid = p[J_HEAD].add(r[J_HEAD].mul_vec(Vec3::new(0, -1380, 420)));
    push_sph(&mut list, cranium_c, 1540, MatKind::HeadClay);
    push_cap(&mut list, cranium_c, jaw_mid, 1380, 860, MatKind::HeadClay);
    // Subtle sculpted brow-nose bridge sitting flush on face plane (clearly indicates gaze without poking out)
    let brow_c = p[J_HEAD].add(r[J_HEAD].mul_vec(Vec3::new(0, 140, 1180)));
    let nose_tip = p[J_HEAD].add(r[J_HEAD].mul_vec(Vec3::new(0, -240, 1420)));
    push_cap(&mut list, brow_c, nose_tip, 360, 260, MatKind::TorsoAccent);

    // 4. Sculpted Arms (Deltoid caps, fuller tapered biceps/forearms, bronze ball joints, mittens)
    push_sph(&mut list, p[J_L_SHOULDER], 960, MatKind::JointBronze);
    push_cap(&mut list, p[J_L_SHOULDER], p[J_L_ELBOW], 880, 660, MatKind::Clay);
    push_sph(&mut list, p[J_L_ELBOW], 650, MatKind::JointBronze);
    push_cap(&mut list, p[J_L_ELBOW], p[J_L_WRIST], 690, 470, MatKind::Clay);
    push_sph(&mut list, p[J_L_WRIST], 470, MatKind::JointBronze);
    push_cap(&mut list, p[J_L_WRIST], pose.l_hand_tip, 520, 360, MatKind::HeadClay);

    push_sph(&mut list, p[J_R_SHOULDER], 960, MatKind::JointBronze);
    push_cap(&mut list, p[J_R_SHOULDER], p[J_R_ELBOW], 880, 660, MatKind::Clay);
    push_sph(&mut list, p[J_R_ELBOW], 650, MatKind::JointBronze);
    push_cap(&mut list, p[J_R_ELBOW], p[J_R_WRIST], 690, 470, MatKind::Clay);
    push_sph(&mut list, p[J_R_WRIST], 470, MatKind::JointBronze);
    push_cap(&mut list, p[J_R_WRIST], pose.r_hand_tip, 520, 360, MatKind::HeadClay);

    // 5. Sculpted Legs (Solid hip sockets, athletic tapered thighs & calves, ankle balls, wedge feet)
    push_sph(&mut list, p[J_L_HIP], 1020, MatKind::JointBronze);
    push_cap(&mut list, p[J_L_HIP], p[J_L_KNEE], 1220, 820, MatKind::Clay);
    push_sph(&mut list, p[J_L_KNEE], 790, MatKind::JointBronze);
    push_cap(&mut list, p[J_L_KNEE], p[J_L_ANKLE], 890, 540, MatKind::Clay);
    push_sph(&mut list, p[J_L_ANKLE], 540, MatKind::JointBronze);
    push_cap(&mut list, p[J_L_ANKLE], pose.l_heel, 520, 500, MatKind::TorsoAccent);
    push_cap(&mut list, pose.l_heel, pose.l_toe, 540, 430, MatKind::TorsoAccent);

    push_sph(&mut list, p[J_R_HIP], 1020, MatKind::JointBronze);
    push_cap(&mut list, p[J_R_HIP], p[J_R_KNEE], 1220, 820, MatKind::Clay);
    push_sph(&mut list, p[J_R_KNEE], 790, MatKind::JointBronze);
    push_cap(&mut list, p[J_R_KNEE], p[J_R_ANKLE], 890, 540, MatKind::Clay);
    push_sph(&mut list, p[J_R_ANKLE], 540, MatKind::JointBronze);
    push_cap(&mut list, p[J_R_ANKLE], pose.r_heel, 520, 500, MatKind::TorsoAccent);
    push_cap(&mut list, pose.r_heel, pose.r_toe, 540, 430, MatKind::TorsoAccent);

    // Painter's back-to-front sort (largest camera Z first)
    list.sort_unstable_by(|a, b| b.sort_depth.cmp(&a.sort_depth));
    list
}

/// Rasterize a 3D sphere with analytic normal lighting & Z-buffer.
fn raster_sphere(
    img: &mut RgbaImage,
    zbuf: &mut [i32],
    cam: &CameraBasis,
    fl: &FrameLight,
    center: Vec3,
    world_r: i32,
    mat: MatKind,
    silhouette_only: bool,
) {
    let Some(pr) = cam.project(center) else {
        return;
    };
    let rad = pr.radius_px(world_r);
    let w = img.width as i32;
    let h = img.height as i32;
    let min_x = (pr.sx - rad).max(0);
    let max_x = (pr.sx + rad).min(w - 1);
    let min_y = (pr.sy - rad).max(0);
    let max_y = (pr.sy + rad).min(h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let r2 = rad * rad;
    let sil_px = RgbaImage::pack(22, 26, 35, 255);

    for py in min_y..=max_y {
        let dy = py - pr.sy;
        let dy2 = dy * dy;
        let row = (py as usize) * (w as usize);
        for px in min_x..=max_x {
            let dx = px - pr.sx;
            let d2 = dx * dx + dy2;
            if d2 > r2 {
                continue;
            }
            let nz_px = isqrt32((r2 - d2) as u32) as i32;
            let z_off = (((nz_px as i64) * (pr.depth as i64)) / cam.focal_px.max(1)) as i32;
            let z_surf = pr.depth - z_off;
            let idx = row + (px as usize);
            if z_surf >= zbuf[idx] {
                continue;
            }
            zbuf[idx] = z_surf;
            if silhouette_only {
                img.pixels[idx] = sil_px;
            } else {
                let nx = (dx << 12) / rad;
                let ny = (-dy << 12) / rad;
                let nv = (nz_px << 12) / rad;
                img.pixels[idx] = fl.shade(nx, ny, nv, mat);
            }
        }
    }
}

/// Rasterize a 3D tapered capsule with analytic per-pixel normal lighting & Z-buffer.
#[allow(clippy::too_many_arguments)]
fn raster_capsule(
    img: &mut RgbaImage,
    zbuf: &mut [i32],
    cam: &CameraBasis,
    fl: &FrameLight,
    a: Vec3,
    b: Vec3,
    ra_world: i32,
    rb_world: i32,
    mat: MatKind,
    silhouette_only: bool,
) {
    let (Some(pa), Some(pb)) = (cam.project(a), cam.project(b)) else {
        return;
    };
    let ra = pa.radius_px(ra_world);
    let rb = pb.radius_px(rb_world);
    let max_r = ra.max(rb);
    let w = img.width as i32;
    let h = img.height as i32;
    let min_x = (pa.sx.min(pb.sx) - max_r).max(0);
    let max_x = (pa.sx.max(pb.sx) + max_r).min(w - 1);
    let min_y = (pa.sy.min(pb.sy) - max_r).max(0);
    let max_y = (pa.sy.max(pb.sy) + max_r).min(h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let abx = (pb.sx - pa.sx) as i64;
    let aby = (pb.sy - pa.sy) as i64;
    let ab_len2 = abx * abx + aby * aby;
    let dz = (pb.depth - pa.depth) as i64;
    let dr = (rb - ra) as i64;
    let sil_px = RgbaImage::pack(22, 26, 35, 255);

    for py in min_y..=max_y {
        let apy = (py - pa.sy) as i64;
        let row = (py as usize) * (w as usize);
        for px in min_x..=max_x {
            let apx = (px - pa.sx) as i64;
            let t_q12 = if ab_len2 <= 1 {
                0i64
            } else {
                (((apx * abx + apy * aby) << 12) / ab_len2).clamp(0, 4096)
            };
            let cx = pa.sx + ((abx * t_q12) >> 12) as i32;
            let cy = pa.sy + ((aby * t_q12) >> 12) as i32;
            let r = (ra + ((dr * t_q12) >> 12) as i32).max(1);
            let dx = px - cx;
            let dy = py - cy;
            let d2 = dx * dx + dy * dy;
            let r2 = r * r;
            if d2 > r2 {
                continue;
            }
            let nz_px = isqrt32((r2 - d2) as u32) as i32;
            let z_axis = pa.depth + ((dz * t_q12) >> 12) as i32;
            let z_off = (((nz_px as i64) * (z_axis as i64)) / cam.focal_px.max(1)) as i32;
            let z_surf = z_axis - z_off;
            let idx = row + (px as usize);
            if z_surf >= zbuf[idx] {
                continue;
            }
            zbuf[idx] = z_surf;
            if silhouette_only {
                img.pixels[idx] = sil_px;
            } else {
                let nx = (dx << 12) / r;
                let ny = (-dy << 12) / r;
                let nv = (nz_px << 12) / r;
                img.pixels[idx] = fl.shade(nx, ny, nv, mat);
            }
        }
    }
}

/// Draw crisp wireframe skeleton mode (bones, torso trapezoid, head ring, extremities).
fn draw_wire_skeleton(img: &mut RgbaImage, pose: &EvaluatedPose, cam: &CameraBasis) {
    let p = &pose.pos;
    // Draw main structural bones
    for &(a, b) in &SKELETON_BONES {
        if let (Some(pa), Some(pb)) = (cam.project(p[a]), cam.project(p[b])) {
            draw_thick_line(img, pa.sx, pa.sy, pb.sx, pb.sy, 72, 214, 250, 235);
        }
    }
    // Torso ribcage diamond & pelvis box wireframe
    let wire_pairs = [
        (p[J_L_SHOULDER], p[J_R_SHOULDER]),
        (p[J_L_SHOULDER], p[J_SPINE]),
        (p[J_R_SHOULDER], p[J_SPINE]),
        (p[J_L_HIP], p[J_R_HIP]),
        (p[J_L_HIP], p[J_SPINE]),
        (p[J_R_HIP], p[J_SPINE]),
        (p[J_L_WRIST], pose.l_hand_tip),
        (p[J_R_WRIST], pose.r_hand_tip),
        (p[J_L_ANKLE], pose.l_toe),
        (p[J_L_ANKLE], pose.l_heel),
        (pose.l_heel, pose.l_toe),
        (p[J_R_ANKLE], pose.r_toe),
        (p[J_R_ANKLE], pose.r_heel),
        (pose.r_heel, pose.r_toe),
        (p[J_HEAD], pose.head_nose),
    ];
    for &(a, b) in &wire_pairs {
        if let (Some(pa), Some(pb)) = (cam.project(a), cam.project(b)) {
            draw_line_alpha(img, pa.sx, pa.sy, pb.sx, pb.sy, 148, 226, 255, 190);
        }
    }
    // Head sphere ring
    if let Some(ph) = cam.project(p[J_HEAD]) {
        let r = ph.radius_px(1520);
        draw_circle_ring(img, ph.sx, ph.sy, r, 245, 200, 95, 225);
        draw_circle_ring(img, ph.sx, ph.sy, (r * 2) / 3, 120, 190, 230, 120);
    }
}

/// Draw the 7.5-Head Anatomy Proportions overlay directly in the 3D viewport:
/// horizontal canon lines at `0H, 1H, 2H, 3H, 4H, 5H, 6H, 6.5H, 7.5H`, plumb line,
/// and Loomis shoulder/pelvis tilt lines!
fn draw_anatomy_proportions(img: &mut RgbaImage, pose: &EvaluatedPose, cam: &CameraBasis) {
    let w = img.width as i32;
    let h = img.height as i32;

    // Vertical gravity plumb line through world X=0, Z=0 from 0H to 7.8H
    if let (Some(bot), Some(top)) = (
        cam.project(Vec3::new(0, 0, 0)),
        cam.project(Vec3::new(0, (78 * Q12) / 10, 0)),
    ) {
        draw_line_alpha(img, bot.sx, bot.sy, top.sx, top.sy, 250, 204, 21, 130);
    }

    // 7.5-Head canon horizontal markers (height in tenths of a head)
    const HEAD_TENTHS: [(i32, bool); 9] = [
        (0, true),   // 0.0H Ground
        (10, false), // 1.0H Shin
        (20, true),  // 2.0H Knee
        (30, false), // 3.0H Thigh
        (40, true),  // 4.0H Pelvis
        (50, false), // 5.0H Waist
        (60, true),  // 6.0H Chest
        (65, true),  // 6.5H Chin
        (75, true),  // 7.5H Crown
    ];

    for &(tenths, major) in &HEAD_TENTHS {
        let wy = (tenths * Q12) / 10;
        if let Some(pr) = cam.project(Vec3::new(0, wy, 0)) {
            if pr.sy < 6 || pr.sy >= h - 6 {
                continue;
            }
            let (r, g, b, a) = if major {
                (56, 216, 245, 135)
            } else {
                (140, 178, 212, 85)
            };
            // Dashed studio canon line across viewport
            let mut x = 52;
            while x < w - 10 {
                let seg_end = (x + if major { 10 } else { 5 }).min(w - 10);
                draw_line_alpha(img, x, pr.sy, seg_end, pr.sy, r, g, b, a);
                x += if major { 14 } else { 11 };
            }
            // Left ruler tick mark
            draw_line_alpha(img, 8, pr.sy, 46, pr.sy, r, g, b, 200);
        }
    }

    // Highlight Shoulder & Pelvis contrapposto tilt axes on the mannequin
    let p = &pose.pos;
    if let (Some(ls), Some(rs)) = (cam.project(p[J_L_SHOULDER]), cam.project(p[J_R_SHOULDER])) {
        draw_thick_line(img, ls.sx, ls.sy, rs.sx, rs.sy, 250, 204, 21, 210);
    }
    if let (Some(lh), Some(rh)) = (cam.project(p[J_L_HIP]), cam.project(p[J_R_HIP])) {
        draw_thick_line(img, lh.sx, lh.sy, rh.sx, rh.sy, 244, 114, 182, 210);
    }
    // Loomis cranial centerline & brow cross
    let head_r = pose.rot[J_HEAD];
    let brow_l = p[J_HEAD].add(head_r.mul_vec(Vec3::new(1150, 120, 1220)));
    let brow_r = p[J_HEAD].add(head_r.mul_vec(Vec3::new(-1150, 120, 1220)));
    if let (Some(bl), Some(br)) = (cam.project(brow_l), cam.project(brow_r)) {
        draw_line_alpha(img, bl.sx, bl.sy, br.sx, br.sy, 56, 216, 245, 220);
    }
    if let (Some(hc), Some(ch)) = (cam.project(pose.head_crown), cam.project(pose.head_chin)) {
        draw_line_alpha(img, hc.sx, hc.sy, ch.sx, ch.sy, 56, 216, 245, 200);
    }
}

/// Draw a sleek key-light directional compass indicator in the top-right corner of the 3D stage.
fn draw_light_gizmo(img: &mut RgbaImage, light: LightState, cam: &CameraBasis, mode: DisplayMode) {
    let cx = img.width as i32 - 34;
    let cy = 34;
    if cx < 24 || cy >= img.height as i32 - 24 {
        return;
    }
    let lw = light.direction_world();
    let lc = cam.dir_to_cam(lw);
    let r = 18;
    let (ring_r, ring_g, ring_b) = if mode == DisplayMode::SilhouetteValue {
        (90, 98, 114)
    } else {
        (110, 128, 158)
    };
    draw_circle_ring(img, cx, cy, r, ring_r, ring_g, ring_b, 145);

    let lx = cx + ((lc.x * (r - 3)) >> 12);
    let ly = cy - ((lc.y * (r - 3)) >> 12);
    draw_line_alpha(img, cx, cy, lx, ly, 250, 204, 21, 210);
    let sun_alpha = if lc.z < 0 { 250 } else { 150 };
    draw_filled_disc(img, lx, ly, 4, 253, 224, 71, sun_alpha);
    draw_circle_ring(img, lx, ly, 5, 245, 158, 11, 210);
}

/// Draw clickable 2D joint handles + selected joint 3D XYZ axis gizmo.
fn draw_joint_handles(
    img: &mut RgbaImage,
    pose: &EvaluatedPose,
    cam: &CameraBasis,
    joints_2d: &[Joint2D; JOINT_COUNT],
    selected: usize,
) {
    for (idx, j) in joints_2d.iter().enumerate() {
        if !j.visible {
            continue;
        }
        if idx == selected {
            continue;
        }
        // Subtle crisp studio pin handle
        draw_filled_disc(img, j.sx, j.sy, 3, 24, 34, 48, 210);
        draw_circle_ring(img, j.sx, j.sy, 4, 96, 205, 245, 200);
    }

    // Draw selected joint prominently on top with its local 3D XYZ axis triad
    let sel = selected.min(JOINT_COUNT - 1);
    let sj = joints_2d[sel];
    if sj.visible {
        let origin = pose.pos[sel];
        let rot = pose.rot[sel];
        let axis_len = 2200; // ~0.54 H triad length
        let ax_x = origin.add(rot.mul_vec(Vec3::new(axis_len, 0, 0)));
        let ax_y = origin.add(rot.mul_vec(Vec3::new(0, axis_len, 0)));
        let ax_z = origin.add(rot.mul_vec(Vec3::new(0, 0, axis_len)));

        if let Some(p0) = cam.project(origin) {
            if let Some(px) = cam.project(ax_x) {
                draw_thick_line(img, p0.sx, p0.sy, px.sx, px.sy, 248, 113, 113, 240);
            }
            if let Some(py) = cam.project(ax_y) {
                draw_thick_line(img, p0.sx, p0.sy, py.sx, py.sy, 74, 222, 128, 240);
            }
            if let Some(pz) = cam.project(ax_z) {
                draw_thick_line(img, p0.sx, p0.sy, pz.sx, pz.sy, 96, 165, 250, 240);
            }
        }

        draw_filled_disc(img, sj.sx, sj.sy, 5, 250, 204, 21, 245);
        draw_circle_ring(img, sj.sx, sj.sy, 8, 253, 224, 71, 240);
        draw_circle_ring(img, sj.sx, sj.sy, 9, 24, 30, 42, 190);
    }
}

/// Render the full 3D artist studio stage into `img` and return all 18 projected joint positions.
pub fn render_stage(
    img: &mut RgbaImage,
    zbuf: &mut Vec<i32>,
    pose: &EvaluatedPose,
    cam: &CameraBasis,
    light: LightState,
    opts: RenderOptions,
) -> [Joint2D; JOINT_COUNT] {
    let w = img.width as usize;
    let h = img.height as usize;
    let total = w * h;
    if zbuf.len() != total {
        zbuf.resize(total, i32::MAX);
    } else {
        zbuf.fill(i32::MAX);
    }

    // 1. Studio backdrop
    draw_backdrop(img, opts.mode);

    // 2. Perspective floor grid (optional)
    if opts.grid_visible {
        draw_floor_grid(img, cam, opts.mode);
    }

    // 3. Directional ground contact shadow on y = 0 (skip only in WireSkeleton)
    if opts.mode != DisplayMode::WireSkeleton {
        let lw = light.direction_world();
        let mut smask = alloc::vec![0u8; total];
        let shadow_bones: [(Vec3, Vec3, i32, i32); 12] = [
            (pose.pos[J_PELVIS], pose.pos[J_CHEST], 1300, 1500),
            (pose.pos[J_CHEST], pose.pos[J_HEAD], 1100, 1400),
            (pose.pos[J_L_SHOULDER], pose.pos[J_L_ELBOW], 780, 620),
            (pose.pos[J_L_ELBOW], pose.pos[J_L_WRIST], 620, 460),
            (pose.pos[J_R_SHOULDER], pose.pos[J_R_ELBOW], 780, 620),
            (pose.pos[J_R_ELBOW], pose.pos[J_R_WRIST], 620, 460),
            (pose.pos[J_L_HIP], pose.pos[J_L_KNEE], 1020, 760),
            (pose.pos[J_L_KNEE], pose.pos[J_L_ANKLE], 760, 520),
            (pose.pos[J_R_HIP], pose.pos[J_R_KNEE], 1020, 760),
            (pose.pos[J_R_KNEE], pose.pos[J_R_ANKLE], 760, 520),
            (pose.l_heel, pose.l_toe, 620, 540),
            (pose.r_heel, pose.r_toe, 620, 540),
        ];
        let sh_strength: u8 = if opts.mode == DisplayMode::SilhouetteValue { 52 } else { 112 };
        for &(a, b, ra, rb) in &shadow_bones {
            let sa = project_shadow_to_floor(a, lw);
            let sb = project_shadow_to_floor(b, lw);
            if let (Some(pa), Some(pb)) = (cam.project(sa), cam.project(sb)) {
                let pra = pa.radius_px(ra);
                let prb = pb.radius_px(rb);
                stamp_shadow_capsule(&mut smask, w as i32, h as i32, pa, pb, pra, prb, sh_strength);
            }
        }
        // Subtle contact AO directly under feet when near floor
        for &(heel, toe) in &[(pose.l_heel, pose.l_toe), (pose.r_heel, pose.r_toe)] {
            if heel.y.min(toe.y) < 1200 {
                let fa = Vec3::new(heel.x, 12, heel.z);
                let fb = Vec3::new(toe.x, 12, toe.z);
                if let (Some(pa), Some(pb)) = (cam.project(fa), cam.project(fb)) {
                    stamp_shadow_capsule(
                        &mut smask,
                        w as i32,
                        h as i32,
                        pa,
                        pb,
                        pa.radius_px(720),
                        pb.radius_px(640),
                        if opts.mode == DisplayMode::SilhouetteValue { 75 } else { 155 },
                    );
                }
            }
        }
        let (sr, sg, sb) = if opts.mode == DisplayMode::SilhouetteValue {
            (95u8, 102u8, 118u8)
        } else {
            (6u8, 9u8, 16u8)
        };
        for i in 0..total {
            let a = smask[i];
            if a > 0 {
                let (dr, dg, db, _) = RgbaImage::unpack(img.pixels[i]);
                let aa = a as u32;
                let inv = 255 - aa;
                let nr = ((sr as u32 * aa + dr as u32 * inv + 127) / 255) as u8;
                let ng = ((sg as u32 * aa + dg as u32 * inv + 127) / 255) as u8;
                let nb = ((sb as u32 * aa + db as u32 * inv + 127) / 255) as u8;
                img.pixels[i] = RgbaImage::pack(nr, ng, nb, 255);
            }
        }
    }

    // 4. Mannequin body rendering according to DisplayMode
    match opts.mode {
        DisplayMode::WireSkeleton => {
            draw_wire_skeleton(img, pose, cam);
        }
        DisplayMode::ShadedClay | DisplayMode::SilhouetteValue | DisplayMode::AnatomyProportions => {
            let fl = FrameLight::from_world(light, cam);
            let sil = opts.mode == DisplayMode::SilhouetteValue;
            let prims = build_mannequin_primitives(pose, cam);
            for prim in prims {
                match prim.kind {
                    PrimKind::Capsule { a, b, ra, rb } => {
                        raster_capsule(img, zbuf, cam, &fl, a, b, ra, rb, prim.mat, sil);
                    }
                    PrimKind::Sphere { c, r } => {
                        raster_sphere(img, zbuf, cam, &fl, c, r, prim.mat, sil);
                    }
                }
            }
            if opts.mode == DisplayMode::AnatomyProportions {
                draw_anatomy_proportions(img, pose, cam);
            }
        }
    }

    // 5. Key light compass gizmo
    draw_light_gizmo(img, light, cam, opts.mode);

    // 6. Project all 18 joints to 2D viewport coordinates
    let mut joints_2d = [Joint2D::default(); JOINT_COUNT];
    for (i, &wp) in pose.pos.iter().enumerate() {
        if let Some(pr) = cam.project(wp) {
            let vis = pr.sx >= -12
                && pr.sy >= -12
                && pr.sx <= (w as i32) + 12
                && pr.sy <= (h as i32) + 12;
            joints_2d[i] = Joint2D {
                sx: pr.sx,
                sy: pr.sy,
                depth: pr.depth,
                visible: vis,
            };
        }
    }

    // 7. Interactive joint handles overlay (always visible in WireSkeleton, optional in Clay/Anatomy)
    let draw_handles = opts.show_handles || opts.mode == DisplayMode::WireSkeleton;
    if draw_handles && opts.mode != DisplayMode::SilhouetteValue {
        draw_joint_handles(img, pose, cam, &joints_2d, opts.selected_joint);
    }

    // Suppress unused warning on JOINT_SPECS if only used in skeleton/export
    let _ = JOINT_SPECS[0].ball_r;

    joints_2d
}
