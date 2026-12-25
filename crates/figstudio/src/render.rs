//! FigStudio Pro — Pure-Rust heap-safe 2D UI rasterizer (`no_std + alloc`).
//! Renders frames, rounded cards, drop shadows, avatars, pills, typography, and
//! cyan cubic-Bezier prototype flow connectors identically to `RgbaImage` (PNG export)
//! and to `gui_core::SurfaceMut` (live bare-metal FreeModOS viewport).

use alloc::vec::Vec;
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

/// Signed distance to a rounded rectangle centered at `(cx, cy)` with half-size `(hx, hy)` and radius `r`.
#[inline]
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = libm::fabsf(px - cx) - hx + r;
    let qy = libm::fabsf(py - cy) - hy + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    libm::sqrtf(ox * ox + oy * oy) + qx.max(qy).min(0.0) - r
}

/// Fill an anti-aliased rounded rectangle with optional border.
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

    let hx = (w as f32) * 0.5;
    let hy = (h as f32) * 0.5;
    let cx = (x as f32) + hx;
    let cy = (y as f32) + hy;
    let r = radius.clamp(0.0, hx.min(hy));
    let sw = stroke.map(|(_, s)| s.max(0.0)).unwrap_or(0.0);
    let fill_a_base = (fill.a as u32 * opacity_pct as u32) / 100;
    let stroke_a_base = stroke
        .map(|(sc, _)| (sc.a as u32 * opacity_pct as u32) / 100)
        .unwrap_or(0);

    // Fast integer interior bounds: skip expensive soft-float `sd_round_rect` (`sqrtf`) on all
    // non-corner interior pixels (250x speedup on bare-metal `x86_64-unknown-none`).
    let margin = (r + sw + 2.0) as i32;
    let edge_m = (sw + 2.0) as i32;
    let ix0 = x + margin;
    let ix1 = x + w - margin;
    let iy0 = y + margin;
    let iy1 = y + h - margin;
    let ex0 = x + edge_m;
    let ex1 = x + w - edge_m;
    let ey0 = y + edge_m;
    let ey1 = y + h - edge_m;
    let fill_a_u8 = fill_a_base.min(255) as u8;

    for py in y0..=y1 {
        let in_mid_y = py >= iy0 && py < iy1;
        let in_edge_y = py >= ey0 && py < ey1;
        let fy = (py as f32) + 0.5;
        for px in x0..=x1 {
            // Fast path: guaranteed interior pixel (either middle vertical strip or middle horizontal strip)
            if (in_mid_y && px >= ex0 && px < ex1) || (in_edge_y && px >= ix0 && px < ix1) {
                if fill_a_u8 > 0 {
                    target.blend_px(px, py, fill.r, fill.g, fill.b, fill_a_u8);
                }
                continue;
            }
            let fx = (px as f32) + 0.5;
            let d = sd_round_rect(fx, fy, cx, cy, hx, hy, r);
            if d > 1.0 {
                continue;
            }
            let outer_cov = (0.5 - d).clamp(0.0, 1.0);
            if outer_cov <= 0.01 {
                continue;
            }

            if let Some((sc, _)) = stroke {
                if sw > 0.05 && stroke_a_base > 0 {
                    let inner_d = d + sw;
                    if inner_d > -0.5 {
                        // Border band
                        let border_cov = outer_cov.min((inner_d + 0.5).clamp(0.0, 1.0));
                        let fill_cov = outer_cov - border_cov;
                        if fill_cov > 0.01 && fill_a_base > 0 {
                            let fa = libm::roundf(fill_a_base as f32 * fill_cov) as u8;
                            target.blend_px(px, py, fill.r, fill.g, fill.b, fa);
                        }
                        if border_cov > 0.01 {
                            let sa = libm::roundf(stroke_a_base as f32 * border_cov) as u8;
                            target.blend_px(px, py, sc.r, sc.g, sc.b, sa);
                        }
                        continue;
                    }
                }
            }

            if fill_a_base > 0 {
                let fa = libm::roundf(fill_a_base as f32 * outer_cov) as u8;
                target.blend_px(px, py, fill.r, fill.g, fill.b, fa);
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

/// Draw an anti-aliased line segment between `(x0, y0)` and `(x1, y1)`.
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
    let half = (width * 0.5).max(0.6);
    let pad = libm::ceilf(half + 1.5) as i32;
    let min_x = (libm::floorf(x0.min(x1)) as i32 - pad).max(0);
    let max_x = (libm::ceilf(x0.max(x1)) as i32 + pad).min(target.width() - 1);
    let min_y = (libm::floorf(y0.min(y1)) as i32 - pad).max(0);
    let max_y = (libm::ceilf(y0.max(y1)) as i32 + pad).min(target.height() - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let vx = x1 - x0;
    let vy = y1 - y0;
    let len2 = vx * vx + vy * vy;

    for py in min_y..=max_y {
        let fy = (py as f32) + 0.5;
        for px in min_x..=max_x {
            let fx = (px as f32) + 0.5;
            let t = if len2 < 1e-6 {
                0.0
            } else {
                (((fx - x0) * vx + (fy - y0) * vy) / len2).clamp(0.0, 1.0)
            };
            let cx = x0 + vx * t;
            let cy = y0 + vy * t;
            let dist = libm::sqrtf((fx - cx) * (fx - cx) + (fy - cy) * (fy - cy));
            let cov = (half + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.02 {
                let a = libm::roundf((color.a as f32) * cov) as u8;
                target.blend_px(px, py, color.r, color.g, color.b, a);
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

    let steps = 24usize;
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

/// Bitmap text rendering for PNG export (uses embedded `gui_core::Font8x16`).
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
    if text.is_empty() || opacity_pct == 0 || max_w <= 4 {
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

    let char_count = text.chars().count() as i32;
    let total_w = char_count * gw;
    let mut pen_x = if centered {
        x + ((max_w - total_w) / 2).max(0)
    } else {
        x
    };
    let right_limit = x + max_w;

    for ch in text.chars() {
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
            // Deterministic glyph box for non-ASCII / Korean chars in bitmap PNG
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
        let pad_x = if centered {
            (4.0 * xf.scale) as i32
        } else if node.kind == NodeKind::Text {
            2
        } else {
            (12.0 * xf.scale).max(4.0) as i32
        };
        let fs = (node.font_size as f32 * xf.scale).clamp(9.0, 28.0);
        let gh = libm::roundf(16.0 * (fs / 14.0).clamp(0.65, 3.0)) as i32;
        let ty = sy + (sh - gh) / 2;
        draw_bitmap_text(
            target,
            sx + pad_x,
            ty,
            (sw - pad_x * 2).max(8),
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
