//! VectorStudio Pro — Pure-Rust heap-safe scanline polygon, linear-gradient, and
//! anti-aliased thick-stroke vector rasterizer (`no_std + alloc`).
//!
//! Renders identically to `studio_io::RgbaImage` (for crisp PNG export) and directly
//! onto `gui_core::SurfaceMut` (for zero-copy live FreeModOS artboard painting).

use alloc::vec::Vec;
use core::f32::consts::PI;

use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::RgbaImage;

use crate::geom::{
    arrowhead_triangle, shape_polyline, shape_rotation_affine, BBox, ColorRgba, FillStyle,
    LinearGradient, Pt, Shape, ShapeKind, VectorLayer,
};

#[inline]
pub(crate) fn isqrt_u64(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let shift = (64 - n.leading_zeros() + 1) >> 1;
    let mut x = 1u64 << shift;
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

#[inline]
fn round_f32_i32(v: f32) -> i32 {
    if v >= 0.0 {
        (v + 0.5) as i32
    } else {
        (v - 0.5) as i32
    }
}

pub trait PixelCanvas {
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8);

    /// Fast-path solid horizontal span `[x0, x1]` (inclusive) on row `y` with uniform alpha.
    #[inline]
    fn fill_solid_span(&mut self, y: i32, x0: i32, x1: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || x0 > x1 {
            return;
        }
        for x in x0..=x1 {
            self.blend_px(x, y, r, g, b, a);
        }
    }
}

impl PixelCanvas for RgbaImage {
    #[inline]
    fn width(&self) -> i32 {
        self.width as i32
    }

    #[inline]
    fn height(&self) -> i32 {
        self.height as i32
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        if a == 255 {
            self.pixels[idx] = RgbaImage::pack(r, g, b, 255);
            return;
        }
        let (dr, dg, db, da) = RgbaImage::unpack(self.pixels[idx]);
        let sa = a as u32;
        let inv = 255 - sa;
        let out_r = (r as u32 * sa + dr as u32 * inv + 127) / 255;
        let out_g = (g as u32 * sa + dg as u32 * inv + 127) / 255;
        let out_b = (b as u32 * sa + db as u32 * inv + 127) / 255;
        let out_a = sa + (da as u32 * inv + 127) / 255;
        self.pixels[idx] = RgbaImage::pack(
            out_r.min(255) as u8,
            out_g.min(255) as u8,
            out_b.min(255) as u8,
            out_a.min(255) as u8,
        );
    }

    fn fill_solid_span(&mut self, y: i32, x0: i32, x1: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || y < 0 || y >= self.height as i32 {
            return;
        }
        let cx0 = x0.max(0);
        let cx1 = x1.min(self.width as i32 - 1);
        if cx0 > cx1 {
            return;
        }
        let row = (y as usize) * (self.width as usize);
        if a == 255 {
            let packed = RgbaImage::pack(r, g, b, 255);
            self.pixels[row + cx0 as usize..=row + cx1 as usize].fill(packed);
            return;
        }
        let sa = a as u32;
        let inv = 255 - sa;
        let sr = r as u32 * sa + 127;
        let sg = g as u32 * sa + 127;
        let sb = b as u32 * sa + 127;
        for px in &mut self.pixels[row + cx0 as usize..=row + cx1 as usize] {
            let (dr, dg, db, da) = RgbaImage::unpack(*px);
            let out_r = (sr + dr as u32 * inv) / 255;
            let out_g = (sg + dg as u32 * inv) / 255;
            let out_b = (sb + db as u32 * inv) / 255;
            let out_a = (sa + (da as u32 * inv + 127) / 255).min(255);
            *px = RgbaImage::pack(out_r as u8, out_g as u8, out_b as u8, out_a as u8);
        }
    }
}

/// Clipped adapter that lets the vector rasterizer write directly into a `SurfaceMut`.
pub struct SurfaceCanvas<'a, 'b> {
    pub surf: &'a mut SurfaceMut<'b>,
    pub clip: Rect,
}

impl<'a, 'b> PixelCanvas for SurfaceCanvas<'a, 'b> {
    #[inline]
    fn width(&self) -> i32 {
        self.surf.width as i32
    }

