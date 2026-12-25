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
    arrowhead_triangle, point_to_segment_dist_sq, shape_polyline, shape_rotation_affine, BBox,
    ColorRgba, FillStyle, LinearGradient, Pt, Shape, ShapeKind, VectorLayer,
};

pub trait PixelCanvas {
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8);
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

/// Evaluate gradient color at screen pixel `(px, py)` relative to shape bounding box `bb`.
#[inline]
fn eval_linear_gradient(g: LinearGradient, bb: BBox, px: f32, py: f32) -> ColorRgba {
    let rad = g.angle_deg * (PI / 180.0);
    let dx = libm::cosf(rad);
    let dy = libm::sinf(rad);
    let c = bb.center();
    let half_span = (bb.width() * 0.5 * libm::fabsf(dx) + bb.height() * 0.5 * libm::fabsf(dy))
        .max(1.0);
    let proj = (px - c.x) * dx + (py - c.y) * dy;
    let t = (proj / (2.0 * half_span) + 0.5).clamp(0.0, 1.0);
    g.start.lerp(g.end, t)
}

/// Scanline-fill a closed polygon with solid or linear-gradient fill and alpha compositing.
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

    let mut xs: Vec<f32> = Vec::with_capacity(32);
    let n = poly.len();
    for y in y0..=y1 {
        let sy = (y as f32) + 0.5;
        xs.clear();
        let mut j = n - 1;
        for i in 0..n {
            let a = poly[i];
            let b = poly[j];
            if (a.y <= sy && b.y > sy) || (b.y <= sy && a.y > sy) {
                let ix = a.x + (sy - a.y) * (b.x - a.x) / (b.y - a.y);
                xs.push(ix);
            }
            j = i;
        }
        if xs.len() < 2 {
            continue;
        }
        xs.sort_by(|u, v| u.total_cmp(v));

        let mut k = 0;
        while k + 1 < xs.len() {
            let left_f = xs[k];
            let right_f = xs[k + 1];
            k += 2;
            if right_f <= left_f {
                continue;
            }
            let x_start = (libm::floorf(left_f) as i32).max(0);
            let x_end = (libm::floorf(right_f) as i32).min(cw - 1);
            if x_start > x_end {
                continue;
            }
            for x in x_start..=x_end {
                let fx0 = (x as f32).max(left_f);
                let fx1 = ((x + 1) as f32).min(right_f);
                let cov = (fx1 - fx0).clamp(0.0, 1.0);
                if cov <= 0.01 {
                    continue;
                }
                let col = match fill {
                    FillStyle::None => continue,
                    FillStyle::Solid(c) => c,
                    FillStyle::LinearGradient(g) => {
                        eval_linear_gradient(g, bb, (x as f32) + 0.5, sy)
                    }
                };
                let eff_a = ((col.a as u32 * opacity_pct as u32) / 100) as f32 * cov;
                let a = libm::roundf(eff_a).clamp(0.0, 255.0) as u8;
                if a > 0 {
                    canvas.blend_px(x, y, col.r, col.g, col.b, a);
                }
            }
        }
    }
}

/// Fast row-bounded anti-aliased capsule segment stroke.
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
    let pad = half_w + 1.1;
    let cw = canvas.width();
    let ch = canvas.height();
    let base_alpha = ((color.a as u32 * opacity_pct as u32) / 100).min(255) as f32;
    if base_alpha < 1.0 {
        return;
    }

    let (top, bot) = if a.y <= b.y { (a, b) } else { (b, a) };
    let y0 = (libm::floorf(top.y - pad) as i32).max(0);
    let y1 = (libm::ceilf(bot.y + pad) as i32).min(ch - 1);
    if y0 > y1 {
        return;
    }
    let dy_seg = bot.y - top.y;
    let min_x_all = a.x.min(b.x);
    let max_x_all = a.x.max(b.x);

    for y in y0..=y1 {
        let py = (y as f32) + 0.5;
        let (rx0, rx1) = if dy_seg < 0.5 {
            (min_x_all - pad, max_x_all + pad)
        } else {
            let t0 = ((py - pad - top.y) / dy_seg).clamp(0.0, 1.0);
            let t1 = ((py + pad - top.y) / dy_seg).clamp(0.0, 1.0);
            let xa = top.x + (bot.x - top.x) * t0;
            let xb = top.x + (bot.x - top.x) * t1;
            (xa.min(xb) - pad, xa.max(xb) + pad)
        };
        let x0 = (libm::floorf(rx0) as i32).max(0);
        let x1 = (libm::ceilf(rx1) as i32).min(cw - 1);
        for x in x0..=x1 {
            let p = Pt::new((x as f32) + 0.5, py);
            let d_sq = point_to_segment_dist_sq(p, a, b);
            let outer = half_w + 0.6;
            if d_sq >= outer * outer {
                continue;
            }
            let d = libm::sqrtf(d_sq);
            let cov = (outer - d).clamp(0.0, 1.0);
            let alpha = libm::roundf(base_alpha * cov).clamp(0.0, 255.0) as u8;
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
