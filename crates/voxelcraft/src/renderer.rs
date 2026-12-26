//! VoxelCraft — Pure-integer Q10 3D isometric/orbit voxel renderer, exact picking buffer,
//! per-vertex ambient occlusion, directional sun lighting, ground grid, and Y-slice guide.
#![deny(clippy::float_arithmetic)]

use alloc::{vec, vec::Vec};
use studio_io::RgbaImage;

use crate::model::{
    EMISSIVE_CYAN_IDX, EMISSIVE_GOLD_IDX, EMISSIVE_VIOLET_IDX, Face, GRID_DIM, PALETTE_LEN, Pitch,
    Swatch, VoxelGrid, Zoom,
};

/// Fixed-point Q10 scale (`1.0 == 1024`).
const Q10: i32 = 1024;

/// 8 Orbit Yaw Angles in 45° steps (`0°, 45°, 90°, 135°, 180°, 225°, 270°, 315°`).
const COS_YAW: [i32; 8] = [1024, 724, 0, -724, -1024, -724, 0, 724];
const SIN_YAW: [i32; 8] = [0, 724, 1024, 724, 0, -724, -1024, -724];

/// Picking buffer flag bits.
pub const PICK_VOXEL_FLAG: u32 = 1 << 31;
pub const PICK_SLICE_FLAG: u32 = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickHit {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub face: Face,
    pub is_voxel: bool,
}

impl PickHit {
    #[inline]
    pub const fn pack(x: i32, y: i32, z: i32, face: Face, is_voxel: bool) -> u32 {
        let flag = if is_voxel {
            PICK_VOXEL_FLAG
        } else {
            PICK_SLICE_FLAG
        };
        flag | ((x as u32) & 0xF)
            | (((y as u32) & 0xF) << 4)
            | (((z as u32) & 0xF) << 8)
            | (((face as u32) & 0x7) << 12)
    }

    #[inline]
    pub const fn unpack(raw: u32) -> Option<Self> {
        let is_voxel = (raw & PICK_VOXEL_FLAG) != 0;
        let is_slice = (raw & PICK_SLICE_FLAG) != 0;
        if !is_voxel && !is_slice {
            return None;
        }
        let x = (raw & 0xF) as i32;
        let y = ((raw >> 4) & 0xF) as i32;
        let z = ((raw >> 8) & 0xF) as i32;
        let Some(face) = Face::from_u8(((raw >> 12) & 0x7) as u8) else {
            return None;
        };
        Some(Self {
            x,
            y,
            z,
            face,
            is_voxel,
        })
    }

