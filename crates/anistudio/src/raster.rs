//! AniStudio Pro — Pure-Rust heap-safe 2D vector scanline rasterizer & Onion Skin compositor.
//!
//! Renders cleanly to both `studio_io::RgbaImage` (for GIF89a & PNG spritesheet export)
//! and directly onto `gui_core::SurfaceMut` (for smooth bare-metal live animation playback).

use alloc::vec::Vec;
use gui_core::{Color, Rect, SurfaceMut};
use studio_io::RgbaImage;

use crate::model::{
    ellipse_points, point_to_segment_dist_sq, star_poly_points, AnimShape, BBox, ColorRgba, Frame,
    LayerMeta, Pt, ShapeKind, LAYER_BG, LAYER_COUNT,
};

/// Translucent rose/red tint for previous-frame onion skinning.
pub const ONION_PREV_TINT: ColorRgba = ColorRgba::rgba(244, 63, 94, 92);
/// Translucent cyan/blue tint for next-frame onion skinning.
pub const ONION_NEXT_TINT: ColorRgba = ColorRgba::rgba(56, 189, 248, 86);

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

/// Clipped adapter painting straight into a `gui_core::SurfaceMut`.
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

/// Wrapper canvas that overrides every drawn pixel's RGB with a translucent onion-skin tint.
pub struct TintedCanvas<'a, C: PixelCanvas> {
    pub inner: &'a mut C,
    pub tint: ColorRgba,
}

impl<'a, C: PixelCanvas> PixelCanvas for TintedCanvas<'a, C> {
    #[inline]
    fn width(&self) -> i32 {
        self.inner.width()
    }

    #[inline]
    fn height(&self) -> i32 {
        self.inner.height()
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, _r: u8, _g: u8, _b: u8, a: u8) {
        let eff_a = ((a as u32 * self.tint.a as u32) / 255) as u8;
        if eff_a > 0 {
            self.inner.blend_px(x, y, self.tint.r, self.tint.g, self.tint.b, eff_a);
        }
    }
}

/// Stage-to-canvas linear viewport transform.
#[derive(Debug, Clone, Copy)]
pub struct StageXform {
    pub ox: f32,
    pub oy: f32,
    pub scale: f32,
}

impl StageXform {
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

/// Scanline-fill a closed polygon with solid RGBA color and edge AA.
pub fn fill_polygon<C: PixelCanvas>(
    canvas: &mut C,
    poly: &[Pt],
    color: ColorRgba,
    opacity_pct: u8,
) {
    if poly.len() < 3 || opacity_pct == 0 || color.a == 0 {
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

    let base_a = ((color.a as u32 * opacity_pct as u32) / 100).min(255) as f32;
    let mut xs: Vec<f32> = Vec::with_capacity(24);
    let n = poly.len();

    for y in y0..=y1 {
        let sy = (y as f32) + 0.5;
        xs.clear();
        let mut j = n - 1;
        for i in 0..n {
            let a = poly[i];
            let b = poly[j];
            if (a.y <= sy && b.y > sy) || (b.y <= sy && a.y > sy) {
                xs.push(a.x + (sy - a.y) * (b.x - a.x) / (b.y - a.y));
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
            let x0 = (libm::floorf(left_f) as i32).max(0);
            let x1 = (libm::floorf(right_f) as i32).min(cw - 1);
            for x in x0..=x1 {
                let cov = (((x + 1) as f32).min(right_f) - (x as f32).max(left_f)).clamp(0.0, 1.0);
                if cov <= 0.01 {
                    continue;
                }
                let alpha = libm::roundf(base_a * cov).clamp(0.0, 255.0) as u8;
                if alpha > 0 {
                    canvas.blend_px(x, y, color.r, color.g, color.b, alpha);
                }
            }
        }
    }
}

/// Fast axis-aligned rectangle fill (much faster than polygon scanline for backdrop rects).
fn fill_rect_aa<C: PixelCanvas>(
    canvas: &mut C,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: ColorRgba,
    opacity_pct: u8,
) {
    let base_a = ((color.a as u32 * opacity_pct as u32) / 100).min(255) as u8;
    if base_a == 0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let x0 = (libm::floorf(x) as i32).max(0);
    let y0 = (libm::floorf(y) as i32).max(0);
    let x1 = (libm::ceilf(x + w) as i32).min(canvas.width());
    let y1 = (libm::ceilf(y + h) as i32).min(canvas.height());
    for py in y0..y1 {
        for px in x0..x1 {
            canvas.blend_px(px, py, color.r, color.g, color.b, base_a);
        }
    }
}

/// Anti-aliased capsule segment stroke.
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
    let pad = half_w + 1.0;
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
    let outer = half_w + 0.6;
    let outer_sq = outer * outer;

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
            let d_sq = point_to_segment_dist_sq(Pt::new((x as f32) + 0.5, py), a, b);
            if d_sq >= outer_sq {
                continue;
            }
            let cov = (outer - libm::sqrtf(d_sq)).clamp(0.0, 1.0);
            let alpha = libm::roundf(base_alpha * cov).clamp(0.0, 255.0) as u8;
            if alpha > 0 {
                canvas.blend_px(x, y, color.r, color.g, color.b, alpha);
            }
        }
    }
}

