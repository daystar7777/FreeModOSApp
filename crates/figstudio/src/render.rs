//! FigStudio Pro — Pure-Rust heap-safe 2D UI rasterizer (`no_std + alloc`).
//! Renders frames, rounded cards, drop shadows, avatars, pills, compact & scaled
//! typography, and cyan cubic-Bezier prototype flow connectors identically to
//! `RgbaImage` (PNG export) and `gui_core::SurfaceMut` (live FreeModOS viewport).
//!
//! All hot per-pixel loops (`draw_rounded_box`, `stroke_segment`, compact bitmap text)
//! use 100% integer / fixed-point math to avoid `+soft-float` stalls on `x86_64-unknown-none`.

use alloc::{string::String, vec::Vec};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::{encode_png, RgbaImage};

use crate::export::canvas_bounds;
use crate::model::{node_world_rect, ColorRgba, NodeKind, UiNode};

pub trait PixelTarget {
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn blend_px(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u8);
}

impl PixelTarget for RgbaImage {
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
        let or = (r as u32 * sa + dr as u32 * inv + 127) / 255;
        let og = (g as u32 * sa + dg as u32 * inv + 127) / 255;
        let ob = (b as u32 * sa + db as u32 * inv + 127) / 255;
        let oa = sa + (da as u32 * inv + 127) / 255;
        self.pixels[idx] = RgbaImage::pack(
            or.min(255) as u8,
            og.min(255) as u8,
            ob.min(255) as u8,
            oa.min(255) as u8,
        );
    }
}

pub struct SurfaceTarget<'a, 'b> {
    pub surf: &'a mut SurfaceMut<'b>,
    pub clip: Rect,
}

impl<'a, 'b> PixelTarget for SurfaceTarget<'a, 'b> {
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

/// Transform mapping canvas logical coordinates `(cx, cy)` to target pixels.
#[derive(Debug, Clone, Copy)]
pub struct CanvasXform {
    pub ox: f32,
    pub oy: f32,
    pub scale: f32,
}

impl CanvasXform {
    #[inline]
    pub fn map_x(self, cx: f32) -> f32 {
        self.ox + cx * self.scale
    }

    #[inline]
    pub fn map_y(self, cy: f32) -> f32 {
        self.oy + cy * self.scale
    }