    #[inline]
    fn height(&self) -> i32 {
        self.surf.height as i32
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || !self.clip.contains_point(x, y) {
            return;
        }
        self.surf.blend_pixel(x, y, Color::rgb(r, g, b), a);
    }

    #[inline]
    fn fill_solid_span(&mut self, y: i32, x0: i32, x1: i32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || y < self.clip.top || y >= self.clip.bottom {
            return;
        }
        let cx0 = x0.max(self.clip.left);
        let cx1 = x1.min(self.clip.right - 1);
        if cx0 > cx1 {
            return;
        }
        self.surf.fill_rect_alpha(
            Rect::new(cx0, y, cx1 + 1, y + 1),
            Color::rgb(r, g, b),
            a,
        );
    }
}

/// Viewport transform mapping artboard `(ax, ay)` to canvas pixels `(ox + ax * scale, oy + ay * scale)`.
#[derive(Debug, Clone, Copy)]
pub struct ViewXform {
    pub ox: f32,
    pub oy: f32,
    pub scale: f32,
}

impl ViewXform {
    pub const IDENTITY: Self = Self { ox: 0.0, oy: 0.0, scale: 1.0 };

    #[inline]
    pub fn map(self, p: Pt) -> Pt {
        Pt::new(self.ox + p.x * self.scale, self.oy + p.y * self.scale)
    }

    #[inline]
    pub fn unmap(self, px: f32, py: f32) -> Pt {
        let s = if libm::fabsf(self.scale) < 1e-4 { 1.0 } else { self.scale };
        Pt::new((px - self.ox) / s, (py - self.oy) / s)
    }
}

/// Hoisted 16.16 fixed-point linear gradient evaluator.
///
/// Computes `cosf`/`sinf`, bounding-box center, and projection span ONCE per polygon
/// so the per-pixel inner loop uses pure integer addition and shift interpolation
/// (zero `cosf`/`sinf`/`roundf` per pixel on `+soft-float` targets).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PreparedGradient {
    start: ColorRgba,
    dr: i32,
    dg: i32,
    db: i32,
    da: i32,
    pub(crate) dt_dx_fp: i32,
    dt_dy_fp: i32,
    t_origin_fp: i32,
}

impl PreparedGradient {
    pub(crate) fn new(g: LinearGradient, bb: BBox) -> Self {
        let rad = g.angle_deg * (PI / 180.0);
        let dx = libm::cosf(rad);
        let dy = libm::sinf(rad);
        let c = bb.center();
        let half_span = (bb.width() * 0.5 * libm::fabsf(dx)
            + bb.height() * 0.5 * libm::fabsf(dy))
            .max(1.0);
        let inv_span = 1.0 / (2.0 * half_span);
        let dt_dx = dx * inv_span;
        let dt_dy = dy * inv_span;
        let t_origin = ((0.5 - c.x) * dt_dx + (0.5 - c.y) * dt_dy + 0.5).clamp(-30000.0, 30000.0);
        Self {
            start: g.start,
            dr: g.end.r as i32 - g.start.r as i32,
            dg: g.end.g as i32 - g.start.g as i32,
            db: g.end.b as i32 - g.start.b as i32,
            da: g.end.a as i32 - g.start.a as i32,
            dt_dx_fp: round_f32_i32((dt_dx * 65536.0).clamp(-1_000_000.0, 1_000_000.0)),
            dt_dy_fp: round_f32_i32((dt_dy * 65536.0).clamp(-1_000_000.0, 1_000_000.0)),
            t_origin_fp: round_f32_i32(t_origin * 65536.0),
        }
    }

    #[inline(always)]
    pub(crate) fn t_fp_at(&self, x: i32, y: i32) -> i32 {
        let v = (self.t_origin_fp as i64)
            + (self.dt_dx_fp as i64) * (x as i64)
            + (self.dt_dy_fp as i64) * (y as i64);
        v.clamp(-1_000_000_000, 1_000_000_000) as i32
    }

    #[inline(always)]
    pub(crate) fn eval_fp(&self, t_fp: i32) -> ColorRgba {
        let t8 = (t_fp.clamp(0, 65536) + 128) >> 8; // 0..=256
        let r = (self.start.r as i32 + ((self.dr * t8) >> 8)).clamp(0, 255) as u8;
        let g = (self.start.g as i32 + ((self.dg * t8) >> 8)).clamp(0, 255) as u8;
        let b = (self.start.b as i32 + ((self.db * t8) >> 8)).clamp(0, 255) as u8;
        let a = (self.start.a as i32 + ((self.da * t8) >> 8)).clamp(0, 255) as u8;
        ColorRgba::rgba(r, g, b, a)
    }
}