/// Stroke an open or closed polyline using smooth capsule segments.
pub fn stroke_polyline<C: PixelCanvas>(
    canvas: &mut C,
    pts: &[Pt],
    closed: bool,
    stroke_w: f32,
    color: ColorRgba,
    opacity_pct: u8,
) {
    if pts.is_empty() || stroke_w <= 0.05 || opacity_pct == 0 {
        return;
    }
    if pts.len() == 1 {
        stroke_segment(canvas, pts[0], pts[0], stroke_w, color, opacity_pct);
        return;
    }
    let segs = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..segs {
        stroke_segment(canvas, pts[i], pts[(i + 1) % pts.len()], stroke_w, color, opacity_pct);
    }
}

/// Rasterize one `AnimShape` onto `canvas` via `xf`.
pub fn rasterize_shape<C: PixelCanvas>(canvas: &mut C, shape: &AnimShape, xf: StageXform) {
    if shape.opacity == 0 {
        return;
    }
    let sw = shape.stroke_width * xf.scale;
    match &shape.kind {
        ShapeKind::Brush { pts } => {
            let col = shape.stroke.or(shape.fill).unwrap_or(ColorRgba::from_hex(0x38BDF8));
            let mapped: Vec<Pt> = pts.iter().map(|&p| xf.map(p)).collect();
            stroke_polyline(canvas, &mapped, false, sw, col, shape.opacity);
        }
        ShapeKind::Line { x1, y1, x2, y2 } => {
            let col = shape.stroke.or(shape.fill).unwrap_or(ColorRgba::from_hex(0xF8FAFC));
            stroke_segment(
                canvas,
                xf.map(Pt::new(*x1, *y1)),
                xf.map(Pt::new(*x2, *y2)),
                sw.max(1.0),
                col,
                shape.opacity,
            );
        }
        ShapeKind::Rect { x, y, w, h } => {
            let p0 = xf.map(Pt::new(*x, *y));
            let rw = *w * xf.scale;
            let rh = *h * xf.scale;
            if let Some(fill_col) = shape.fill {
                fill_rect_aa(canvas, p0.x, p0.y, rw, rh, fill_col, shape.opacity);
            }
            if let Some(stroke_col) = shape.stroke {
                if sw > 0.05 {
                    let corners = [
                        p0,
                        Pt::new(p0.x + rw, p0.y),
                        Pt::new(p0.x + rw, p0.y + rh),
                        Pt::new(p0.x, p0.y + rh),
                    ];
                    stroke_polyline(canvas, &corners, true, sw, stroke_col, shape.opacity);
                }
            }
        }
        ShapeKind::Ellipse { cx, cy, rx, ry } => {
            let c = xf.map(Pt::new(*cx, *cy));
            let pts = ellipse_points(c.x, c.y, *rx * xf.scale, *ry * xf.scale, 32);
            if let Some(fill_col) = shape.fill {
                fill_polygon(canvas, &pts, fill_col, shape.opacity);
            }
            if let Some(stroke_col) = shape.stroke {
                if sw > 0.05 {
                    stroke_polyline(canvas, &pts, true, sw, stroke_col, shape.opacity);
                }
            }
        }
        ShapeKind::StarPoly { cx, cy, outer_r, inner_r, points, rotation_deg } => {
            let c = xf.map(Pt::new(*cx, *cy));
            let pts = star_poly_points(
                c.x,
                c.y,
                *outer_r * xf.scale,
                *inner_r * xf.scale,
                *points,
                *rotation_deg,
            );
            if let Some(fill_col) = shape.fill {
                fill_polygon(canvas, &pts, fill_col, shape.opacity);
            }
            if let Some(stroke_col) = shape.stroke {
                if sw > 0.05 {
                    stroke_polyline(canvas, &pts, true, sw, stroke_col, shape.opacity);
                }
            }
        }
    }
}

