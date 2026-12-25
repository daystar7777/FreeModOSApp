//! Heap-allocated real-time 3D software rasterizer for SolidStudio Pro (`no_std + alloc`).
//!
//! Features:
//! - Strictly heap-allocated framebuffer (`RgbaImage`) and fixed-point `i32` Z-buffer (`Vec<i32>`)
//!   for 64 KiB bare-metal stack safety and high-speed integer inner scanline loops.
//! - Interactive orbit camera (yaw/pitch/distance/target) with `Iso`, `Front`, `Top`, `Right`, `Reset`.
//! - 4 CAD shading modes: `Shaded + Edges`, `Solid Phong`, `Wireframe`, `X-Ray`.
//! - Directional key + cool sky fill + ambient + Blinn-Phong specular lighting.
//! - Backface culling, 3D XYZ ground grid (`Y = 0`), and corner 3D XYZ orientation triad.

use alloc::vec;
use alloc::vec::Vec;

use studio_io::RgbaImage;

use crate::math3d::{abs_f32, clamp_f32, pow_u32, sin_cos_f32, tan_f32, Vec3, DEG_TO_RAD};
use crate::model::{PartMesh, EDGE_01, EDGE_12, EDGE_20};

pub const VIEWPORT_W: u32 = 472;
pub const VIEWPORT_H: u32 = 458;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadingMode {
    ShadedEdges,
    SolidPhong,
    Wireframe,
    XRay,
}