#[derive(Clone, Copy)]
struct ScanEdge {
    y_min: f32,
    y_max: f32,
    x_at_min: f32,
    dx_dy: f32,
}

/// Scanline-fill a closed polygon with solid or hoisted fixed-point linear-gradient fill
/// and fast integer interior spans.
pub fn fill_polygon<C: PixelCanvas>(
    canvas: &mut C,
    poly: &[Pt],
    fill: FillStyle,
    opacity_pct: u8,
) {
    if poly.len() < 3 || opacity_pct == 0 || matches!(fill, FillStyle::None) {
        return;
    }
    let Some(bb) = BBox::from_points(poly) else {
        return;
    };
    let cw = canvas.width();
    let ch = canvas.height();
    let y0 = (libm::floorf(bb.min_y) as i32).max(0);
    let y1 = (libm::ceilf(bb.max_y) as i32).min(ch - 1);
    if y0 > y1 {
        return;
    }

    // Hoist gradient setup & edge slopes ONCE outside the scanline/pixel loops.
    let prepared_grad = match fill {
        FillStyle::LinearGradient(g) => Some(PreparedGradient::new(g, bb)),
        _ => None,
    };
    let solid_col = match fill {
        FillStyle::Solid(c) => Some(c),
        _ => None,
    };
    let solid_eff_a = solid_col
        .map(|c| ((c.a as u32 * opacity_pct as u32) / 100).min(255) as u8)
        .unwrap_or(0);
    if solid_col.is_some() && solid_eff_a == 0 {
        return;
    }

    let n = poly.len();
    let mut edges: Vec<ScanEdge> = Vec::with_capacity(n);
    let mut j = n - 1;
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        let dy = b.y - a.y;
        if libm::fabsf(dy) > 1e-6 {
            let (top, bot) = if a.y < b.y { (a, b) } else { (b, a) };
            edges.push(ScanEdge {
                y_min: top.y,
                y_max: bot.y,
                x_at_min: top.x,
                dx_dy: (bot.x - top.x) / (bot.y - top.y),
            });
        }
        j = i;
    }
    if edges.is_empty() {
        return;
    }

    let mut xs: Vec<i32> = Vec::with_capacity(32); // Q8 x-intersections
    let max_x_q8 = cw << 8;
    let op_u32 = opacity_pct as u32;

    for y in y0..=y1 {
        let sy = (y as f32) + 0.5;
        xs.clear();
        for e in &edges {
            if e.y_min <= sy && sy < e.y_max {
                let ix = e.x_at_min + (sy - e.y_min) * e.dx_dy;
                let ix_q8 = round_f32_i32((ix * 256.0).clamp(-65536.0, (max_x_q8 + 65536) as f32));
                xs.push(ix_q8);
            }
        }
        if xs.len() < 2 {
            continue;
        }
        xs.sort_unstable();

        let mut k = 0;
        while k + 1 < xs.len() {
            let left_q8 = xs[k];
            let right_q8 = xs[k + 1];
            k += 2;
            if right_q8 <= left_q8 || right_q8 <= 0 || left_q8 >= max_x_q8 {
                continue;
            }
            let clamped_l = left_q8.max(0);
            let clamped_r = right_q8.min(max_x_q8);
            if clamped_r <= clamped_l {
                continue;
            }
            let x_start = clamped_l >> 8;
            let x_end = ((clamped_r - 1) >> 8).min(cw - 1);
            if x_start > x_end {
                continue;
            }

            // Interior full-coverage pixel range [ix0, ix1] where cov == 1.0
            let ix0 = (clamped_l + 255) >> 8;
            let ix1 = (clamped_r >> 8) - 1;

            if let Some(col) = solid_col {
                if ix0 > ix1 {
                    // Sub-pixel / narrow span (1 or 2 partial pixels)
                    for x in x_start..=x_end {
                        let fx0 = (x << 8).max(clamped_l);
                        let fx1 = ((x + 1) << 8).min(clamped_r);
                        let cov_q8 = (fx1 - fx0).clamp(0, 256) as u32;
                        if cov_q8 > 2 {
                            let a = ((solid_eff_a as u32 * cov_q8 + 128) >> 8).min(255) as u8;
                            if a > 0 {
                                canvas.blend_px(x, y, col.r, col.g, col.b, a);
                            }
                        }
                    }
                } else {
                    if x_start < ix0 {
                        let cov_q8 = ((ix0 << 8) - clamped_l).clamp(0, 256) as u32;
                        if cov_q8 > 2 {
                            let a = ((solid_eff_a as u32 * cov_q8 + 128) >> 8).min(255) as u8;
                            if a > 0 {
                                canvas.blend_px(x_start, y, col.r, col.g, col.b, a);
                            }
                        }
                    }
                    canvas.fill_solid_span(y, ix0, ix1, col.r, col.g, col.b, solid_eff_a);
                    if x_end > ix1 {
                        let cov_q8 = (clamped_r - (x_end << 8)).clamp(0, 256) as u32;
                        if cov_q8 > 2 {
                            let a = ((solid_eff_a as u32 * cov_q8 + 128) >> 8).min(255) as u8;
                            if a > 0 {
                                canvas.blend_px(x_end, y, col.r, col.g, col.b, a);
                            }
                        }
                    }
                }
            } else if let Some(pg) = prepared_grad {
                let mut t_fp = pg.t_fp_at(x_start, y);
                if ix0 > ix1 {
                    for x in x_start..=x_end {
                        let fx0 = (x << 8).max(clamped_l);
                        let fx1 = ((x + 1) << 8).min(clamped_r);
                        let cov_q8 = (fx1 - fx0).clamp(0, 256) as u32;
                        if cov_q8 > 2 {
                            let col = pg.eval_fp(t_fp);
                            let base_a = (col.a as u32 * op_u32) / 100;
                            let a = ((base_a * cov_q8 + 128) >> 8).min(255) as u8;
                            if a > 0 {
                                canvas.blend_px(x, y, col.r, col.g, col.b, a);
                            }
                        }
                        t_fp = t_fp.wrapping_add(pg.dt_dx_fp);
                    }
                } else {
                    if x_start < ix0 {
                        let cov_q8 = ((ix0 << 8) - clamped_l).clamp(0, 256) as u32;
                        if cov_q8 > 2 {
                            let col = pg.eval_fp(t_fp);
                            let base_a = (col.a as u32 * op_u32) / 100;
                            let a = ((base_a * cov_q8 + 128) >> 8).min(255) as u8;
                            if a > 0 {
                                canvas.blend_px(x_start, y, col.r, col.g, col.b, a);
                            }
                        }
                        t_fp = t_fp.wrapping_add(pg.dt_dx_fp);
                    }
                    // Full-coverage interior gradient span: pure integer addition + shifts!
                    for x in ix0..=ix1 {
                        let col = pg.eval_fp(t_fp);
                        let a = ((col.a as u32 * op_u32) / 100).min(255) as u8;
                        if a > 0 {
                            canvas.blend_px(x, y, col.r, col.g, col.b, a);
                        }
                        t_fp = t_fp.wrapping_add(pg.dt_dx_fp);
                    }
                    if x_end > ix1 {
                        let cov_q8 = (clamped_r - (x_end << 8)).clamp(0, 256) as u32;
                        if cov_q8 > 2 {
                            let col = pg.eval_fp(t_fp);
                            let base_a = (col.a as u32 * op_u32) / 100;
                            let a = ((base_a * cov_q8 + 128) >> 8).min(255) as u8;
                            if a > 0 {
                                canvas.blend_px(x_end, y, col.r, col.g, col.b, a);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Fast row-bounded anti-aliased capsule segment stroke using hoisted fixed-point
/// projection & perpendicular distance + integer `isqrt_u64` only on endcap AA fringe.
pub fn stroke_segment<C: PixelCanvas>(
    canvas: &mut C,
    a: Pt,
    b: Pt,
    stroke_w: f32,
    color: ColorRgba,
    opacity_pct: u8,
) {
    if opacity_pct == 0 || color.a == 0 || stroke_w <= 0.05 {
        return;
    }
    let half_w = (stroke_w * 0.5).max(0.5);
    let outer = half_w + 0.6;
    let pad = half_w + 1.1;
    let cw = canvas.width();
    let ch = canvas.height();
    let base_alpha = ((color.a as u32 * opacity_pct as u32) / 100).min(255);
    if base_alpha == 0 {
        return;
    }

    let (top, bot) = if a.y <= b.y { (a, b) } else { (b, a) };
    let y0 = (libm::floorf(top.y - pad) as i32).max(0);
    let y1 = (libm::ceilf(bot.y + pad) as i32).min(ch - 1);
    if y0 > y1 {
        return;
    }
    let dy_seg = bot.y - top.y;
    let inv_dy_seg = if dy_seg >= 0.5 { 1.0 / dy_seg } else { 0.0 };
    let dx_tb = bot.x - top.x;
    let min_x_all = a.x.min(b.x);
    let max_x_all = a.x.max(b.x);

    // Precompute segment basis in fixed-point ONCE per segment
    let ax_q8 = round_f32_i32(a.x * 256.0) as i64;
    let ay_q8 = round_f32_i32(a.y * 256.0) as i64;
    let bx_q8 = round_f32_i32(b.x * 256.0) as i64;
    let by_q8 = round_f32_i32(b.y * 256.0) as i64;
    let dx_f = b.x - a.x;
    let dy_f = b.y - a.y;
    let seg_len = libm::sqrtf(dx_f * dx_f + dy_f * dy_f);
    let has_len = seg_len > 1e-4;
    let (ux_q16, uy_q16, seg_len_q8) = if has_len {
        let inv_l = 65536.0 / seg_len;
        (
            round_f32_i32(dx_f * inv_l) as i64,
            round_f32_i32(dy_f * inv_l) as i64,
            round_f32_i32(seg_len * 256.0) as i64,
        )
    } else {
        (0, 0, 0)
    };

    let outer_q8 = round_f32_i32(outer * 256.0).max(1) as i64;
    let inner_q8 = (outer_q8 - 256).max(0);
    let outer_sq = outer_q8 * outer_q8;
    let inner_sq = inner_q8 * inner_q8;

    for y in y0..=y1 {
        let py = (y as f32) + 0.5;
        let (rx0, rx1) = if dy_seg < 0.5 {
            (min_x_all - pad, max_x_all + pad)
        } else {
            let t0 = ((py - pad - top.y) * inv_dy_seg).clamp(0.0, 1.0);
            let t1 = ((py + pad - top.y) * inv_dy_seg).clamp(0.0, 1.0);
            let xa = top.x + dx_tb * t0;
            let xb = top.x + dx_tb * t1;
            (xa.min(xb) - pad, xa.max(xb) + pad)
        };
        let x0 = (libm::floorf(rx0) as i32).max(0);
        let x1 = (libm::ceilf(rx1) as i32).min(cw - 1);
        if x0 > x1 {
            continue;
        }

        let py_q8 = ((y as i64) << 8) + 128;
        let apy = py_q8 - ay_q8;
        let bpy = py_q8 - by_q8;
        let apy_sq = apy * apy;
        let bpy_sq = bpy * bpy;
        let apy_uy = apy * uy_q16;
        let apy_ux = apy * ux_q16;

        for x in x0..=x1 {
            let px_q8 = ((x as i64) << 8) + 128;
            let apx = px_q8 - ax_q8;

            let alpha: u8 = if !has_len {
                let d_sq = apx * apx + apy_sq;
                if d_sq >= outer_sq {
                    continue;
                }
                if d_sq <= inner_sq {
                    base_alpha as u8
                } else {
                    let d_q8 = isqrt_u64(d_sq as u64) as i64;
                    let cov_q8 = (outer_q8 - d_q8).clamp(0, 256) as u32;
                    ((base_alpha * cov_q8 + 128) >> 8).min(255) as u8
                }
            } else {
                let proj_q8 = (apx * ux_q16 + apy_uy) >> 16;
                if proj_q8 <= 0 {
                    // Endcap A
                    let d_sq = apx * apx + apy_sq;
                    if d_sq >= outer_sq {
                        continue;
                    }
                    if d_sq <= inner_sq {
                        base_alpha as u8
                    } else {
                        let d_q8 = isqrt_u64(d_sq as u64) as i64;
                        let cov_q8 = (outer_q8 - d_q8).clamp(0, 256) as u32;
                        ((base_alpha * cov_q8 + 128) >> 8).min(255) as u8
                    }
                } else if proj_q8 >= seg_len_q8 {
                    // Endcap B
                    let bpx = px_q8 - bx_q8;
                    let d_sq = bpx * bpx + bpy_sq;
                    if d_sq >= outer_sq {
                        continue;
                    }
                    if d_sq <= inner_sq {
                        base_alpha as u8
                    } else {
                        let d_q8 = isqrt_u64(d_sq as u64) as i64;
                        let cov_q8 = (outer_q8 - d_q8).clamp(0, 256) as u32;
                        ((base_alpha * cov_q8 + 128) >> 8).min(255) as u8
                    }
                } else {
                    // Interior capsule body: perpendicular distance directly in Q8 (zero sqrt!)
                    let perp_q8 = ((apx * uy_q16 - apy_ux) >> 16).abs();
                    if perp_q8 >= outer_q8 {
                        continue;
                    }
                    if perp_q8 <= inner_q8 {
                        base_alpha as u8
                    } else {
                        let cov_q8 = (outer_q8 - perp_q8).clamp(0, 256) as u32;
                        ((base_alpha * cov_q8 + 128) >> 8).min(255) as u8
                    }
                }
            };

            if alpha > 0 {
                canvas.blend_px(x, y, color.r, color.g, color.b, alpha);
            }
        }
    }
}

/// Stroke an open or closed polyline using smooth anti-aliased capsule segments.
pub fn stroke_polyline<C: PixelCanvas>(
    canvas: &mut C,
    pts: &[Pt],
    closed: bool,
    stroke_w: f32,
    color: ColorRgba,
    opacity_pct: u8,
) {
    if pts.len() < 2 || stroke_w <= 0.05 || opacity_pct == 0 {
        return;
    }
    let seg_count = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        stroke_segment(canvas, a, b, stroke_w, color, opacity_pct);
    }
}

/// Draw crisp bitmap text directly onto any `PixelCanvas` (used for PNG export & host rendering).
/// Scales the embedded 8x16 ASCII font smoothly and draws clean stylized glyph blocks for
/// non-ASCII UTF-8 characters (e.g. Hangul) so PNG exports always display readable typography.
pub fn rasterize_text_bitmap<C: PixelCanvas>(
    canvas: &mut C,
    x: f32,
    y_baseline: f32,
    font_size: f32,
    content: &str,
    color: ColorRgba,
    opacity_pct: u8,
) {
    if content.is_empty() || opacity_pct == 0 {
        return;
    }
    let font = Font8x16::embedded();
    let scale = (font_size / 14.0).clamp(0.6, 5.0);
    let glyph_h = libm::roundf(16.0 * scale).max(8.0) as i32;
    let glyph_w = libm::roundf(8.0 * scale).max(5.0) as i32;
    let top_y = libm::roundf(y_baseline - (glyph_h as f32) * 0.82) as i32;
    let eff_a = ((color.a as u32 * opacity_pct as u32) / 100).min(255) as u8;
    if eff_a == 0 {
        return;
    }

    let mut pen_x = libm::roundf(x) as i32;
    for ch in content.chars() {
        let code = ch as u32;
        if code >= 0x20 && code <= 0x7E {
            let rows = font.glyph(code as u8);
            for gy in 0..glyph_h {
                let src_y = ((gy * 16) / glyph_h).clamp(0, 15) as usize;
                let bits = rows[src_y];
                if bits == 0 {
                    continue;
                }
                for gx in 0..glyph_w {
                    let src_x = ((gx * 8) / glyph_w).clamp(0, 7);
                    if (bits & (0x80 >> src_x)) != 0 {
                        canvas.blend_px(pen_x + gx, top_y + gy, color.r, color.g, color.b, eff_a);
                    }
                }
            }
            pen_x += glyph_w + (scale >= 1.5) as i32;
        } else if ch == ' ' {
            pen_x += glyph_w;
        } else {
            // Deterministic crisp stylized vector-block glyph for CJK / Hangul in bitmap PNG export
            let cw = (glyph_w * 3) / 2;
            let ch_h = (glyph_h * 3) / 4;
            let ty = top_y + glyph_h / 8;
            let thick = (libm::roundf(scale) as i32).max(1);
            let h = code.wrapping_mul(2654435761);
            // Outer structural frame + deterministic interior strokes based on Unicode scalar
            for dy in 0..ch_h {
                for dx in 0..cw {
                    let on_border = dx < thick
                        || dx >= cw - thick
                        || dy < thick
                        || dy >= ch_h - thick;
                    let mid_h = (h & 1 != 0) && (dy >= ch_h / 2 - thick / 2 && dy <= ch_h / 2 + thick / 2);
                    let mid_v = (h & 2 != 0) && (dx >= cw / 2 - thick / 2 && dx <= cw / 2 + thick / 2);
                    if on_border || mid_h || mid_v {
                        canvas.blend_px(pen_x + dx, ty + dy, color.r, color.g, color.b, eff_a);
                    }
                }
            }
            pen_x += cw + 2;
        }
    }
}

/// Rasterize a single vector shape onto `canvas` through `xf`.
/// When `draw_text_bitmap` is `false`, `ShapeKind::Text` is skipped so a native UI caller can
/// render crisp system CJK/Latin vector fonts via `uitk::fonts::draw_text`.
pub fn rasterize_shape<C: PixelCanvas>(
    canvas: &mut C,
    shape: &Shape,
    layer_opacity: u8,
    xf: ViewXform,
    draw_text_bitmap: bool,
) {
    let eff_opacity = ((shape.style.opacity as u32 * layer_opacity as u32) / 100).min(100) as u8;
    if eff_opacity == 0 {
        return;
    }

    match &shape.kind {
        ShapeKind::Text { x, y, font_size, content } => {
            if draw_text_bitmap {
                let p = xf.map(Pt::new(*x, *y));
                let col = shape
                    .style
                    .fill
                    .primary_color()
                    .or(shape.style.stroke)
                    .unwrap_or(ColorRgba::from_hex(0x0F172A));
                rasterize_text_bitmap(
                    canvas,
                    p.x,
                    p.y,
                    *font_size * xf.scale,
                    content,
                    col,
                    eff_opacity,
                );
            }
        }
        ShapeKind::Line { x1, y1, x2, y2, arrow_end } => {
            let rot = shape_rotation_affine(shape);
            let p1 = xf.map(rot.apply(Pt::new(*x1, *y1)));
            let p2 = xf.map(rot.apply(Pt::new(*x2, *y2)));
            let col = shape
                .style
                .stroke
                .or_else(|| shape.style.fill.primary_color())
                .unwrap_or(ColorRgba::from_hex(0x0F172A));
            let sw = (shape.style.stroke_width.max(1.0)) * xf.scale;
            stroke_segment(canvas, p1, p2, sw, col, eff_opacity);
            if *arrow_end {
                let tri = arrowhead_triangle(p1.x, p1.y, p2.x, p2.y, sw);
                fill_polygon(canvas, &tri, FillStyle::Solid(col), eff_opacity);
            }
        }
        _ => {
            let tol = (0.45 / xf.scale.max(0.25)).clamp(0.2, 1.0);
            let (mut pts, closed) = shape_polyline(shape, tol);
            for p in &mut pts {
                *p = xf.map(*p);
            }
            if closed && !matches!(shape.style.fill, FillStyle::None) {
                fill_polygon(canvas, &pts, shape.style.fill, eff_opacity);
            }
            if let Some(stroke_col) = shape.style.stroke {
                if shape.style.stroke_width > 0.05 {
                    stroke_polyline(
                        canvas,
                        &pts,
                        closed,
                        shape.style.stroke_width * xf.scale,
                        stroke_col,
                        eff_opacity,
                    );
                }
            }
        }
    }
}

/// Render all visible layers onto a standalone `studio_io::RgbaImage` (for PNG export & tests).
pub fn render_to_image(
    width: u32,
    height: u32,
    bg: ColorRgba,
    layers: &[VectorLayer],
) -> Option<RgbaImage> {
    let mut img = RgbaImage::new(width, height, RgbaImage::pack(bg.r, bg.g, bg.b, bg.a))?;
    for layer in layers {
        if !layer.visible || layer.opacity == 0 {
            continue;
        }
        for shape in &layer.shapes {
            rasterize_shape(&mut img, shape, layer.opacity, ViewXform::IDENTITY, true);
        }
    }
    Some(img)
}