    #[inline]
    pub fn unmap(self, px: f32, py: f32) -> (f32, f32) {
        let s = if libm::fabsf(self.scale) < 1e-4 { 1.0 } else { self.scale };
        ((px - self.ox) / s, (py - self.oy) / s)
    }
}

/// Fast pure-integer rounded square root (`floor(sqrt(n) + 0.5)`) with zero floating-point ops.
#[inline]
pub fn isqrt_u64(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let shift = ((63 - n.leading_zeros()) / 2) + 1;
    let mut x = 1u64 << shift;
    loop {
        let y = (x + n / x) >> 1;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Fixed-point 1/16 px signed distance to a rounded rectangle (zero floating-point ops).
#[inline]
fn sd_round_rect_fp(
    fx: i64,
    fy: i64,
    cx_fp: i64,
    cy_fp: i64,
    hx_fp: i64,
    hy_fp: i64,
    r_fp: i64,
) -> i64 {
    let qx = (fx - cx_fp).abs() - hx_fp + r_fp;
    let qy = (fy - cy_fp).abs() - hy_fp + r_fp;
    if qx > 0 && qy > 0 {
        let d2 = (qx * qx + qy * qy) as u64;
        (isqrt_u64(d2) as i64) - r_fp
    } else {
        qx.max(qy) - r_fp
    }
}

/// Fill an anti-aliased rounded rectangle with optional border (100% pure-integer inner loop).
#[allow(clippy::too_many_arguments)]
pub fn draw_rounded_box<T: PixelTarget>(
    target: &mut T,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    fill: ColorRgba,
    stroke: Option<(ColorRgba, f32)>,
    opacity_pct: u8,
) {
    if w <= 0 || h <= 0 || opacity_pct == 0 {
        return;
    }
    let cw = target.width();
    let ch = target.height();
    let x0 = (x - 1).max(0);
    let y0 = (y - 1).max(0);
    let x1 = (x + w + 1).min(cw - 1);
    let y1 = (y + h + 1).min(ch - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let hx_fp = (w as i64) * 8;
    let hy_fp = (h as i64) * 8;
    let cx_fp = (x as i64) * 16 + hx_fp;
    let cy_fp = (y as i64) * 16 + hy_fp;
    let max_r_fp = hx_fp.min(hy_fp);
    let r_fp = (libm::roundf(radius.max(0.0) * 16.0) as i64).clamp(0, max_r_fp);
    let sw_f = stroke.map(|(_, s)| s.max(0.0)).unwrap_or(0.0);
    let sw_fp = (libm::roundf(sw_f * 16.0) as i64).max(0);
    let fill_a_base = ((fill.a as u32 * opacity_pct as u32) / 100).min(255) as i64;
    let stroke_a_base = stroke
        .map(|(sc, _)| ((sc.a as u32 * opacity_pct as u32) / 100).min(255) as i64)
        .unwrap_or(0);

    // Fast integer interior bounds: skip SDF completely on interior pixels.
    let margin = (((r_fp + sw_fp) >> 4) + 2) as i32;
    let edge_m = ((sw_fp >> 4) + 2) as i32;
    let ix0 = x + margin;
    let ix1 = x + w - margin;
    let iy0 = y + margin;
    let iy1 = y + h - margin;
    let ex0 = x + edge_m;
    let ex1 = x + w - edge_m;
    let ey0 = y + edge_m;
    let ey1 = y + h - edge_m;
    let fill_a_u8 = fill_a_base as u8;

    for py in y0..=y1 {
        let in_mid_y = py >= iy0 && py < iy1;
        let in_edge_y = py >= ey0 && py < ey1;
        let fy = (py as i64) * 16 + 8;
        for px in x0..=x1 {
            if (in_mid_y && px >= ex0 && px < ex1) || (in_edge_y && px >= ix0 && px < ix1) {
                if fill_a_u8 > 0 {
                    target.blend_px(px, py, fill.r, fill.g, fill.b, fill_a_u8);
                }
                continue;
            }
            let fx = (px as i64) * 16 + 8;
            let d_fp = sd_round_rect_fp(fx, fy, cx_fp, cy_fp, hx_fp, hy_fp, r_fp);
            if d_fp >= 8 {
                continue;
            }
            let outer_cov = (8 - d_fp).clamp(0, 16);
            if outer_cov == 0 {
                continue;
            }

            if let Some((sc, _)) = stroke {
                if sw_fp > 0 && stroke_a_base > 0 {
                    let inner_d = d_fp + sw_fp;
                    if inner_d > -8 {
                        let border_cov = outer_cov.min((inner_d + 8).clamp(0, 16));
                        let fill_cov = outer_cov - border_cov;
                        if fill_cov > 0 && fill_a_base > 0 {
                            let fa = ((fill_a_base * fill_cov + 8) >> 4).min(255) as u8;
                            if fa > 0 {
                                target.blend_px(px, py, fill.r, fill.g, fill.b, fa);
                            }
                        }
                        if border_cov > 0 {
                            let sa = ((stroke_a_base * border_cov + 8) >> 4).min(255) as u8;
                            if sa > 0 {
                                target.blend_px(px, py, sc.r, sc.g, sc.b, sa);
                            }
                        }
                        continue;
                    }
                }
            }

            if fill_a_base > 0 {
                let fa = ((fill_a_base * outer_cov + 8) >> 4).min(255) as u8;
                if fa > 0 {
                    target.blend_px(px, py, fill.r, fill.g, fill.b, fa);
                }
            }
        }
    }
}

/// Draw a soft layered drop shadow under a rounded rectangle.
pub fn draw_soft_shadow<T: PixelTarget>(
    target: &mut T,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    scale: f32,
) {
    let off_y = (5.0 * scale).max(2.0) as i32;
    let spread = (2.0 * scale).max(1.0) as i32;
    draw_rounded_box(
        target,
        x - spread,
        y + off_y,
        w + spread * 2,
        h + spread,
        radius + 2.0 * scale,
        ColorRgba::rgba(2, 6, 23, 38),
        None,
        100,
    );
    draw_rounded_box(
        target,
        x,
        y + (off_y / 2).max(1),
        w,
        h,
        radius,
        ColorRgba::rgba(2, 6, 23, 42),
        None,
        100,
    );
}

/// Draw an anti-aliased thick capsule line segment between `(x0, y0)` and `(x1, y1)`.
/// Uses 100% pure-integer 1/16px fixed-point math (zero `libm::sqrtf` / `roundf` per pixel).
#[allow(clippy::too_many_arguments)]
pub fn stroke_segment<T: PixelTarget>(
    target: &mut T,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    color: ColorRgba,
) {
    if color.a == 0 {
        return;
    }
    let half_fp = (libm::roundf((width * 0.5).max(0.6) * 16.0) as i64).max(8);
    let r_out = half_fp + 8;
    let r_in = (half_fp - 8).max(0);
    let r_out2 = r_out * r_out;
    let r_in2 = r_in * r_in;

    let ax = libm::roundf(x0 * 16.0) as i64;
    let ay = libm::roundf(y0 * 16.0) as i64;
    let bx = libm::roundf(x1 * 16.0) as i64;
    let by = libm::roundf(y1 * 16.0) as i64;

    let pad = ((r_out >> 4) + 2) as i32;
    let min_x = (((ax.min(bx) >> 4) as i32) - pad).max(0);
    let max_x = (((ax.max(bx) >> 4) as i32) + pad).min(target.width() - 1);
    let min_y = (((ay.min(by) >> 4) as i32) - pad).max(0);
    let max_y = (((ay.max(by) >> 4) as i32) + pad).min(target.height() - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let vx = bx - ax;
    let vy = by - ay;
    let len2 = vx * vx + vy * vy;

    for py in min_y..=max_y {
        let fy = (py as i64) * 16 + 8;
        let dy = fy - ay;
        for px in min_x..=max_x {
            let fx = (px as i64) * 16 + 8;
            let dx = fx - ax;

            let dist2 = if len2 == 0 {
                dx * dx + dy * dy
            } else {
                let dot = dx * vx + dy * vy;
                if dot <= 0 {
                    dx * dx + dy * dy
                } else if dot >= len2 {
                    let ex = fx - bx;
                    let ey = fy - by;
                    ex * ex + ey * ey
                } else {
                    let cx = ax + (vx * dot) / len2;
                    let cy = ay + (vy * dot) / len2;
                    let ex = fx - cx;
                    let ey = fy - cy;
                    ex * ex + ey * ey
                }
            };

            if dist2 >= r_out2 {
                continue;
            }
            if dist2 <= r_in2 {
                target.blend_px(px, py, color.r, color.g, color.b, color.a);
                continue;
            }
            let dist = isqrt_u64(dist2 as u64) as i64;
            let cov = (r_out - dist).clamp(0, 16);
            if cov > 0 {
                let a = (((color.a as i64) * cov + 8) >> 4).min(255) as u8;
                if a > 0 {
                    target.blend_px(px, py, color.r, color.g, color.b, a);
                }
            }
        }
    }
}

/// Draw a smooth cyan cubic Bezier prototype connector arrow from `(x0, y0)` to `(x1, y1)`.
pub fn draw_flow_arrow<T: PixelTarget>(
    target: &mut T,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    scale: f32,
    highlighted: bool,
) {
    let col = if highlighted {
        ColorRgba::from_hex(0x38BDF8)
    } else {
        ColorRgba::rgba(6, 182, 212, 225)
    };
    let forward = x1 >= x0;
    let dx = libm::fabsf(x1 - x0);
    let ctrl = (dx * 0.45).clamp(36.0 * scale, 160.0 * scale);
    let c1x = if forward { x0 + ctrl } else { x0 - ctrl };
    let c2x = if forward { x1 - ctrl } else { x1 + ctrl };
    // For long cross-screen jumps, arch gently toward the bottom margin so curves don't cut across middle cards
    let arch_y = if dx > 420.0 * scale {
        if forward { 130.0 * scale } else { 155.0 * scale }
    } else {
        0.0
    };
    let c1y = y0 + arch_y;
    let c2y = y1 + arch_y;

    let steps = 20usize;
    let mut prev_x = x0;
    let mut prev_y = y0;
    let sw = (if highlighted { 2.8 } else { 2.1 } * scale.clamp(0.65, 1.5)).max(1.5);

    for i in 1..=steps {
        let t = (i as f32) / (steps as f32);
        let u = 1.0 - t;
        let bx = u * u * u * x0 + 3.0 * u * u * t * c1x + 3.0 * u * t * t * c2x + t * t * t * x1;
        let by = u * u * u * y0 + 3.0 * u * u * t * c1y + 3.0 * u * t * t * c2y + t * t * t * y1;
        stroke_segment(target, prev_x, prev_y, bx, by, sw, col);
        prev_x = bx;
        prev_y = by;
    }

    // Origin dot
    let dr = (4.0 * scale.clamp(0.7, 1.4)).max(3.0);
    let di = libm::roundf(dr) as i32;
    draw_rounded_box(
        target,
        libm::roundf(x0) as i32 - di,
        libm::roundf(y0) as i32 - di,
        di * 2,
        di * 2,
        dr,
        col,
        Some((ColorRgba::WHITE, 1.0)),
        100,
    );

    // Arrowhead at destination `(x1, y1)` pointing horizontally into destination frame
    let ah = (8.0 * scale.clamp(0.65, 1.3)).max(5.0);
    let dir = if forward { -1.0 } else { 1.0 };
    stroke_segment(target, x1, y1, x1 + dir * ah, y1 - ah * 0.6, sw, col);
    stroke_segment(target, x1, y1, x1 + dir * ah, y1 + ah * 0.6, sw, col);
}

// ============================================================================
// Crisp Proportional Compact Bitmap Typography (4x6 Fit Zoom & 5x7 Preview Zoom)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactFontSize {
    /// Crisp 4x6 proportional bitmap font (6px height, 5px cap height) for Fit zoom (~0.37x).
    Compact4x6,
    /// Crisp 5x7 proportional bitmap font (8px height, 7px cap height) for Prototype Preview (~0.65x).
    Medium5x7,
}

impl CompactFontSize {
    #[inline]
    pub const fn height(self) -> i32 {
        match self {
            Self::Compact4x6 => 6,
            Self::Medium5x7 => 8,
        }
    }
}

/// Crisp proportional 4x6 ASCII glyph `(width, [6 rows])`, bit `(width - 1 - gx)` = pixel.
fn glyph_4x6(ch: u8) -> (i32, [u8; 6]) {
    match ch {
        b' ' => (1, [0, 0, 0, 0, 0, 0]),
        b'!' => (1, [0b1, 0b1, 0b1, 0, 0b1, 0]),
        b'"' => (3, [0b101, 0b101, 0, 0, 0, 0]),
        b'#' => (5, [0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0]),
        b'$' => (3, [0b010, 0b111, 0b110, 0b011, 0b111, 0b010]),
        b'%' => (5, [0b11001, 0b11010, 0b00100, 0b01011, 0b10011, 0]),
        b'&' => (4, [0b0110, 0b1001, 0b0110, 0b1010, 0b0101, 0]),
        b'\'' => (1, [0b1, 0b1, 0, 0, 0, 0]),
        b'(' => (2, [0b01, 0b10, 0b10, 0b10, 0b01, 0]),
        b')' => (2, [0b10, 0b01, 0b01, 0b01, 0b10, 0]),
        b'*' => (3, [0, 0b101, 0b010, 0b101, 0, 0]),
        b'+' => (3, [0, 0b010, 0b111, 0b010, 0, 0]),
        b',' => (2, [0, 0, 0, 0b01, 0b01, 0b10]),
        b'-' => (3, [0, 0, 0b111, 0, 0, 0]),
        b'.' => (1, [0, 0, 0, 0, 0b1, 0]),
        b'/' => (3, [0b001, 0b001, 0b010, 0b100, 0b100, 0]),
        b'0' => (3, [0b111, 0b101, 0b101, 0b101, 0b111, 0]),
        b'1' => (3, [0b010, 0b110, 0b010, 0b010, 0b111, 0]),
        b'2' => (3, [0b111, 0b001, 0b111, 0b100, 0b111, 0]),
        b'3' => (3, [0b111, 0b001, 0b011, 0b001, 0b111, 0]),
        b'4' => (3, [0b101, 0b101, 0b111, 0b001, 0b001, 0]),
        b'5' => (3, [0b111, 0b100, 0b111, 0b001, 0b111, 0]),
        b'6' => (3, [0b111, 0b100, 0b111, 0b101, 0b111, 0]),
        b'7' => (3, [0b111, 0b001, 0b010, 0b010, 0b010, 0]),
        b'8' => (3, [0b111, 0b101, 0b111, 0b101, 0b111, 0]),
        b'9' => (3, [0b111, 0b101, 0b111, 0b001, 0b111, 0]),
        b':' => (1, [0, 0b1, 0, 0b1, 0, 0]),
        b';' => (2, [0, 0b01, 0, 0b01, 0b01, 0b10]),
        b'<' => (3, [0b001, 0b010, 0b100, 0b010, 0b001, 0]),
        b'=' => (3, [0, 0b111, 0, 0b111, 0, 0]),
        b'>' => (3, [0b100, 0b010, 0b001, 0b010, 0b100, 0]),
        b'?' => (3, [0b111, 0b001, 0b011, 0, 0b010, 0]),
        b'@' => (5, [0b01110, 0b10001, 0b10111, 0b10101, 0b01110, 0]),
        b'A' => (4, [0b0110, 0b1001, 0b1111, 0b1001, 0b1001, 0]),
        b'B' => (4, [0b1110, 0b1001, 0b1110, 0b1001, 0b1110, 0]),
        b'C' => (4, [0b0111, 0b1000, 0b1000, 0b1000, 0b0111, 0]),
        b'D' => (4, [0b1110, 0b1001, 0b1001, 0b1001, 0b1110, 0]),
        b'E' => (3, [0b111, 0b100, 0b110, 0b100, 0b111, 0]),
        b'F' => (3, [0b111, 0b100, 0b110, 0b100, 0b100, 0]),
        b'G' => (4, [0b0111, 0b1000, 0b1011, 0b1001, 0b0111, 0]),
        b'H' => (4, [0b1001, 0b1001, 0b1111, 0b1001, 0b1001, 0]),
        b'I' => (3, [0b111, 0b010, 0b010, 0b010, 0b111, 0]),
        b'J' => (3, [0b001, 0b001, 0b001, 0b101, 0b010, 0]),
        b'K' => (4, [0b1001, 0b1010, 0b1100, 0b1010, 0b1001, 0]),
        b'L' => (3, [0b100, 0b100, 0b100, 0b100, 0b111, 0]),
        b'M' => (5, [0b10001, 0b11011, 0b10101, 0b10001, 0b10001, 0]),
        b'N' => (4, [0b1001, 0b1101, 0b1011, 0b1001, 0b1001, 0]),
        b'O' => (4, [0b0110, 0b1001, 0b1001, 0b1001, 0b0110, 0]),
        b'P' => (4, [0b1110, 0b1001, 0b1110, 0b1000, 0b1000, 0]),
        b'Q' => (4, [0b0110, 0b1001, 0b1001, 0b1010, 0b0101, 0]),
        b'R' => (4, [0b1110, 0b1001, 0b1110, 0b1010, 0b1001, 0]),
        b'S' => (4, [0b0111, 0b1000, 0b0110, 0b0001, 0b1110, 0]),
        b'T' => (3, [0b111, 0b010, 0b010, 0b010, 0b010, 0]),
        b'U' => (4, [0b1001, 0b1001, 0b1001, 0b1001, 0b0110, 0]),
        b'V' => (3, [0b101, 0b101, 0b101, 0b101, 0b010, 0]),
        b'W' => (5, [0b10001, 0b10001, 0b10101, 0b11011, 0b10001, 0]),
        b'X' => (3, [0b101, 0b101, 0b010, 0b101, 0b101, 0]),
        b'Y' => (3, [0b101, 0b101, 0b010, 0b010, 0b010, 0]),
        b'Z' => (3, [0b111, 0b001, 0b010, 0b100, 0b111, 0]),
        b'[' => (2, [0b11, 0b10, 0b10, 0b10, 0b11, 0]),
        b'\\' => (3, [0b100, 0b100, 0b010, 0b001, 0b001, 0]),
        b']' => (2, [0b11, 0b01, 0b01, 0b01, 0b11, 0]),
        b'^' => (3, [0b010, 0b101, 0, 0, 0, 0]),
        b'_' => (3, [0, 0, 0, 0, 0, 0b111]),
        b'`' => (2, [0b10, 0b01, 0, 0, 0, 0]),
        b'a' => (4, [0, 0b0110, 0b1001, 0b1001, 0b0111, 0]),
        b'b' => (3, [0b100, 0b110, 0b101, 0b101, 0b110, 0]),
        b'c' => (3, [0, 0b011, 0b100, 0b100, 0b011, 0]),
        b'd' => (3, [0b001, 0b011, 0b101, 0b101, 0b011, 0]),
        b'e' => (3, [0, 0b010, 0b111, 0b100, 0b011, 0]),
        b'f' => (3, [0b011, 0b010, 0b111, 0b010, 0b010, 0]),
        b'g' => (3, [0, 0b011, 0b101, 0b011, 0b001, 0b110]),
        b'h' => (3, [0b100, 0b110, 0b101, 0b101, 0b101, 0]),
        b'i' => (1, [0b1, 0, 0b1, 0b1, 0b1, 0]),
        b'j' => (2, [0b01, 0, 0b01, 0b01, 0b01, 0b10]),
        b'k' => (3, [0b100, 0b101, 0b110, 0b101, 0b101, 0]),
        b'l' => (1, [0b1, 0b1, 0b1, 0b1, 0b1, 0]),
        b'm' => (5, [0, 0b11010, 0b10101, 0b10101, 0b10101, 0]),
        b'n' => (3, [0, 0b110, 0b101, 0b101, 0b101, 0]),
        b'o' => (3, [0, 0b010, 0b101, 0b101, 0b010, 0]),
        b'p' => (3, [0, 0b110, 0b101, 0b110, 0b100, 0b100]),
        b'q' => (3, [0, 0b011, 0b101, 0b011, 0b001, 0b001]),
        b'r' => (3, [0, 0b101, 0b110, 0b100, 0b100, 0]),
        b's' => (3, [0, 0b011, 0b110, 0b001, 0b110, 0]),
        b't' => (3, [0b010, 0b111, 0b010, 0b010, 0b011, 0]),
        b'u' => (3, [0, 0b101, 0b101, 0b101, 0b011, 0]),
        b'v' => (3, [0, 0b101, 0b101, 0b101, 0b010, 0]),
        b'w' => (5, [0, 0b10001, 0b10101, 0b10101, 0b01010, 0]),
        b'x' => (3, [0, 0b101, 0b010, 0b010, 0b101, 0]),
        b'y' => (3, [0, 0b101, 0b101, 0b011, 0b001, 0b110]),
        b'z' => (3, [0, 0b111, 0b001, 0b010, 0b111, 0]),
        b'{' => (3, [0b011, 0b010, 0b100, 0b010, 0b011, 0]),
        b'|' => (1, [0b1, 0b1, 0b1, 0b1, 0b1, 0]),
        b'}' => (3, [0b110, 0b010, 0b001, 0b010, 0b110, 0]),
        b'~' => (4, [0, 0b0101, 0b1010, 0, 0, 0]),
        _ => (3, [0b111, 0b101, 0b101, 0b101, 0b111, 0]),
    }
}

/// Crisp proportional 5x7 ASCII glyph `(width, [8 rows])` with 7px cap height + 1px descender.
fn glyph_5x7(ch: u8) -> (i32, [u8; 8]) {
    match ch {
        b' ' => (2, [0; 8]),
        b'!' => (1, [0b1, 0b1, 0b1, 0b1, 0b1, 0, 0b1, 0]),
        b'"' => (3, [0b101, 0b101, 0b101, 0, 0, 0, 0, 0]),
        b'#' => (5, [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010, 0]),
        b'$' => (5, [0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100, 0]),
        b'%' => (5, [0b11001, 0b11010, 0b00100, 0b00100, 0b01011, 0b10011, 0, 0]),
        b'&' => (5, [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101, 0]),
        b'\'' => (1, [0b1, 0b1, 0, 0, 0, 0, 0, 0]),
        b'(' => (3, [0b001, 0b010, 0b100, 0b100, 0b100, 0b010, 0b001, 0]),
        b')' => (3, [0b100, 0b010, 0b001, 0b001, 0b001, 0b010, 0b100, 0]),
        b'*' => (5, [0, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0, 0]),
        b'+' => (5, [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0, 0]),
        b',' => (2, [0, 0, 0, 0, 0, 0b01, 0b01, 0b10]),
        b'-' => (4, [0, 0, 0, 0b1111, 0, 0, 0, 0]),
        b'.' => (1, [0, 0, 0, 0, 0, 0, 0b1, 0]),
        b'/' => (4, [0b0001, 0b0001, 0b0010, 0b0010, 0b0100, 0b1000, 0b1000, 0]),
        b'0' => (4, [0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110, 0]),
        b'1' => (3, [0b010, 0b110, 0b010, 0b010, 0b010, 0b010, 0b111, 0]),
        b'2' => (4, [0b0110, 0b1001, 0b0001, 0b0010, 0b0100, 0b1000, 0b1111, 0]),
        b'3' => (4, [0b1110, 0b0001, 0b0001, 0b0110, 0b0001, 0b0001, 0b1110, 0]),
        b'4' => (4, [0b0010, 0b0110, 0b1010, 0b1010, 0b1111, 0b0010, 0b0010, 0]),
        b'5' => (4, [0b1111, 0b1000, 0b1110, 0b0001, 0b0001, 0b1001, 0b0110, 0]),
        b'6' => (4, [0b0110, 0b1000, 0b1110, 0b1001, 0b1001, 0b1001, 0b0110, 0]),
        b'7' => (4, [0b1111, 0b0001, 0b0010, 0b0010, 0b0100, 0b0100, 0b0100, 0]),
        b'8' => (4, [0b0110, 0b1001, 0b1001, 0b0110, 0b1001, 0b1001, 0b0110, 0]),
        b'9' => (4, [0b0110, 0b1001, 0b1001, 0b0111, 0b0001, 0b0001, 0b0110, 0]),
        b':' => (1, [0, 0, 0b1, 0, 0, 0b1, 0, 0]),
        b';' => (2, [0, 0, 0b01, 0, 0, 0b01, 0b01, 0b10]),
        b'<' => (4, [0, 0b0001, 0b0010, 0b0100, 0b0010, 0b0001, 0, 0]),
        b'=' => (4, [0, 0, 0b1111, 0, 0b1111, 0, 0, 0]),
        b'>' => (4, [0, 0b1000, 0b0100, 0b0010, 0b0100, 0b1000, 0, 0]),
        b'?' => (4, [0b0110, 0b1001, 0b0001, 0b0010, 0b0100, 0, 0b0100, 0]),
        b'@' => (5, [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110, 0]),
        b'A' => (5, [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001, 0]),
        b'B' => (4, [0b1110, 0b1001, 0b1001, 0b1110, 0b1001, 0b1001, 0b1110, 0]),
        b'C' => (4, [0b0111, 0b1000, 0b1000, 0b1000, 0b1000, 0b1000, 0b0111, 0]),
        b'D' => (4, [0b1110, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b1110, 0]),
        b'E' => (4, [0b1111, 0b1000, 0b1000, 0b1110, 0b1000, 0b1000, 0b1111, 0]),
        b'F' => (4, [0b1111, 0b1000, 0b1000, 0b1110, 0b1000, 0b1000, 0b1000, 0]),
        b'G' => (5, [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110, 0]),
        b'H' => (4, [0b1001, 0b1001, 0b1001, 0b1111, 0b1001, 0b1001, 0b1001, 0]),
        b'I' => (3, [0b111, 0b010, 0b010, 0b010, 0b010, 0b010, 0b111, 0]),
        b'J' => (4, [0b0011, 0b0001, 0b0001, 0b0001, 0b1001, 0b1001, 0b0110, 0]),
        b'K' => (4, [0b1001, 0b1001, 0b1010, 0b1100, 0b1010, 0b1001, 0b1001, 0]),
        b'L' => (4, [0b1000, 0b1000, 0b1000, 0b1000, 0b1000, 0b1000, 0b1111, 0]),
        b'M' => (5, [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001, 0]),
        b'N' => (4, [0b1001, 0b1101, 0b1101, 0b1011, 0b1011, 0b1001, 0b1001, 0]),
        b'O' => (5, [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110, 0]),
        b'P' => (4, [0b1110, 0b1001, 0b1001, 0b1110, 0b1000, 0b1000, 0b1000, 0]),
        b'Q' => (5, [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101, 0]),
        b'R' => (4, [0b1110, 0b1001, 0b1001, 0b1110, 0b1010, 0b1001, 0b1001, 0]),
        b'S' => (4, [0b0111, 0b1000, 0b1000, 0b0110, 0b0001, 0b0001, 0b1110, 0]),
        b'T' => (5, [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0]),
        b'U' => (4, [0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110, 0]),
        b'V' => (5, [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0]),
        b'W' => (5, [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001, 0]),
        b'X' => (5, [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001, 0]),
        b'Y' => (5, [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100, 0]),
        b'Z' => (5, [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111, 0]),
        b'[' => (3, [0b111, 0b100, 0b100, 0b100, 0b100, 0b100, 0b111, 0]),
        b'\\' => (4, [0b1000, 0b1000, 0b0100, 0b0100, 0b0010, 0b0001, 0b0001, 0]),
        b']' => (3, [0b111, 0b001, 0b001, 0b001, 0b001, 0b001, 0b111, 0]),
        b'^' => (5, [0b00100, 0b01010, 0b10001, 0, 0, 0, 0, 0]),
        b'_' => (4, [0, 0, 0, 0, 0, 0, 0, 0b1111]),
        b'`' => (2, [0b10, 0b01, 0, 0, 0, 0, 0, 0]),
        b'a' => (4, [0, 0, 0b0110, 0b0001, 0b0111, 0b1001, 0b0111, 0]),
        b'b' => (4, [0b1000, 0b1000, 0b1110, 0b1001, 0b1001, 0b1001, 0b1110, 0]),
        b'c' => (4, [0, 0, 0b0111, 0b1000, 0b1000, 0b1000, 0b0111, 0]),
        b'd' => (4, [0b0001, 0b0001, 0b0111, 0b1001, 0b1001, 0b1001, 0b0111, 0]),
        b'e' => (4, [0, 0, 0b0110, 0b1001, 0b1111, 0b1000, 0b0111, 0]),
        b'f' => (3, [0b011, 0b010, 0b111, 0b010, 0b010, 0b010, 0b010, 0]),
        b'g' => (4, [0, 0, 0b0111, 0b1001, 0b1001, 0b0111, 0b0001, 0b0110]),
        b'h' => (4, [0b1000, 0b1000, 0b1110, 0b1001, 0b1001, 0b1001, 0b1001, 0]),
        b'i' => (1, [0b1, 0, 0b1, 0b1, 0b1, 0b1, 0b1, 0]),
        b'j' => (3, [0b001, 0, 0b001, 0b001, 0b001, 0b001, 0b101, 0b010]),
        b'k' => (4, [0b1000, 0b1000, 0b1001, 0b1010, 0b1100, 0b1010, 0b1001, 0]),
        b'l' => (2, [0b10, 0b10, 0b10, 0b10, 0b10, 0b10, 0b01, 0]),
        b'm' => (5, [0, 0, 0b11010, 0b10101, 0b10101, 0b10101, 0b10101, 0]),
        b'n' => (4, [0, 0, 0b1110, 0b1001, 0b1001, 0b1001, 0b1001, 0]),
        b'o' => (4, [0, 0, 0b0110, 0b1001, 0b1001, 0b1001, 0b0110, 0]),
        b'p' => (4, [0, 0, 0b1110, 0b1001, 0b1001, 0b1110, 0b1000, 0b1000]),
        b'q' => (4, [0, 0, 0b0111, 0b1001, 0b1001, 0b0111, 0b0001, 0b0001]),
        b'r' => (3, [0, 0, 0b101, 0b110, 0b100, 0b100, 0b100, 0]),
        b's' => (4, [0, 0, 0b0111, 0b1000, 0b0110, 0b0001, 0b1110, 0]),
        b't' => (3, [0b010, 0b010, 0b111, 0b010, 0b010, 0b010, 0b001, 0]),
        b'u' => (4, [0, 0, 0b1001, 0b1001, 0b1001, 0b1001, 0b0111, 0]),
        b'v' => (4, [0, 0, 0b1001, 0b1001, 0b1001, 0b0110, 0b0110, 0]),
        b'w' => (5, [0, 0, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010, 0]),
        b'x' => (4, [0, 0, 0b1001, 0b0110, 0b0110, 0b1001, 0b1001, 0]),
        b'y' => (4, [0, 0, 0b1001, 0b1001, 0b1001, 0b0111, 0b0001, 0b0110]),
        b'z' => (4, [0, 0, 0b1111, 0b0010, 0b0100, 0b1000, 0b1111, 0]),
        b'{' => (3, [0b011, 0b010, 0b010, 0b100, 0b010, 0b010, 0b011, 0]),
        b'|' => (1, [0b1, 0b1, 0b1, 0b1, 0b1, 0b1, 0b1, 0]),
        b'}' => (3, [0b110, 0b010, 0b010, 0b001, 0b010, 0b010, 0b110, 0]),
        b'~' => (5, [0, 0, 0b01001, 0b10110, 0, 0, 0, 0]),
        _ => (4, [0b1111, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b1111, 0]),
    }
}

#[inline]
fn compact_char_advance(size: CompactFontSize, ch: char) -> i32 {
    let b = if (ch as u32) >= 0x20 && (ch as u32) <= 0x7E {
        ch as u8
    } else {
        b'?'
    };
    let w = match size {
        CompactFontSize::Compact4x6 => glyph_4x6(b).0,
        CompactFontSize::Medium5x7 => glyph_5x7(b).0,
    };
    w + 1
}

/// Measure exact pixel width of `text` in `size` (no trailing inter-glyph space).
pub fn measure_compact_text(size: CompactFontSize, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let mut total = 0i32;
    for ch in text.chars() {
        total += compact_char_advance(size, ch);
    }
    (total - 1).max(0)
}

/// Truncate `text` to fit strictly inside `max_w` pixels in `size`, appending `...` when trimmed.
pub fn fit_compact_ellipsis(size: CompactFontSize, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if measure_compact_text(size, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = measure_compact_text(size, ell);
    if ell_w > max_w {
        // Ultra-narrow box (e.g. tiny avatar): fit as many full chars as possible with no mid-glyph cut
        let mut out = String::new();
        for ch in text.chars() {
            out.push(ch);
            if measure_compact_text(size, &out) > max_w {
                out.pop();
                break;
            }
        }
        return out;
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        let cand_w = measure_compact_text(size, &out) + 1 + ell_w;
        if cand_w > max_w {
            out.pop();
            break;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

/// Draw crisp proportional compact bitmap text strictly inside `(x..x+max_w)` with zero soft-float.
#[allow(clippy::too_many_arguments)]
pub fn draw_compact_text<T: PixelTarget>(
    target: &mut T,
    size: CompactFontSize,
    x: i32,
    y: i32,
    max_w: i32,
    text: &str,
    color: ColorRgba,
    opacity_pct: u8,
) {
    if text.is_empty() || opacity_pct == 0 || max_w <= 0 {
        return;
    }
    let eff_a = ((color.a as u32 * opacity_pct as u32) / 100).min(255) as u8;
    if eff_a == 0 {
        return;
    }
    let right_limit = x + max_w;
    let mut pen_x = x;

    for ch in text.chars() {
        let b = if (ch as u32) >= 0x20 && (ch as u32) <= 0x7E {
            ch as u8
        } else {
            b'?'
        };
        match size {
            CompactFontSize::Compact4x6 => {
                let (gw, rows) = glyph_4x6(b);
                if pen_x + gw > right_limit {
                    break;
                }
                for (gy, &bits) in rows.iter().enumerate() {
                    if bits == 0 {
                        continue;
                    }
                    for gx in 0..gw {
                        let mask = 1u8 << ((gw - 1 - gx) as u32);
                        if (bits & mask) != 0 {
                            target.blend_px(pen_x + gx, y + gy as i32, color.r, color.g, color.b, eff_a);
                        }
                    }
                }
                pen_x += gw + 1;
            }
            CompactFontSize::Medium5x7 => {
                let (gw, rows) = glyph_5x7(b);
                if pen_x + gw > right_limit {
                    break;
                }
                for (gy, &bits) in rows.iter().enumerate() {
                    if bits == 0 {
                        continue;
                    }
                    for gx in 0..gw {
                        let mask = 1u8 << ((gw - 1 - gx) as u32);
                        if (bits & mask) != 0 {
                            target.blend_px(pen_x + gx, y + gy as i32, color.r, color.g, color.b, eff_a);
                        }
                    }
                }
                pen_x += gw + 1;
            }
        }
    }
}

/// Bitmap text rendering for PNG export & compact canvas zoom scales.
/// Uses crisp proportional 4x6 / 5x7 glyphs for small sizes (`font_size < 10.5`) and `Font8x16` above.
#[allow(clippy::too_many_arguments)]
pub fn draw_bitmap_text<T: PixelTarget>(
    target: &mut T,
    x: i32,
    y: i32,
    max_w: i32,
    font_size: f32,
    text: &str,
    color: ColorRgba,
    centered: bool,
    opacity_pct: u8,
) {
    if text.is_empty() || opacity_pct == 0 || max_w <= 2 {
        return;
    }
    if font_size < 10.5 && text.is_ascii() {
        let size = if font_size < 7.5 {
            CompactFontSize::Compact4x6
        } else {
            CompactFontSize::Medium5x7
        };
        let fitted = fit_compact_ellipsis(size, text, max_w);
        let tw = measure_compact_text(size, &fitted);
        let pen_x = if centered {
            x + ((max_w - tw) / 2).max(0)
        } else {
            x
        };
        draw_compact_text(target, size, pen_x, y, max_w, &fitted, color, opacity_pct);
        return;
    }

    let font = Font8x16::embedded();
    let scale = (font_size / 14.0).clamp(0.65, 3.0);
    let gw = libm::roundf(8.0 * scale).max(5.0) as i32;
    let gh = libm::roundf(16.0 * scale).max(9.0) as i32;
    let eff_a = ((color.a as u32 * opacity_pct as u32) / 100).min(255) as u8;
    if eff_a == 0 {
        return;
    }

    let max_chars = (max_w / gw.max(1)).max(0) as usize;
    let char_count = text.chars().count();
    let fitted: String = if char_count <= max_chars {
        String::from(text)
    } else if max_chars >= 4 {
        let mut s: String = text.chars().take(max_chars - 3).collect();
        s.push_str("...");
        s
    } else {
        text.chars().take(max_chars).collect()
    };

    let total_w = (fitted.chars().count() as i32) * gw;
    let mut pen_x = if centered {
        x + ((max_w - total_w) / 2).max(0)
    } else {
        x
    };
    let right_limit = x + max_w;

    for ch in fitted.chars() {
        if pen_x + gw > right_limit {
            break;
        }
        let code = ch as u32;
        if (0x20..=0x7E).contains(&code) {
            let rows = font.glyph(code as u8);
            for gy in 0..gh {
                let sy = ((gy * 16) / gh).clamp(0, 15) as usize;
                let bits = rows[sy];
                if bits == 0 {
                    continue;
                }
                for gx in 0..gw {
                    let sx = ((gx * 8) / gw).clamp(0, 7);
                    if (bits & (0x80 >> sx)) != 0 {
                        target.blend_px(pen_x + gx, y + gy, color.r, color.g, color.b, eff_a);
                    }
                }
            }
            pen_x += gw;
        } else if ch == ' ' {
            pen_x += gw;
        } else {
            let bw = (gw * 5) / 4;
            let bh = (gh * 3) / 4;
            let by = y + gh / 8;
            let h = code.wrapping_mul(2654435761);
            for dy in 0..bh {
                for dx in 0..bw {
                    let edge = dx == 0 || dx + 1 == bw || dy == 0 || dy + 1 == bh;
                    let mid_h = (h & 1 != 0) && dy == bh / 2;
                    let mid_v = (h & 2 != 0) && dx == bw / 2;
                    if edge || mid_h || mid_v {
                        target.blend_px(pen_x + dx, by + dy, color.r, color.g, color.b, eff_a);
                    }
                }
            }
            pen_x += bw + 1;
        }
    }
}

/// Render a single `UiNode` box (shape + shadow + stroke, optionally bitmap text for PNG).
pub fn render_node_box<T: PixelTarget>(
    target: &mut T,
    nodes: &[UiNode],
    node: &UiNode,
    xf: CanvasXform,
    draw_text: bool,
) {
    let Some(wr) = node_world_rect(nodes, node.id) else {
        return;
    };
    let sx = libm::roundf(xf.map_x(wr.x as f32)) as i32;
    let sy = libm::roundf(xf.map_y(wr.y as f32)) as i32;
    let sw = libm::roundf((wr.w as f32) * xf.scale).max(2.0) as i32;
    let sh = libm::roundf((wr.h as f32) * xf.scale).max(2.0) as i32;

    let rad = match node.kind {
        NodeKind::Avatar | NodeKind::Badge => (sw.min(sh) as f32) * 0.5,
        _ => (node.radius as f32) * xf.scale,
    };

    if node.shadow && node.fill.a > 0 {
        draw_soft_shadow(target, sx, sy, sw, sh, rad, xf.scale);
    }

    let stroke = node
        .stroke
        .filter(|c| c.a > 0 && node.stroke_width > 0)
        .map(|c| (c, ((node.stroke_width as f32) * xf.scale).max(1.0)));

    if node.kind != NodeKind::Text || node.fill.a > 0 || stroke.is_some() {
        draw_rounded_box(target, sx, sy, sw, sh, rad, node.fill, stroke, node.opacity);
    }

    if draw_text && !node.text.is_empty() {
        let centered = matches!(node.kind, NodeKind::Button | NodeKind::Avatar | NodeKind::Badge);
        let pad_x = match node.kind {
            NodeKind::Avatar => 1,
            NodeKind::Badge => 2,
            NodeKind::Text => 1,
            NodeKind::Button => (4.0 * xf.scale).max(2.0) as i32,
            _ => (12.0 * xf.scale).max(4.0) as i32,
        };
        let fs = (node.font_size as f32 * xf.scale).clamp(5.0, 28.0);
        let gh = if fs < 7.5 && node.text.is_ascii() {
            CompactFontSize::Compact4x6.height()
        } else if fs < 10.5 && node.text.is_ascii() {
            CompactFontSize::Medium5x7.height()
        } else {
            libm::roundf(16.0 * (fs / 14.0).clamp(0.65, 3.0)) as i32
        };
        let ty = if sh > gh {
            sy + ((sh - gh) / 2).max(1)
        } else {
            sy
        };
        draw_bitmap_text(
            target,
            sx + pad_x,
            ty,
            (sw - pad_x * 2).max(2),
            fs,
            &node.text,
            node.text_color,
            centered,
            node.opacity,
        );
    }
}

/// Render the entire canvas (all visible screens + elements + prototype flows) to an `RgbaImage`.
pub fn render_canvas_image(nodes: &[UiNode], canvas_dark: bool, show_flows: bool) -> Option<RgbaImage> {
    let (ox, oy, cw, ch) = canvas_bounds(nodes);
    let max_dim = 1600.0f32;
    let scale = (max_dim / (cw.max(1) as f32))
        .min(max_dim / (ch.max(1) as f32))
        .min(1.0)
        .max(0.35);
    let img_w = libm::roundf((cw as f32) * scale).clamp(320.0, 1600.0) as u32;
    let img_h = libm::roundf((ch as f32) * scale).clamp(240.0, 1600.0) as u32;
    let bg = if canvas_dark {
        ColorRgba::from_hex(0x0F172A)
    } else {
        ColorRgba::from_hex(0xE2E8F0)
    };
    let mut img = RgbaImage::new(img_w, img_h, bg.to_rgba_u32())?;
    let xf = CanvasXform {
        ox: -(ox as f32) * scale,
        oy: -(oy as f32) * scale,
        scale,
    };

    // Subtle dot grid
    let dot_col = if canvas_dark {
        ColorRgba::rgba(51, 65, 85, 160)
    } else {
        ColorRgba::rgba(148, 163, 184, 150)
    };
    let step = (24.0 * scale).max(12.0) as i32;
    let mut gy = step;
    while gy < img_h as i32 {
        let mut gx = step;
        while gx < img_w as i32 {
            img.blend_px(gx, gy, dot_col.r, dot_col.g, dot_col.b, dot_col.a);
            gx += step;
        }
        gy += step;
    }

    // Painter's order traversal per top-level screen frame
    let screens: Vec<u32> = nodes
        .iter()
        .filter(|n| n.is_top_frame() && n.visible)
        .map(|n| n.id)
        .collect();

    for sid in screens {
        if let Some(scr) = nodes.iter().find(|n| n.id == sid) {
            let hx = libm::roundf(xf.map_x(scr.x as f32)) as i32;
            let hy = libm::roundf(xf.map_y((scr.y - 22) as f32)) as i32;
            let hcol = if canvas_dark {
                ColorRgba::from_hex(0x94A3B8)
            } else {
                ColorRgba::from_hex(0x334155)
            };
            draw_bitmap_text(&mut img, hx, hy, (scr.w as f32 * scale) as i32, 13.0 * scale, &scr.name, hcol, false, 100);
        }

        let mut stack: Vec<u32> = Vec::new();
        stack.push(sid);
        while let Some(nid) = stack.pop() {
            let Some(n) = nodes.iter().find(|x| x.id == nid && x.visible) else {
                continue;
            };
            render_node_box(&mut img, nodes, n, xf, true);
            let children: Vec<u32> = nodes
                .iter()
                .filter(|c| c.parent_id == Some(n.id) && c.visible)
                .map(|c| c.id)
                .collect();
            for cid in children.into_iter().rev() {
                stack.push(cid);
            }
        }
    }

    // Cyan prototype flow connectors (skip implicit history-back buttons to avoid crossing clutter)
    if show_flows {
        let mut flow_idx = 0i32;
        for n in nodes.iter().filter(|n| n.visible && !n.link_back && n.link_target.is_some()) {
            let Some(tid) = n.link_target else { continue };
            let Some(src) = node_world_rect(nodes, n.id) else { continue };
            let Some(dst) = node_world_rect(nodes, tid) else { continue };
            let forward = dst.cx() >= src.cx();
            let x0 = xf.map_x(if forward { src.right() as f32 } else { src.x as f32 });
            let y0 = xf.map_y(src.cy() as f32);
            let x1 = xf.map_x(if forward { dst.x as f32 } else { dst.right() as f32 });
            let y1_target = if (dst.cx() - src.cx()).abs() > 500 {
                dst.y + dst.h - 60 - (flow_idx % 3) * 28
            } else {
                (src.cy()).clamp(dst.y + 72, dst.y + dst.h - 64)
            };
            let y1 = xf.map_y(y1_target as f32);
            draw_flow_arrow(&mut img, x0, y0, x1, y1, scale, false);
            flow_idx += 1;
        }
    }

    Some(img)
}

/// Render and encode the canvas as standard RGBA PNG bytes.
pub fn render_png_bytes(nodes: &[UiNode], canvas_dark: bool, show_flows: bool) -> Option<Vec<u8>> {
    let img = render_canvas_image(nodes, canvas_dark, show_flows)?;
    Some(encode_png(&img))
}