impl ShadingMode {
    #[cfg(test)]
    pub const ALL: [Self; 4] = [
        Self::ShadedEdges,
        Self::SolidPhong,
        Self::Wireframe,
        Self::XRay,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::ShadedEdges => "Shaded + Edges",
            Self::SolidPhong => "Solid Phong",
            Self::Wireframe => "Wireframe",
            Self::XRay => "X-Ray",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ShadedEdges => "Edge",
            Self::SolidPhong => "Solid",
            Self::Wireframe => "Wire",
            Self::XRay => "XRay",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPreset {
    Iso,
    Front,
    Top,
    Right,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov_deg: f32,
}

impl OrbitCamera {
    pub const fn default_iso() -> Self {
        Self {
            yaw_deg: 38.0,
            pitch_deg: 27.0,
            distance: 145.0,
            target: Vec3::new(0.0, 18.0, 0.0),
            fov_deg: 42.0,
        }
    }

    pub fn apply_preset(&mut self, preset: CameraPreset) {
        match preset {
            CameraPreset::Iso => {
                self.yaw_deg = 38.0;
                self.pitch_deg = 27.0;
            }
            CameraPreset::Front => {
                self.yaw_deg = 0.0;
                self.pitch_deg = 0.0;
            }
            CameraPreset::Top => {
                self.yaw_deg = 0.0;
                self.pitch_deg = 85.0;
            }
            CameraPreset::Right => {
                self.yaw_deg = 90.0;
                self.pitch_deg = 0.0;
            }
            CameraPreset::Reset => {
                *self = Self::default_iso();
            }
        }
    }

    pub fn orbit(&mut self, dyaw_deg: f32, dpitch_deg: f32) {
        self.yaw_deg += dyaw_deg;
        while self.yaw_deg > 180.0 {
            self.yaw_deg -= 360.0;
        }
        while self.yaw_deg <= -180.0 {
            self.yaw_deg += 360.0;
        }
        self.pitch_deg = clamp_f32(self.pitch_deg + dpitch_deg, -85.0, 85.0);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.distance = clamp_f32(self.distance * factor, 38.0, 420.0);
    }

    /// Compute camera basis `(eye, right, up, forward)` in world space (Y-up, right-handed).
    pub fn basis(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        let (sy, cy) = sin_cos_f32(self.yaw_deg * DEG_TO_RAD);
        let (sp, cp) = sin_cos_f32(self.pitch_deg * DEG_TO_RAD);
        // Eye sits at spherical offset from target
        let offset = Vec3::new(
            self.distance * cp * sy,
            self.distance * sp,
            self.distance * cp * cy,
        );
        let eye = self.target.add(offset);
        let forward = self.target.sub(eye).normalize();
        // Right vector horizontal in XZ plane (well-defined even at pitch = +-85 deg)
        let right = Vec3::new(cy, 0.0, -sy).normalize();
        let up = right.cross(forward).normalize();
        (eye, right, up, forward)
    }
}

/// Heap-allocated 3D software rasterizer target (`RgbaImage` + fixed-point `i32` Z-buffer).
pub struct ViewportRenderer {
    pub width: u32,
    pub height: u32,
    pub image: RgbaImage,
    zbuf: Vec<i32>,
}

/// Depth fixed-point scale (`1 unit = 16384`, larger `z` is farther; cleared to `i32::MAX`).
const Z_SCALE: f32 = 16_384.0;
const NEAR_Z: f32 = 2.0;

#[derive(Clone, Copy)]
struct ProjVert {
    sx: f32,
    sy: f32,
    cz: f32, // camera-space positive depth
}

impl ViewportRenderer {
    pub fn new(width: u32, height: u32) -> Self {
        let n = (width as usize) * (height as usize);
        let image = RgbaImage::new(width, height, RgbaImage::pack(14, 20, 32, 255))
            .expect("viewport dimensions valid");
        Self {
            width,
            height,
            image,
            zbuf: vec![i32::MAX; n],
        }
    }

    fn clear_studio_bg(&mut self) {
        let w = self.width as usize;
        let h = self.height as usize;
        let denom = (h.saturating_sub(1)).max(1);
        for y in 0..h {
            // Subtle dark slate CAD studio vertical gradient
            let r = (13 + (y * 13) / denom) as u8;
            let g = (19 + (y * 17) / denom) as u8;
            let b = (31 + (y * 23) / denom) as u8;
            let px = RgbaImage::pack(r, g, b, 255);
            let row = &mut self.image.pixels[y * w..(y + 1) * w];
            row.fill(px);
        }
        self.zbuf.fill(i32::MAX);
    }

    #[inline]
    fn project(
        p: Vec3,
        eye: Vec3,
        right: Vec3,
        up: Vec3,
        forward: Vec3,
        focal: f32,
        cx: f32,
        cy: f32,
    ) -> Option<ProjVert> {
        let rel = p.sub(eye);
        let cz = rel.dot(forward);
        if cz <= NEAR_Z {
            return None;
        }
        let vx = rel.dot(right);
        let vy = rel.dot(up);
        let inv_z = focal / cz;
        Some(ProjVert {
            sx: cx + vx * inv_z,
            sy: cy - vy * inv_z,
            cz,
        })
    }

    #[inline]
    fn blend_pixel_idx(&mut self, idx: usize, r: u8, g: u8, b: u8, alpha: u8) {
        if alpha == 255 {
            self.image.pixels[idx] = RgbaImage::pack(r, g, b, 255);
            return;
        }
        if alpha == 0 {
            return;
        }
        let (dr, dg, db, _) = RgbaImage::unpack(self.image.pixels[idx]);
        let a = alpha as u32;
        let inv = 255 - a;
        let or = ((r as u32 * a + dr as u32 * inv + 127) / 255) as u8;
        let og = ((g as u32 * a + dg as u32 * inv + 127) / 255) as u8;
        let ob = ((b as u32 * a + db as u32 * inv + 127) / 255) as u8;
        self.image.pixels[idx] = RgbaImage::pack(or, og, ob, 255);
    }

    /// Depth-tested 3D line segment rasterizer with optional depth bias (`bias_z` subtracts from Z).
    fn draw_line_3d(
        &mut self,
        a: ProjVert,
        b: ProjVert,
        color: [u8; 3],
        alpha: u8,
        bias_z: i32,
        write_z: bool,
    ) {
        let x0 = a.sx as i32;
        let y0 = a.sy as i32;
        let x1 = b.sx as i32;
        let y1 = b.sy as i32;
        let w = self.width as i32;
        let h = self.height as i32;

        // Quick bounding reject
        if (x0 < 0 && x1 < 0)
            || (x0 >= w && x1 >= w)
            || (y0 < 0 && y1 < 0)
            || (y0 >= h && y1 >= h)
        {
            return;
        }

        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.abs().max(dy.abs());
        let z0 = (a.cz * Z_SCALE) as i64 - bias_z as i64;
        let z1 = (b.cz * Z_SCALE) as i64 - bias_z as i64;

        if steps == 0 {
            if x0 >= 0 && x0 < w && y0 >= 0 && y0 < h {
                let idx = (y0 as usize) * (w as usize) + (x0 as usize);
                let z = z0.clamp(0, i32::MAX as i64) as i32;
                if z <= self.zbuf[idx] {
                    if write_z {
                        self.zbuf[idx] = z;
                    }
                    self.blend_pixel_idx(idx, color[0], color[1], color[2], alpha);
                }
            }
            return;
        }

        // Fixed-point 16.16 stepping (zero float inside loop)
        let steps64 = steps as i64;
        let mut fx = (x0 as i64) << 16;
        let mut fy = (y0 as i64) << 16;
        let step_x = ((dx as i64) << 16) / steps64;
        let step_y = ((dy as i64) << 16) / steps64;
        let dz = (z1 - z0) / steps64;
        let mut fz = z0;

        let wu = self.width as usize;
        for _ in 0..=steps {
            let px = (fx >> 16) as i32;
            let py = (fy >> 16) as i32;
            if px >= 0 && px < w && py >= 0 && py < h {
                let idx = (py as usize) * wu + (px as usize);
                let z = fz.clamp(0, i32::MAX as i64) as i32;
                if z <= self.zbuf[idx] {
                    if write_z {
                        self.zbuf[idx] = z;
                    }
                    self.blend_pixel_idx(idx, color[0], color[1], color[2], alpha);
                }
            }
            fx += step_x;
            fy += step_y;
            fz += dz;
        }
    }

    /// Integer-edge-function filled triangle rasterizer with fixed-point Z-buffer.
    fn rasterize_tri_solid(
        &mut self,
        p0: ProjVert,
        p1: ProjVert,
        p2: ProjVert,
        color: [u8; 3],
        alpha: u8,
        write_z: bool,
    ) {
        let w = self.width as i32;
        let h = self.height as i32;

        // 4-bit subpixel coordinates for clean triangle adjacency (zero cracks)
        let x0 = (p0.sx * 16.0) as i64;
        let y0 = (p0.sy * 16.0) as i64;
        let x1 = (p1.sx * 16.0) as i64;
        let y1 = (p1.sy * 16.0) as i64;
        let x2 = (p2.sx * 16.0) as i64;
        let y2 = (p2.sy * 16.0) as i64;

        let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
        if area == 0 {
            return;
        }
        // Normalize so `area > 0` (handles both windings for X-Ray / double-sided)
        let (x0, y0, z0, x1, y1, z1, x2, y2, z2, area) = if area > 0 {
            (
                x0, y0, (p0.cz * Z_SCALE) as i64,
                x1, y1, (p1.cz * Z_SCALE) as i64,
                x2, y2, (p2.cz * Z_SCALE) as i64,
                area,
            )
        } else {
            (
                x0, y0, (p0.cz * Z_SCALE) as i64,
                x2, y2, (p2.cz * Z_SCALE) as i64,
                x1, y1, (p1.cz * Z_SCALE) as i64,
                -area,
            )
        };

        let min_x = (((x0.min(x1).min(x2)) >> 4) as i32).max(0);
        let max_x = ((((x0.max(x1).max(x2)) + 15) >> 4) as i32).min(w - 1);
        let min_y = (((y0.min(y1).min(y2)) >> 4) as i32).max(0);
        let max_y = ((((y0.max(y1).max(y2)) + 15) >> 4) as i32).min(h - 1);
        if min_x > max_x || min_y > max_y {
            return;
        }

        // Edge deltas (step by 1 pixel = 16 subpixels)
        let a12 = y1 - y2;
        let b12 = x2 - x1;
        let a20 = y2 - y0;
        let b20 = x0 - x2;
        let a01 = y0 - y1;
        let b01 = x1 - x0;

        let step_x_0 = a12 * 16;
        let step_y_0 = b12 * 16;
        let step_x_1 = a20 * 16;
        let step_y_1 = b20 * 16;
        let step_x_2 = a01 * 16;
        let step_y_2 = b01 * 16;

        let start_px = (min_x as i64) * 16 + 8;
        let start_py = (min_y as i64) * 16 + 8;

        let mut w0_row = (x2 - x1) * (start_py - y1) - (y2 - y1) * (start_px - x1);
        let mut w1_row = (x0 - x2) * (start_py - y2) - (y0 - y2) * (start_px - x2);
        let mut w2_row = (x1 - x0) * (start_py - y0) - (y1 - y0) * (start_px - x0);

        let dz1 = z1 - z0;
        let dz2 = z2 - z0;
        let wu = self.width as usize;
        let packed_opaque = RgbaImage::pack(color[0], color[1], color[2], 255);

        for py in min_y..=max_y {
            let mut w0 = w0_row;
            let mut w1 = w1_row;
            let mut w2 = w2_row;
            let row_off = (py as usize) * wu;

            for px in min_x..=max_x {
                if (w0 | w1 | w2) >= 0 {
                    // Interpolate depth in pure integer arithmetic
                    let z = (z0 + ((w1 as i128 * dz1 as i128 + w2 as i128 * dz2 as i128) / area as i128) as i64)
                        .clamp(0, i32::MAX as i64) as i32;
                    let idx = row_off + (px as usize);
                    if z < self.zbuf[idx] {
                        if write_z {
                            self.zbuf[idx] = z;
                        }
                        if alpha == 255 {
                            self.image.pixels[idx] = packed_opaque;
                        } else {
                            self.blend_pixel_idx(idx, color[0], color[1], color[2], alpha);
                        }
                    }
                }
                w0 += step_x_0;
                w1 += step_x_1;
                w2 += step_x_2;
            }
            w0_row += step_y_0;
            w1_row += step_y_1;
            w2_row += step_y_2;
        }
    }

    fn draw_ground_grid(
        &mut self,
        eye: Vec3,
        right: Vec3,
        up: Vec3,
        forward: Vec3,
        focal: f32,
        cx: f32,
        cy: f32,
    ) {
        let extent = 60.0f32;
        let step = 10;
        for i in (-60..=60).step_by(step) {
            let v = i as f32;
            // Line parallel to Z (constant X = v)
            let (col_z, alpha_z) = if i == 0 {
                ([62, 134, 232], 200) // Z axis blue
            } else if i % 30 == 0 {
                ([52, 68, 94], 160)
            } else {
                ([38, 50, 72], 125)
            };
            if let (Some(a), Some(b)) = (
                Self::project(Vec3::new(v, 0.0, -extent), eye, right, up, forward, focal, cx, cy),
                Self::project(Vec3::new(v, 0.0, extent), eye, right, up, forward, focal, cx, cy),
            ) {
                self.draw_line_3d(a, b, col_z, alpha_z, 0, false);
            }

            // Line parallel to X (constant Z = v)
            let (col_x, alpha_x) = if i == 0 {
                ([228, 78, 86], 200) // X axis red
            } else if i % 30 == 0 {
                ([52, 68, 94], 160)
            } else {
                ([38, 50, 72], 125)
            };
            if let (Some(a), Some(b)) = (
                Self::project(Vec3::new(-extent, 0.0, v), eye, right, up, forward, focal, cx, cy),
                Self::project(Vec3::new(extent, 0.0, v), eye, right, up, forward, focal, cx, cy),
            ) {
                self.draw_line_3d(a, b, col_x, alpha_x, 0, false);
            }
        }
    }

    /// Render the 3D XYZ orientation triad in the bottom-left corner of the viewport.
    fn draw_orientation_triad(&mut self, right: Vec3, up: Vec3, forward: Vec3) {
        let ox = 40i32;
        let oy = (self.height as i32) - 40;
        let len = 24.0f32;

        // Subtle circular HUD backing
        let w = self.width as i32;
        let h = self.height as i32;
        let r_bg = 30i32;
        for dy in -r_bg..=r_bg {
            for dx in -r_bg..=r_bg {
                if dx * dx + dy * dy <= r_bg * r_bg {
                    let px = ox + dx;
                    let py = oy + dy;
                    if px >= 0 && px < w && py >= 0 && py < h {
                        let idx = (py as usize) * (w as usize) + (px as usize);
                        let is_ring = dx * dx + dy * dy >= (r_bg - 1) * (r_bg - 1);
                        if is_ring {
                            self.blend_pixel_idx(idx, 74, 96, 132, 180);
                        } else {
                            self.blend_pixel_idx(idx, 10, 14, 24, 175);
                        }
                    }
                }
            }
        }

        // Depth-sort the 3 world axes (back-to-front by dot with forward)
        let mut axes = [
            (Vec3::X, [242, 84, 92], b'X'),
            (Vec3::Y, [64, 214, 148], b'Y'),
            (Vec3::Z, [68, 162, 248], b'Z'),
        ];
        // Simple 3-element bubble sort: farther (larger forward dot) drawn first
        for _ in 0..2 {
            for i in 0..2 {
                if axes[i].0.dot(forward) < axes[i + 1].0.dot(forward) {
                    axes.swap(i, i + 1);
                }
            }
        }

        for &(dir, col, ch) in &axes {
            let sx = dir.dot(right) * len;
            let sy = -dir.dot(up) * len;
            let ex = ox + (sx as i32);
            let ey = oy + (sy as i32);
            self.draw_line_2d_thick(ox, oy, ex, ey, col);
            // Draw tiny 5x5 bitmap letter past tip
            let lx = ox + ((sx * 1.28) as i32) - 2;
            let ly = oy + ((sy * 1.28) as i32) - 2;
            self.draw_tiny_axis_glyph(lx, ly, ch, col);
        }
        // Center white pivot dot
        for dy in -1..=1 {
            for dx in -1..=1 {
                let px = ox + dx;
                let py = oy + dy;
                if px >= 0 && px < w && py >= 0 && py < h {
                    self.image.set(px as u32, py as u32, RgbaImage::pack(235, 242, 250, 255));
                }
            }
        }
    }

    fn draw_line_2d_thick(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, col: [u8; 3]) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = dx.abs().max(dy.abs()).max(1);
        let px_col = RgbaImage::pack(col[0], col[1], col[2], 255);
        for i in 0..=steps {
            let x = x0 + (dx * i) / steps;
            let y = y0 + (dy * i) / steps;
            for oy in 0..=1 {
                for ox in 0..=1 {
                    let rx = x + ox;
                    let ry = y + oy;
                    if rx >= 0 && ry >= 0 && rx < self.width as i32 && ry < self.height as i32 {
                        self.image.set(rx as u32, ry as u32, px_col);
                    }
                }
            }
        }
    }

    fn draw_tiny_axis_glyph(&mut self, x0: i32, y0: i32, ch: u8, col: [u8; 3]) {
        let rows: [u8; 5] = match ch {
            b'X' => [0b10001, 0b01010, 0b00100, 0b01010, 0b10001],
            b'Y' => [0b10001, 0b01010, 0b00100, 0b00100, 0b00100],
            b'Z' => [0b11111, 0b00010, 0b00100, 0b01000, 0b11111],
            _ => [0; 5],
        };
        let px_col = RgbaImage::pack(col[0], col[1], col[2], 255);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 != 0 {
                    let px = x0 + rx as i32;
                    let py = y0 + ry as i32;
                    if px >= 0 && py >= 0 && px < self.width as i32 && py < self.height as i32 {
                        self.image.set(px as u32, py as u32, px_col);
                    }
                }
            }
        }
    }

    /// Render the evaluated 3D CAD assembly into `self.image`.
    pub fn render(&mut self, meshes: &[PartMesh], camera: &OrbitCamera, mode: ShadingMode) {
        self.clear_studio_bg();
        let (eye, right, up, forward) = camera.basis();

        let half_h = (self.height as f32) * 0.5;
        let half_w = (self.width as f32) * 0.5;
        let focal = half_h / tan_f32((camera.fov_deg * 0.5) * DEG_TO_RAD);

        // 1. 3D Ground Grid on Y=0
        self.draw_ground_grid(eye, right, up, forward, focal, half_w, half_h);

        // Lighting setup (camera-relative key + warm/cool studio fill for crisp CAD legibility)
        let key_dir = right.scale(0.55).add(up.scale(0.68)).sub(forward.scale(0.48)).normalize();
        let fill_dir = right.scale(-0.65).add(up.scale(0.25)).sub(forward.scale(0.72)).normalize();

        // 2. Render all visible part meshes
        for mesh in meshes {
            let base_r = mesh.color[0] as f32;
            let base_g = mesh.color[1] as f32;
            let base_b = mesh.color[2] as f32;
            let spec_strength = (mesh.specular as f32) / 100.0 * 0.42;

            for tri in &mesh.tris {
                let Some(p0) = Self::project(tri.v[0], eye, right, up, forward, focal, half_w, half_h) else { continue };
                let Some(p1) = Self::project(tri.v[1], eye, right, up, forward, focal, half_w, half_h) else { continue };
                let Some(p2) = Self::project(tri.v[2], eye, right, up, forward, focal, half_w, half_h) else { continue };

                // Screen-space signed area (remember screen Y points down -> CCW world front-face has negative screen cross)
                let cross2 = (p1.sx - p0.sx) * (p2.sy - p0.sy) - (p1.sy - p0.sy) * (p2.sx - p0.sx);
                let is_front = cross2 < 0.0;

                if matches!(mode, ShadingMode::ShadedEdges | ShadingMode::SolidPhong) && !is_front {
                    continue;
                }

                // Compute Blinn-Phong lighting
                let n = if is_front { tri.n } else { tri.n.neg() };
                let ndotl_key = n.dot(key_dir).max(0.0);
                let ndotl_fill = n.dot(fill_dir).max(0.0);

                // View direction from triangle centroid toward camera
                let center = tri.v[0].add(tri.v[1]).add(tri.v[2]).scale(1.0 / 3.0);
                let view_dir = eye.sub(center).normalize();
                let half_vec = key_dir.add(view_dir).normalize();
                let ndoth = n.dot(half_vec).max(0.0);
                let spec = pow_u32(ndoth, 20) * spec_strength;

                let diff = 0.24 + 0.66 * ndotl_key + 0.16 * ndotl_fill;
                let mut r = base_r * diff + 255.0 * spec;
                let mut g = base_g * diff + 255.0 * spec;
                let mut b = base_b * diff + 255.0 * spec;

                // Cool sky tint in shadow & subtle rim highlight on selected part
                b += 10.0 * ndotl_fill;
                if mesh.selected {
                    let rim = 1.0 - abs_f32(n.dot(view_dir));
                    r += 12.0 + rim * 22.0;
                    g += 24.0 + rim * 48.0;
                    b += 42.0 + rim * 76.0;
                }

                let shaded = [
                    clamp_f32(r, 0.0, 255.0) as u8,
                    clamp_f32(g, 0.0, 255.0) as u8,
                    clamp_f32(b, 0.0, 255.0) as u8,
                ];

                match mode {
                    ShadingMode::SolidPhong => {
                        self.rasterize_tri_solid(p0, p1, p2, shaded, 255, true);
                    }
                    ShadingMode::ShadedEdges => {
                        self.rasterize_tri_solid(p0, p1, p2, shaded, 255, true);
                        let edge_col = if mesh.selected {
                            [96, 208, 255]
                        } else {
                            [18, 26, 40]
                        };
                        let bias = 900; // small Z bias prevents edge Z-fighting
                        if (tri.sharp & EDGE_01) != 0 {
                            self.draw_line_3d(p0, p1, edge_col, 210, bias, false);
                        }
                        if (tri.sharp & EDGE_12) != 0 {
                            self.draw_line_3d(p1, p2, edge_col, 210, bias, false);
                        }
                        if (tri.sharp & EDGE_20) != 0 {
                            self.draw_line_3d(p2, p0, edge_col, 210, bias, false);
                        }
                    }
                    ShadingMode::Wireframe => {
                        let wire_col = if mesh.selected {
                            if is_front { [86, 214, 255] } else { [34, 96, 132] }
                        } else if is_front {
                            [mesh.color[0].max(110), mesh.color[1].max(130), mesh.color[2].max(150)]
                        } else {
                            [54, 70, 96]
                        };
                        let alpha = if is_front { 235 } else { 115 };
                        self.draw_line_3d(p0, p1, wire_col, alpha, 0, is_front);
                        self.draw_line_3d(p1, p2, wire_col, alpha, 0, is_front);
                        self.draw_line_3d(p2, p0, wire_col, alpha, 0, is_front);
                    }
                    ShadingMode::XRay => {
                        self.rasterize_tri_solid(p0, p1, p2, shaded, 88, false);
                        let edge_col = if mesh.selected {
                            [112, 224, 255]
                        } else {
                            [130, 178, 226]
                        };
                        if (tri.sharp & EDGE_01) != 0 {
                            self.draw_line_3d(p0, p1, edge_col, 175, 0, false);
                        }
                        if (tri.sharp & EDGE_12) != 0 {
                            self.draw_line_3d(p1, p2, edge_col, 175, 0, false);
                        }
                        if (tri.sharp & EDGE_20) != 0 {
                            self.draw_line_3d(p2, p0, edge_col, 175, 0, false);
                        }
                    }
                }
            }
        }

        // 3. Corner 3D XYZ orientation triad
        self.draw_orientation_triad(right, up, forward);
    }
}