    /// Compute the target voxel coordinate for `Attach`: adjacent cell for a solid voxel hit,
    /// or the slice cell itself for a floor/slice grid hit.
    #[inline]
    pub const fn attach_target(self) -> (i32, i32, i32) {
        if self.is_voxel {
            let (nx, ny, nz) = self.face.normal();
            (self.x + nx, self.y + ny, self.z + nz)
        } else {
            (self.x, self.y, self.z)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderOptions {
    pub yaw_idx: u8, // 0..8
    pub pitch: Pitch,
    pub zoom: Zoom,
    pub y_slice: u8, // 0..16
    pub show_grid: bool,
    pub show_slice_guide: bool,
    pub ao_shading: bool,
    pub draw_gizmo: bool,
    pub box_anchor: Option<(i32, i32, i32)>,
}

/// Pure-integer orthographic Q10 camera basis for `16×16×16` voxel projection.
#[derive(Debug, Clone, Copy)]
pub struct CameraProj {
    pub cos_y: i32,
    pub sin_y: i32,
    pub cos_p: i32,
    pub sin_p: i32,
    pub scale: i32,
    pub cx: i32,
    pub cy: i32,
    pub pivot_y: i32,
}

impl CameraProj {
    pub const fn new(
        width: i32,
        height: i32,
        yaw_idx: u8,
        pitch: Pitch,
        scale: i32,
    ) -> Self {
        let yi = (yaw_idx & 7) as usize;
        let cos_y = COS_YAW[yi];
        let sin_y = SIN_YAW[yi];
        let (sin_p, cos_p) = match pitch {
            Pitch::Low => (316, 974),
            Pitch::Iso => (591, 836),
            Pitch::TopDown => (912, 465),
        };
        Self {
            cos_y,
            sin_y,
            cos_p,
            sin_p,
            scale,
            cx: width / 2,
            cy: height / 2 + 8,
            pivot_y: 7,
        }
    }

    /// Project an integer grid corner `(vx, vy, vz)` in `0..=16` to screen `(sx, sy)`.
    #[inline]
    pub const fn project_corner(&self, vx: i32, vy: i32, vz: i32) -> (i32, i32) {
        let rx = vx - 8;
        let ry = vy - self.pivot_y;
        let rz = vz - 8;
        let u = rx * self.cos_y - rz * self.sin_y;
        let horiz = rx * self.sin_y + rz * self.cos_y;
        let v = ry * self.cos_p - ((horiz * self.sin_p) >> 10);
        let sx = self.cx + ((u * self.scale + (Q10 >> 1)) >> 10);
        let sy = self.cy - ((v * self.scale + (Q10 >> 1)) >> 10);
        (sx, sy)
    }

    /// Compute the 4 projected screen corners of a given voxel face `(x, y, z, face)`.
    pub const fn face_quad(&self, x: i32, y: i32, z: i32, face: Face) -> [(i32, i32); 4] {
        let c = face_corners(x, y, z, face);
        [
            self.project_corner(c[0].0, c[0].1, c[0].2),
            self.project_corner(c[1].0, c[1].1, c[1].2),
            self.project_corner(c[2].0, c[2].1, c[2].2),
            self.project_corner(c[3].0, c[3].1, c[3].2),
        ]
    }
}

/// Exact 4 integer world corners `(vx, vy, vz)` of a voxel's face in consistent perimeter order.
#[inline]
pub const fn face_corners(x: i32, y: i32, z: i32, face: Face) -> [(i32, i32, i32); 4] {
    match face {
        Face::PosX => [
            (x + 1, y, z),
            (x + 1, y + 1, z),
            (x + 1, y + 1, z + 1),
            (x + 1, y, z + 1),
        ],
        Face::NegX => [
            (x, y, z),
            (x, y, z + 1),
            (x, y + 1, z + 1),
            (x, y + 1, z),
        ],
        Face::PosY => [
            (x, y + 1, z),
            (x, y + 1, z + 1),
            (x + 1, y + 1, z + 1),
            (x + 1, y + 1, z),
        ],
        Face::NegY => [
            (x, y, z),
            (x + 1, y, z),
            (x + 1, y, z + 1),
            (x, y, z + 1),
        ],
        Face::PosZ => [
            (x, y, z + 1),
            (x + 1, y, z + 1),
            (x + 1, y + 1, z + 1),
            (x, y + 1, z + 1),
        ],
        Face::NegZ => [
            (x, y, z),
            (x, y + 1, z),
            (x + 1, y + 1, z),
            (x + 1, y, z),
        ],
    }
}

/// Output framebuffer + exact per-pixel picking buffer (both heap-backed).
pub struct RenderBuffers {
    pub image: RgbaImage,
    pub pick: Vec<u32>,
}

impl RenderBuffers {
    pub fn new(width: u32, height: u32) -> Self {
        let img = RgbaImage::new(width, height, RgbaImage::pack(14, 19, 29, 255))
            .expect("valid viewport dimensions");
        let n = (width as usize) * (height as usize);
        Self {
            image: img,
            pick: vec![0u32; n],
        }
    }

    #[inline]
    pub fn pick_at(&self, px: i32, py: i32) -> Option<PickHit> {
        if px < 0 || py < 0 || px >= self.image.width as i32 || py >= self.image.height as i32 {
            return None;
        }
        let raw = self.pick[(py as usize) * (self.image.width as usize) + (px as usize)];
        PickHit::unpack(raw)
    }
}

#[inline]
fn clamp_u8(v: i32) -> u8 {
    if v <= 0 {
        0
    } else if v >= 255 {
        255
    } else {
        v as u8
    }
}

/// Draw a rich studio vertical+radial dark-glass backdrop into `img` (pure integer).
fn fill_studio_backdrop(img: &mut RgbaImage) {
    let w = img.width as i32;
    let h = img.height as i32;
    let cx = w / 2;
    let cy = h / 2;
    let max_r2 = ((cx * cx + cy * cy) >> 4).max(1);
    let h_denom = (h - 1).max(1);

    for y in 0..h {
        let dy = y - cy;
        let dy2 = dy * dy;
        let row_off = (y as usize) * (img.width as usize);
        // Subtle vertical gradient from slate-blue top to deep charcoal bottom
        let base_r = 16 + ((h - y) * 6) / h_denom;
        let base_g = 22 + ((h - y) * 9) / h_denom;
        let base_b = 34 + ((h - y) * 14) / h_denom;

        for x in 0..w {
            let dx = x - cx;
            let r2 = (dx * dx + dy2) >> 4;
            let glow = if r2 < max_r2 {
                ((max_r2 - r2) * 16) / max_r2
            } else {
                0
            };
            let r = clamp_u8(base_r + (glow >> 1));
            let g = clamp_u8(base_g + ((glow * 3) >> 2));
            let b = clamp_u8(base_b + glow);
            img.pixels[row_off + (x as usize)] = RgbaImage::pack(r, g, b, 255);
        }
    }
}

/// Blend an alpha color over a pixel inside `img`.
#[inline]
fn blend_px(img: &mut RgbaImage, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 || a == 0 {
        return;
    }
    let idx = (y as usize) * (img.width as usize) + (x as usize);
    if a == 255 {
        img.pixels[idx] = RgbaImage::pack(r, g, b, 255);
        return;
    }
    let (dr, dg, db, _) = RgbaImage::unpack(img.pixels[idx]);
    let sa = a as u32;
    let inv = 255 - sa;
    let nr = ((r as u32 * sa + dr as u32 * inv + 127) / 255) as u8;
    let ng = ((g as u32 * sa + dg as u32 * inv + 127) / 255) as u8;
    let nb = ((b as u32 * sa + db as u32 * inv + 127) / 255) as u8;
    img.pixels[idx] = RgbaImage::pack(nr, ng, nb, 255);
}

/// Pure-integer Bresenham 2D line inside `img` with alpha blending.
fn draw_line(
    img: &mut RgbaImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut steps = 0;
    let max_steps = dx - dy + 2;
    while steps <= max_steps {
        blend_px(img, x0, y0, r, g, b, a);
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
        steps += 1;
    }
}

#[inline]
const fn edge_fn(a: (i32, i32), b: (i32, i32), c: (i32, i32)) -> i32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

#[inline]
const fn is_top_left(u: (i32, i32), v: (i32, i32)) -> bool {
    (v.1 == u.1 && v.0 > u.0) || (v.1 < u.1)
}

/// Rasterize one triangle into `pick` ONLY (used for empty Y-slice / ground floor picking).
fn raster_pick_tri(
    pick: &mut [u32],
    w: i32,
    h: i32,
    a: (i32, i32),
    mut b: (i32, i32),
    mut c: (i32, i32),
    pick_val: u32,
) {
    let mut area = edge_fn(a, b, c);
    if area == 0 {
        return;
    }
    if area < 0 {
        core::mem::swap(&mut b, &mut c);
        area = -area;
    }
    let _ = area;
    let min_x = a.0.min(b.0).min(c.0).max(0);
    let max_x = a.0.max(b.0).max(c.0).min(w - 1);
    let min_y = a.1.min(b.1).min(c.1).max(0);
    let max_y = a.1.max(b.1).max(c.1).min(h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let bias0 = if is_top_left(b, c) { 0 } else { -1 };
    let bias1 = if is_top_left(c, a) { 0 } else { -1 };
    let bias2 = if is_top_left(a, b) { 0 } else { -1 };

    let wu = w as usize;
    for py in min_y..=max_y {
        let row = (py as usize) * wu;
        for px in min_x..=max_x {
            let p = (px, py);
            if edge_fn(b, c, p) + bias0 >= 0
                && edge_fn(c, a, p) + bias1 >= 0
                && edge_fn(a, b, p) + bias2 >= 0
            {
                pick[row + (px as usize)] = pick_val;
            }
        }
    }
}

/// Rasterize one shaded triangle with per-vertex interpolated integer AO + pick value.
#[allow(clippy::too_many_arguments)]
fn raster_shaded_tri(
    img: &mut RgbaImage,
    pick: &mut [u32],
    a: (i32, i32),
    mut b: (i32, i32),
    mut c: (i32, i32),
    ao_a: i32,
    mut ao_b: i32,
    mut ao_c: i32,
    base_r: i32,
    base_g: i32,
    base_b: i32,
    pick_val: u32,
) {
    let mut area = edge_fn(a, b, c);
    if area == 0 {
        return;
    }
    if area < 0 {
        core::mem::swap(&mut b, &mut c);
        core::mem::swap(&mut ao_b, &mut ao_c);
        area = -area;
    }
    let w = img.width as i32;
    let h = img.height as i32;
    let min_x = a.0.min(b.0).min(c.0).max(0);
    let max_x = a.0.max(b.0).max(c.0).min(w - 1);
    let min_y = a.1.min(b.1).min(c.1).max(0);
    let max_y = a.1.max(b.1).max(c.1).min(h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let bias0 = if is_top_left(b, c) { 0 } else { -1 };
    let bias1 = if is_top_left(c, a) { 0 } else { -1 };
    let bias2 = if is_top_left(a, b) { 0 } else { -1 };
    let uniform_ao = ao_a == ao_b && ao_b == ao_c;
    let uniform_px = if uniform_ao {
        let r = clamp_u8((base_r * ao_a) >> 8);
        let g = clamp_u8((base_g * ao_a) >> 8);
        let bl = clamp_u8((base_b * ao_a) >> 8);
        RgbaImage::pack(r, g, bl, 255)
    } else {
        0
    };

    let wu = img.width as usize;
    let has_pick = pick.len() == img.pixels.len();
    for py in min_y..=max_y {
        let row = (py as usize) * wu;
        for px in min_x..=max_x {
            let p = (px, py);
            let w0 = edge_fn(b, c, p);
            if w0 + bias0 < 0 {
                continue;
            }
            let w1 = edge_fn(c, a, p);
            if w1 + bias1 < 0 {
                continue;
            }
            let w2 = edge_fn(a, b, p);
            if w2 + bias2 < 0 {
                continue;
            }
            let idx = row + (px as usize);
            let col = if uniform_ao {
                uniform_px
            } else {
                let ao = (w0 * ao_a + w1 * ao_b + w2 * ao_c) / area;
                let r = clamp_u8((base_r * ao) >> 8);
                let g = clamp_u8((base_g * ao) >> 8);
                let bl = clamp_u8((base_b * ao) >> 8);
                RgbaImage::pack(r, g, bl, 255)
            };
            img.pixels[idx] = col;
            if has_pick {
                pick[idx] = pick_val;
            }
        }
    }
}

/// Compute per-vertex integer Ambient Occlusion weights (`148..=256`) for the 4 corners
/// of a visible voxel face `(x, y, z, face)`.
fn face_vertex_ao(grid: &VoxelGrid, x: i32, y: i32, z: i32, face: Face) -> [i32; 4] {
    let (nx, ny, nz) = face.normal();
    let ox = x + nx;
    let oy = y + ny;
    let oz = z + nz;

    // Two tangent basis axes (u_axis, v_axis) and the corner signs (su, sv) matching `face_corners`
    let (u_ax, v_ax, signs): ((i32, i32, i32), (i32, i32, i32), [(i32, i32); 4]) = match face {
        Face::PosX => (
            (0, 1, 0),
            (0, 0, 1),
            [(-1, -1), (1, -1), (1, 1), (-1, 1)],
        ),
        Face::NegX => (
            (0, 0, 1),
            (0, 1, 0),
            [(-1, -1), (1, -1), (1, 1), (-1, 1)],
        ),
        Face::PosY => (
            (1, 0, 0),
            (0, 0, 1),
            [(-1, -1), (-1, 1), (1, 1), (1, -1)],
        ),
        Face::NegY => (
            (1, 0, 0),
            (0, 0, 1),
            [(-1, -1), (1, -1), (1, 1), (-1, 1)],
        ),
        Face::PosZ => (
            (1, 0, 0),
            (0, 1, 0),
            [(-1, -1), (1, -1), (1, 1), (-1, 1)],
        ),
        Face::NegZ => (
            (1, 0, 0),
            (0, 1, 0),
            [(-1, -1), (-1, 1), (1, 1), (1, -1)],
        ),
    };

    let mut out = [256i32; 4];
    for i in 0..4 {
        let (su, sv) = signs[i];
        let s1 = grid.is_solid(ox + u_ax.0 * su, oy + u_ax.1 * su, oz + u_ax.2 * su);
        let s2 = grid.is_solid(ox + v_ax.0 * sv, oy + v_ax.1 * sv, oz + v_ax.2 * sv);
        let cr = grid.is_solid(
            ox + u_ax.0 * su + v_ax.0 * sv,
            oy + u_ax.1 * su + v_ax.1 * sv,
            oz + u_ax.2 * su + v_ax.2 * sv,
        );
        let occ = if s1 && s2 {
            3
        } else {
            (s1 as i32) + (s2 as i32) + (cr as i32)
        };
        out[i] = match occ {
            0 => 256,
            1 => 222,
            2 => 186,
            _ => 150,
        };
    }
    out
}

/// Directional sun + sky hemisphere shading in Q8 (`256 = 1.0`).
#[inline]
fn shade_face_rgb(sw: Swatch, color_idx: u8, face: Face, ao_shading: bool) -> (i32, i32, i32) {
    let (mr, mg, mb) = if ao_shading {
        match face {
            Face::PosY => (274, 270, 258), // Warm overhead sunlight
            Face::PosX => (236, 232, 230), // Bright key-lit side
            Face::PosZ => (194, 202, 218), // Cool sky-bounce side
            Face::NegX => (166, 174, 194), // Shadowed flank
            Face::NegZ => (148, 156, 178), // Deep shadow
            Face::NegY => (124, 132, 152), // Underside
        }
    } else {
        match face {
            Face::PosY => (256, 256, 256),
            Face::PosX | Face::NegX => (236, 236, 236),
            Face::PosZ | Face::NegZ => (216, 216, 216),
            Face::NegY => (196, 196, 196),
        }
    };

    // Emissive luminosity lift for Glow Gold, Sky Cyan & Arcane Violet accents
    let (mr, mg, mb) = if color_idx == EMISSIVE_GOLD_IDX {
        (mr.max(264), mg.max(256), mb.max(230))
    } else if color_idx == EMISSIVE_CYAN_IDX && ao_shading {
        (mr.max(204), mg.max(232), mb.max(252))
    } else if color_idx == EMISSIVE_VIOLET_IDX && ao_shading {
        (mr.max(220), mg.max(210), mb.max(250))
    } else {
        (mr, mg, mb)
    };

    (
        ((sw.r as i32) * mr) >> 8,
        ((sw.g as i32) * mg) >> 8,
        ((sw.b as i32) * mb) >> 8,
    )
}

/// Draw crisp projected `16×16` ground grid at `y = 0` with colored X/Z origin axes.
fn draw_ground_grid(img: &mut RgbaImage, proj: &CameraProj) {
    // Subtle dark translucent floor plate fill under the 16x16 footprint
    let c0 = proj.project_corner(0, 0, 0);
    let c1 = proj.project_corner(16, 0, 0);
    let c2 = proj.project_corner(16, 0, 16);
    let c3 = proj.project_corner(0, 0, 16);
    let mut no_pick = [];
    raster_shaded_tri(img, &mut no_pick, c0, c1, c2, 256, 256, 256, 22, 29, 44, 0);
    raster_shaded_tri(img, &mut no_pick, c0, c2, c3, 256, 256, 256, 22, 29, 44, 0);

    for i in 0..=GRID_DIM as i32 {
        let major = i % 4 == 0;
        let alpha = if major { 92 } else { 42 };
        let (r, g, b) = if major { (86, 114, 152) } else { (62, 82, 112) };
        let p0 = proj.project_corner(i, 0, 0);
        let p1 = proj.project_corner(i, 0, 16);
        draw_line(img, p0.0, p0.1, p1.0, p1.1, r, g, b, alpha);

        let q0 = proj.project_corner(0, 0, i);
        let q1 = proj.project_corner(16, 0, i);
        draw_line(img, q0.0, q0.1, q1.0, q1.1, r, g, b, alpha);
    }

    // Highlight X axis (coral red) and Z axis (sky blue) along origin edges
    let o = proj.project_corner(0, 0, 0);
    let x_end = proj.project_corner(16, 0, 0);
    let z_end = proj.project_corner(0, 0, 16);
    draw_line(img, o.0, o.1, x_end.0, x_end.1, 239, 68, 68, 185);
    draw_line(img, o.0, o.1, z_end.0, z_end.1, 56, 189, 248, 185);
}

/// Draw crisp cyan wireframe boundary + subtle guide ticks for the active Y-slice plane.
fn draw_slice_guide(img: &mut RgbaImage, proj: &CameraProj, y_slice: i32) {
    let p0 = proj.project_corner(0, y_slice, 0);
    let p1 = proj.project_corner(16, y_slice, 0);
    let p2 = proj.project_corner(16, y_slice, 16);
    let p3 = proj.project_corner(0, y_slice, 16);
    draw_line(img, p0.0, p0.1, p1.0, p1.1, 56, 217, 245, 170);
    draw_line(img, p1.0, p1.1, p2.0, p2.1, 56, 217, 245, 170);
    draw_line(img, p2.0, p2.1, p3.0, p3.1, 56, 217, 245, 170);
    draw_line(img, p3.0, p3.1, p0.0, p0.1, 56, 217, 245, 170);

    // Subtle 4-unit crosshairs on the active Y-slice
    for i in [4, 8, 12] {
        let a0 = proj.project_corner(i, y_slice, 0);
        let a1 = proj.project_corner(i, y_slice, 16);
        draw_line(img, a0.0, a0.1, a1.0, a1.1, 56, 217, 245, 58);

        let b0 = proj.project_corner(0, y_slice, i);
        let b1 = proj.project_corner(16, y_slice, i);
        draw_line(img, b0.0, b0.1, b1.0, b1.1, 56, 217, 245, 58);
    }
}

/// Draw a 3D orientation gizmo (X red, Y green, Z blue) in the lower-left of the framebuffer.
fn draw_axis_gizmo(img: &mut RgbaImage, proj: &CameraProj) {
    let ox = 38;
    let oy = img.height as i32 - 38;
    let len = 22;

    let project_vec = |vx: i32, vy: i32, vz: i32| -> (i32, i32) {
        let u = vx * proj.cos_y - vz * proj.sin_y;
        let horiz = vx * proj.sin_y + vz * proj.cos_y;
        let v = vy * proj.cos_p - ((horiz * proj.sin_p) >> 10);
        (
            ox + ((u * len + 512) >> 10),
            oy - ((v * len + 512) >> 10),
        )
    };

    let px = project_vec(1, 0, 0);
    let py = project_vec(0, 1, 0);
    let pz = project_vec(0, 0, 1);

    draw_line(img, ox, oy, px.0, px.1, 248, 113, 113, 240);
    draw_line(img, ox, oy, py.0, py.1, 74, 222, 128, 240);
    draw_line(img, ox, oy, pz.0, pz.1, 96, 165, 250, 240);

    // Draw small 3x3 origin hub
    for dy in -1..=1 {
        for dx in -1..=1 {
            blend_px(img, ox + dx, oy + dy, 226, 232, 240, 255);
        }
    }
    // Colored endpoint dots
    for &(ex, ey, r, g, b) in &[
        (px.0, px.1, 248u8, 113u8, 113u8),
        (py.0, py.1, 74, 222, 128),
        (pz.0, pz.1, 96, 165, 250),
    ] {
        for dy in -1..=1 {
            for dx in -1..=1 {
                blend_px(img, ex + dx, ey + dy, r, g, b, 255);
            }
        }
    }
}

/// Draw crisp wireframe box highlight around a single voxel cell (e.g. Box Fill anchor).
fn draw_voxel_wireframe(
    img: &mut RgbaImage,
    proj: &CameraProj,
    x: i32,
    y: i32,
    z: i32,
    r: u8,
    g: u8,
    b: u8,
) {
    let corners = [
        proj.project_corner(x, y, z),
        proj.project_corner(x + 1, y, z),
        proj.project_corner(x + 1, y, z + 1),
        proj.project_corner(x, y, z + 1),
        proj.project_corner(x, y + 1, z),
        proj.project_corner(x + 1, y + 1, z),
        proj.project_corner(x + 1, y + 1, z + 1),
        proj.project_corner(x, y + 1, z + 1),
    ];
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for &(i, j) in &edges {
        draw_line(img, corners[i].0, corners[i].1, corners[j].0, corners[j].1, r, g, b, 235);
    }
}

/// Render the full `16×16×16` voxel scene into `buffers.image` + `buffers.pick`
/// using pure-integer Q10 projection and exact back-to-front painter's ordering.
pub fn render_scene(
    grid: &VoxelGrid,
    palette: &[Swatch; PALETTE_LEN],
    opts: RenderOptions,
    buffers: &mut RenderBuffers,
) -> CameraProj {
    let w = buffers.image.width as i32;
    let h = buffers.image.height as i32;
    let scale = opts.zoom.px_scale();
    let proj = CameraProj::new(w, h, opts.yaw_idx, opts.pitch, scale);

    fill_studio_backdrop(&mut buffers.image);
    for p in &mut buffers.pick {
        *p = 0;
    }

    // 1. Ground grid at y = 0 (always beneath solid voxels)
    if opts.show_grid {
        draw_ground_grid(&mut buffers.image, &proj);
    }

    // 2. Populate empty floor/Y-slice picking cells BEFORE solid voxels so solid voxels always win
    let pick_y = if opts.show_slice_guide {
        (opts.y_slice as i32).clamp(0, GRID_DIM as i32 - 1)
    } else {
        0
    };
    for z in 0..GRID_DIM as i32 {
        for x in 0..GRID_DIM as i32 {
            let p0 = proj.project_corner(x, pick_y, z);
            let p1 = proj.project_corner(x, pick_y, z + 1);
            let p2 = proj.project_corner(x + 1, pick_y, z + 1);
            let p3 = proj.project_corner(x + 1, pick_y, z);
            let pv = PickHit::pack(x, pick_y, z, Face::PosY, false);
            raster_pick_tri(&mut buffers.pick, w, h, p0, p1, p2, pv);
            raster_pick_tri(&mut buffers.pick, w, h, p0, p2, p3, pv);
        }
    }

    // 3. Determine exact back-to-front painter's traversal order & visible side faces
    let x_fwd = proj.sin_y >= 0;
    let z_fwd = proj.cos_y >= 0;
    let vis_x_face = if proj.sin_y > 0 {
        Some(Face::PosX)
    } else if proj.sin_y < 0 {
        Some(Face::NegX)
    } else {
        None
    };
    let vis_z_face = if proj.cos_y > 0 {
        Some(Face::PosZ)
    } else if proj.cos_y < 0 {
        Some(Face::NegZ)
    } else {
        None
    };

    // Soft cast shadow onto ground plane (y = 0) when ground grid is enabled
    if opts.show_grid {
        let mut no_pick = [];
        for z in 0..GRID_DIM as i32 {
            for x in 0..GRID_DIM as i32 {
                let mut has_above = false;
                for y in 1..GRID_DIM as i32 {
                    if grid.is_solid(x, y, z) {
                        has_above = true;
                        break;
                    }
                }
                if has_above && !grid.is_solid(x, 0, z) {
                    let p0 = proj.project_corner(x, 0, z);
                    let p1 = proj.project_corner(x, 0, z + 1);
                    let p2 = proj.project_corner(x + 1, 0, z + 1);
                    let p3 = proj.project_corner(x + 1, 0, z);
                    raster_shaded_tri(
                        &mut buffers.image,
                        &mut no_pick,
                        p0,
                        p1,
                        p2,
                        256,
                        256,
                        256,
                        13,
                        18,
                        28,
                        0,
                    );
                    raster_shaded_tri(
                        &mut buffers.image,
                        &mut no_pick,
                        p0,
                        p2,
                        p3,
                        256,
                        256,
                        256,
                        13,
                        18,
                        28,
                        0,
                    );
                }
            }
        }
    }

    // 4. Back-to-front voxel painter's pass (`y` always `0..16` since `sin_p > 0`)
    for y in 0..GRID_DIM as i32 {
        // Draw Y-slice guide right at the active slice elevation for crisp depth layering
        if opts.show_slice_guide && y == opts.y_slice as i32 {
            draw_slice_guide(&mut buffers.image, &proj, y);
        }

        for zi in 0..GRID_DIM as i32 {
            let z = if z_fwd { zi } else { GRID_DIM as i32 - 1 - zi };
            for xi in 0..GRID_DIM as i32 {
                let x = if x_fwd { xi } else { GRID_DIM as i32 - 1 - xi };
                let col_idx = grid.get(x, y, z);
                if col_idx == 0 {
                    continue;
                }
                let sw = palette[((col_idx - 1) as usize) % PALETTE_LEN];

                // Draw up to 3 visible exposed faces (side X, side Z, then top +Y)
                let faces = [vis_x_face, vis_z_face, Some(Face::PosY)];
                for maybe_face in faces {
                    let Some(face) = maybe_face else { continue };
                    let (nx, ny, nz) = face.normal();
                    if grid.is_solid(x + nx, y + ny, z + nz) {
                        continue;
                    }
                    let q = proj.face_quad(x, y, z, face);
                    let (br, bg, bb) = shade_face_rgb(sw, col_idx, face, opts.ao_shading);
                    let ao = if opts.ao_shading {
                        face_vertex_ao(grid, x, y, z, face)
                    } else {
                        [256, 256, 256, 256]
                    };
                    let pv = PickHit::pack(x, y, z, face, true);

                    // Split along diagonal with closer AO symmetry to avoid anisotropic seams
                    if ao[0] + ao[2] > ao[1] + ao[3] {
                        raster_shaded_tri(
                            &mut buffers.image,
                            &mut buffers.pick,
                            q[0],
                            q[1],
                            q[2],
                            ao[0],
                            ao[1],
                            ao[2],
                            br,
                            bg,
                            bb,
                            pv,
                        );
                        raster_shaded_tri(
                            &mut buffers.image,
                            &mut buffers.pick,
                            q[0],
                            q[2],
                            q[3],
                            ao[0],
                            ao[2],
                            ao[3],
                            br,
                            bg,
                            bb,
                            pv,
                        );
                    } else {
                        raster_shaded_tri(
                            &mut buffers.image,
                            &mut buffers.pick,
                            q[0],
                            q[1],
                            q[3],
                            ao[0],
                            ao[1],
                            ao[3],
                            br,
                            bg,
                            bb,
                            pv,
                        );
                        raster_shaded_tri(
                            &mut buffers.image,
                            &mut buffers.pick,
                            q[1],
                            q[2],
                            q[3],
                            ao[1],
                            ao[2],
                            ao[3],
                            br,
                            bg,
                            bb,
                            pv,
                        );
                    }

                    // Subtle crisp rim highlight on top face sunward edges in AO mode
                    if opts.ao_shading && face == Face::PosY {
                        let hr = clamp_u8(br + 24);
                        let hg = clamp_u8(bg + 24);
                        let hb = clamp_u8(bb + 20);
                        draw_line(
                            &mut buffers.image,
                            q[0].0,
                            q[0].1,
                            q[3].0,
                            q[3].1,
                            hr,
                            hg,
                            hb,
                            46,
                        );
                    }
                }
            }
        }
    }

    // 5. Box Fill anchor highlight if active
    if let Some((ax, ay, az)) = opts.box_anchor {
        draw_voxel_wireframe(&mut buffers.image, &proj, ax, ay, az, 250, 204, 21);
    }

    // 6. 3D Axis Orientation Gizmo
    if opts.draw_gizmo {
        draw_axis_gizmo(&mut buffers.image, &proj);
    }

    proj
}

/// Render a clean `400×350` studio showcase PNG image (fast, zero picking-buffer overhead).
pub fn render_highres_png_image(
    grid: &VoxelGrid,
    palette: &[Swatch; PALETTE_LEN],
    yaw_idx: u8,
    pitch: Pitch,
    ao_shading: bool,
    show_grid: bool,
) -> RgbaImage {
    let mut img = RgbaImage::new(400, 350, RgbaImage::pack(14, 19, 29, 255))
        .expect("valid render dimensions");
    let opts = RenderOptions {
        yaw_idx,
        pitch,
        zoom: Zoom::X1,
        y_slice: 0,
        show_grid,
        show_slice_guide: false,
        ao_shading,
        draw_gizmo: false,
        box_anchor: None,
    };
    let w = img.width as i32;
    let h = img.height as i32;
    let proj = CameraProj::new(w, h, opts.yaw_idx, opts.pitch, 12);
    fill_studio_backdrop(&mut img);
    if opts.show_grid {
        draw_ground_grid(&mut img, &proj);
    }
    let x_fwd = proj.sin_y >= 0;
    let z_fwd = proj.cos_y >= 0;
    let vis_x_face = if proj.sin_y > 0 {
        Some(Face::PosX)
    } else if proj.sin_y < 0 {
        Some(Face::NegX)
    } else {
        None
    };
    let vis_z_face = if proj.cos_y > 0 {
        Some(Face::PosZ)
    } else if proj.cos_y < 0 {
        Some(Face::NegZ)
    } else {
        None
    };

    let mut no_pick = [];
    for y in 0..GRID_DIM as i32 {
        for zi in 0..GRID_DIM as i32 {
            let z = if z_fwd { zi } else { GRID_DIM as i32 - 1 - zi };
            for xi in 0..GRID_DIM as i32 {
                let x = if x_fwd { xi } else { GRID_DIM as i32 - 1 - xi };
                let col_idx = grid.get(x, y, z);
                if col_idx == 0 {
                    continue;
                }
                let sw = palette[((col_idx - 1) as usize) % PALETTE_LEN];
                for maybe_face in [vis_x_face, vis_z_face, Some(Face::PosY)] {
                    let Some(face) = maybe_face else { continue };
                    let (nx, ny, nz) = face.normal();
                    if grid.is_solid(x + nx, y + ny, z + nz) {
                        continue;
                    }
                    let q = proj.face_quad(x, y, z, face);
                    let (br, bg, bb) = shade_face_rgb(sw, col_idx, face, opts.ao_shading);
                    let ao = if opts.ao_shading {
                        face_vertex_ao(grid, x, y, z, face)
                    } else {
                        [256, 256, 256, 256]
                    };
                    raster_shaded_tri(
                        &mut img,
                        &mut no_pick,
                        q[0],
                        q[1],
                        q[2],
                        ao[0],
                        ao[1],
                        ao[2],
                        br,
                        bg,
                        bb,
                        0,
                    );
                    raster_shaded_tri(
                        &mut img,
                        &mut no_pick,
                        q[0],
                        q[2],
                        q[3],
                        ao[0],
                        ao[2],
                        ao[3],
                        br,
                        bg,
                        bb,
                        0,
                    );
                }
            }
        }
    }
    img
}