/// Render a frame's layers onto `canvas`, optionally with translucent Onion Skinning
/// (previous frame in rose/red, next frame in cyan/blue) on animated layers.
#[allow(clippy::too_many_arguments)]
pub fn render_stage<C: PixelCanvas>(
    canvas: &mut C,
    frames: &[Frame],
    frame_idx: usize,
    layers_meta: &[LayerMeta; LAYER_COUNT],
    onion_skin: bool,
    loop_playback: bool,
    xf: StageXform,
) {
    let Some(cur) = frames.get(frame_idx) else {
        return;
    };

    // 1. Always paint Background layer cleanly first (never washed out by onion skin)
    if layers_meta[LAYER_BG].visible {
        for sh in &cur.layers[LAYER_BG] {
            rasterize_shape(canvas, sh, xf);
        }
    }

    // 2. Optional Onion Skin overlays for Character & FX layers
    if onion_skin && frames.len() > 1 {
        let prev_idx = if frame_idx > 0 {
            Some(frame_idx - 1)
        } else if loop_playback {
            Some(frames.len() - 1)
        } else {
            None
        };
        let next_idx = if frame_idx + 1 < frames.len() {
            Some(frame_idx + 1)
        } else if loop_playback {
            Some(0)
        } else {
            None
        };

        if let Some(pi) = prev_idx {
            if pi != frame_idx {
                let mut tinted = TintedCanvas {
                    inner: canvas,
                    tint: ONION_PREV_TINT,
                };
                for li in 1..LAYER_COUNT {
                    if layers_meta[li].visible {
                        for sh in &frames[pi].layers[li] {
                            rasterize_shape(&mut tinted, sh, xf);
                        }
                    }
                }
            }
        }

        if let Some(ni) = next_idx {
            if ni != frame_idx {
                let mut tinted = TintedCanvas {
                    inner: canvas,
                    tint: ONION_NEXT_TINT,
                };
                for li in 1..LAYER_COUNT {
                    if layers_meta[li].visible {
                        for sh in &frames[ni].layers[li] {
                            rasterize_shape(&mut tinted, sh, xf);
                        }
                    }
                }
            }
        }
    }

    // 3. Paint current frame's foreground layers (Character, FX) crisply on top
    for li in 1..LAYER_COUNT {
        if layers_meta[li].visible {
            for sh in &cur.layers[li] {
                rasterize_shape(canvas, sh, xf);
            }
        }
    }
}

/// Render a single animation frame into a standalone heap `studio_io::RgbaImage`.
pub fn render_frame_rgba(
    width: u32,
    height: u32,
    bg: ColorRgba,
    frames: &[Frame],
    frame_idx: usize,
    layers_meta: &[LayerMeta; LAYER_COUNT],
    onion_skin: bool,
    loop_playback: bool,
) -> Option<RgbaImage> {
    let mut img = RgbaImage::new(width, height, RgbaImage::pack(bg.r, bg.g, bg.b, 255))?;
    render_stage(
        &mut img,
        frames,
        frame_idx,
        layers_meta,
        onion_skin,
        loop_playback,
        StageXform::IDENTITY,
    );
    Some(img)
}
