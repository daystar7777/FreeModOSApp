//! Pure `no_std + alloc` zero-float image, annotation, codec, and studio engine for SnapNote.
//! Compiles identically for host `cargo test` and bare-metal `x86_64-unknown-none`.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;

use crate::layout::{
    BrowseDir, SidebarTab, StrokeWidth, TemplateKind, ToolKind, SIDEBAR_VISIBLE_ROWS,
};

pub const DEFAULT_CANVAS_W: u32 = 560;
pub const DEFAULT_CANVAS_H: u32 = 360;
pub const MAX_IMAGE_DIM: u32 = 2048;
pub const MAX_UNDO: usize = 64;
pub const ZOOM_LEVELS: [i32; 5] = [50, 75, 100, 150, 200];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteSwatch {
    pub name: &'static str,
    pub rgb: u32,
}

pub const PALETTE: [PaletteSwatch; 8] = [
    PaletteSwatch { name: "Rose", rgb: 0xF43F5E },
    PaletteSwatch { name: "Amber", rgb: 0xF59E0B },
    PaletteSwatch { name: "Emerald", rgb: 0x10B981 },
    PaletteSwatch { name: "Cyan", rgb: 0x38BDF8 },
    PaletteSwatch { name: "Violet", rgb: 0xA78BFA },
    PaletteSwatch { name: "White", rgb: 0xF8FAFC },
    PaletteSwatch { name: "Ink", rgb: 0x0F172A },
    PaletteSwatch { name: "Lime", rgb: 0xA3E635 },
];

pub fn color_name_for_rgb(rgb: u32) -> &'static str {
    for sw in &PALETTE {
        if sw.rgb == (rgb & 0x00FF_FFFF) {
            return sw.name;
        }
    }
    "Custom"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedactStyle {
    Mosaic,
    Solid,
}

impl RedactStyle {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Mosaic => Self::Solid,
            Self::Solid => Self::Mosaic,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mosaic => "Mosaic",
            Self::Solid => "Solid",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Mosaic => "mosaic",
            Self::Solid => "solid",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s {
            "mosaic" => Some(Self::Mosaic),
            "solid" => Some(Self::Solid),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationKind {
    Arrow { x0: i32, y0: i32, x1: i32, y1: i32 },
    Rect { x0: i32, y0: i32, x1: i32, y1: i32, filled: bool },
    Highlight { x0: i32, y0: i32, x1: i32, y1: i32 },
    Pen { points: Vec<(i32, i32)> },
    Redact { x0: i32, y0: i32, x1: i32, y1: i32, style: RedactStyle },
    Step { x: i32, y: i32, number: u32 },
    Line { x0: i32, y0: i32, x1: i32, y1: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    pub id: u32,
    pub kind: AnnotationKind,
    pub color: u32,
    pub thickness: i32,
}

impl Annotation {
    pub fn bounds(&self) -> Rect {
        match &self.kind {
            AnnotationKind::Arrow { x0, y0, x1, y1 }
            | AnnotationKind::Line { x0, y0, x1, y1 } => {
                let pad = self.thickness + 8;
                Rect::new(
                    (*x0).min(*x1) - pad,
                    (*y0).min(*y1) - pad,
                    (*x0).max(*x1) + pad + 1,
                    (*y0).max(*y1) + pad + 1,
                )
            }
            AnnotationKind::Rect { x0, y0, x1, y1, .. }
            | AnnotationKind::Highlight { x0, y0, x1, y1 }
            | AnnotationKind::Redact { x0, y0, x1, y1, .. } => Rect::new(
                (*x0).min(*x1),
                (*y0).min(*y1),
                (*x0).max(*x1) + 1,
                (*y0).max(*y1) + 1,
            ),
            AnnotationKind::Pen { points } => {
                if points.is_empty() {
                    return Rect::EMPTY;
                }
                let mut min_x = i32::MAX;
                let mut min_y = i32::MAX;
                let mut max_x = i32::MIN;
                let mut max_y = i32::MIN;
                for &(px, py) in points {
                    if px < min_x { min_x = px; }
                    if py < min_y { min_y = py; }
                    if px > max_x { max_x = px; }
                    if py > max_y { max_y = py; }
                }
                let pad = self.thickness + 2;
                Rect::new(min_x - pad, min_y - pad, max_x + pad + 1, max_y + pad + 1)
            }
            AnnotationKind::Step { x, y, .. } => {
                let r = step_radius(self.thickness) + 2;
                Rect::new(x - r, y - r, x + r + 1, y + r + 1)
            }
        }
    }

    pub fn summary(&self) -> String {
        match &self.kind {
            AnnotationKind::Arrow { x0, y0, x1, y1 } => {
                format!("Arrow {}x{}", (x1 - x0).abs(), (y1 - y0).abs())
            }
            AnnotationKind::Rect { x0, y0, x1, y1, filled } => {
                let tag = if *filled { "Box" } else { "Rect" };
                format!("{tag} {}x{}", (x1 - x0).abs(), (y1 - y0).abs())
            }
            AnnotationKind::Highlight { x0, y0, x1, y1 } => {
                format!("HiLite {}x{}", (x1 - x0).abs(), (y1 - y0).abs())
            }
            AnnotationKind::Pen { points } => format!("Pen ({} pts)", points.len()),
            AnnotationKind::Redact { style, .. } => format!("Redact {}", style.label()),
            AnnotationKind::Step { number, .. } => format!("Step #{number}"),
            AnnotationKind::Line { x0, y0, x1, y1 } => {
                let dx = i64::from(x1 - x0);
                let dy = i64::from(y1 - y0);
                let len = (dx * dx + dy * dy).isqrt();
                format!("Line {len}px")
            }
        }
    }

    pub fn dimension_readout(&self) -> Option<String> {
        match &self.kind {
            AnnotationKind::Rect { x0, y0, x1, y1, .. }
            | AnnotationKind::Highlight { x0, y0, x1, y1 }
            | AnnotationKind::Redact { x0, y0, x1, y1, .. } => {
                Some(format!("{} x {} px", (x1 - x0).abs(), (y1 - y0).abs()))
            }
            AnnotationKind::Arrow { x0, y0, x1, y1 }
            | AnnotationKind::Line { x0, y0, x1, y1 } => {
                let dx = (x1 - x0).abs();
                let dy = (y1 - y0).abs();
                let dist = (i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)).isqrt();
                Some(format!("{dist} px ({dx}x{dy})"))
            }
            AnnotationKind::Step { number, .. } => Some(format!("Step #{number}")),
            AnnotationKind::Pen { points } => Some(format!("{} pts", points.len())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_ppm: bool,
}

/// Top-down 0x00RRGGBB pixel buffer matching `gui_core::bitmap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

#[inline]
pub const fn rgb_pack(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub const fn rgb_unpack(px: u32) -> (u8, u8, u8) {
    (((px >> 16) & 0xFF) as u8, ((px >> 8) & 0xFF) as u8, (px & 0xFF) as u8)
}

#[inline]
const fn div255(v: u32) -> u32 {
    let t = v + 128;
    (t + (t >> 8)) >> 8
}

#[inline]
pub const fn blend_rgb(dst: u32, src: u32, alpha: u8) -> u32 {
    if alpha == 0 {
        return dst;
    }
    if alpha == 255 {
        return src & 0x00FF_FFFF;
    }
    let (dr, dg, db) = rgb_unpack(dst);
    let (sr, sg, sb) = rgb_unpack(src);
    let a = alpha as u32;
    let inv = 255 - a;
    let r = div255(sr as u32 * a + dr as u32 * inv) as u8;
    let g = div255(sg as u32 * a + dg as u32 * inv) as u8;
    let b = div255(sb as u32 * a + db as u32 * inv) as u8;
    rgb_pack(r, g, b)
}

#[inline]
const fn step_radius(thickness: i32) -> i32 {
    match thickness {
        0..=2 => 11,
        3..=5 => 13,
        _ => 16,
    }
}

impl CanvasImage {
    pub fn new(width: u32, height: u32, fill: u32) -> Self {
        let w = width.clamp(1, MAX_IMAGE_DIM);
        let h = height.clamp(1, MAX_IMAGE_DIM);
        let pixels = vec![fill & 0x00FF_FFFF; (w as usize) * (h as usize)];
        Self { width: w, height: h, pixels }
    }

    #[cfg(test)]
    #[inline]
    pub fn get_px(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return 0;
        }
        self.pixels[(y as usize) * (self.width as usize) + (x as usize)]
    }

    #[inline]
    pub fn put_px(&mut self, x: i32, y: i32, color: u32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        self.pixels[(y as usize) * (self.width as usize) + (x as usize)] = color & 0x00FF_FFFF;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width as i32);
        let y1 = y.saturating_add(h).min(self.height as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let c = color & 0x00FF_FFFF;
        for py in y0..y1 {
            let row = (py as usize) * (self.width as usize);
            self.pixels[row + (x0 as usize)..row + (x1 as usize)].fill(c);
        }
    }

    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32, alpha: u8) {
        if w <= 0 || h <= 0 || alpha == 0 {
            return;
        }
        if alpha == 255 {
            self.fill_rect(x, y, w, h, color);
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width as i32);
        let y1 = y.saturating_add(h).min(self.height as i32);
        for py in y0..y1 {
            let row = (py as usize) * (self.width as usize);
            for px in x0..x1 {
                let idx = row + (px as usize);
                self.pixels[idx] = blend_rgb(self.pixels[idx], color, alpha);
            }
        }
    }

    pub fn draw_rect_outline(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, color: u32) {
        let lx = x0.min(x1);
        let rx = x0.max(x1);
        let ty = y0.min(y1);
        let by = y0.max(y1);
        let w = (rx - lx + 1).max(1);
        let h = (by - ty + 1).max(1);
        let t = thickness.max(1).min(w).min(h);
        self.fill_rect(lx, ty, w, t, color);
        self.fill_rect(lx, by - t + 1, w, t, color);
        self.fill_rect(lx, ty, t, h, color);
        self.fill_rect(rx - t + 1, ty, t, h, color);
    }

    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, color: u32) {
        if r <= 0 {
            self.put_px(cx, cy, color);
            return;
        }
        let r2 = i64::from(r) * i64::from(r);
        let y0 = (cy - r).max(0);
        let y1 = (cy + r).min(self.height as i32 - 1);
        let c = color & 0x00FF_FFFF;
        for py in y0..=y1 {
            let dy = i64::from(py - cy);
            let dx = (r2 - dy * dy).isqrt() as i32;
            let x0 = (cx - dx).max(0);
            let x1 = (cx + dx).min(self.width as i32 - 1);
            if x0 <= x1 {
                let row = (py as usize) * (self.width as usize);
                self.pixels[row + (x0 as usize)..=row + (x1 as usize)].fill(c);
            }
        }
    }

    pub fn fill_circle_alpha(&mut self, cx: i32, cy: i32, r: i32, color: u32, alpha: u8) {
        if r <= 0 || alpha == 0 {
            return;
        }
        let r2 = i64::from(r) * i64::from(r);
        let y0 = (cy - r).max(0);
        let y1 = (cy + r).min(self.height as i32 - 1);
        for py in y0..=y1 {
            let dy = i64::from(py - cy);
            let dx = (r2 - dy * dy).isqrt() as i32;
            let x0 = (cx - dx).max(0);
            let x1 = (cx + dx).min(self.width as i32 - 1);
            let row = (py as usize) * (self.width as usize);
            for px in x0..=x1 {
                let idx = row + (px as usize);
                self.pixels[idx] = blend_rgb(self.pixels[idx], color, alpha);
            }
        }
    }

    pub fn draw_thick_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, color: u32) {
        let r = (thickness / 2).max(0);
        let mut x = x0;
        let mut y = y0;
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            if r == 0 {
                self.put_px(x, y, color);
            } else {
                self.fill_circle(x, y, r, color);
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = err * 2;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    fn fill_triangle(&mut self, a: (i32, i32), b: (i32, i32), c: (i32, i32), color: u32) {
        let min_x = a.0.min(b.0).min(c.0).max(0);
        let max_x = a.0.max(b.0).max(c.0).min(self.width as i32 - 1);
        let min_y = a.1.min(b.1).min(c.1).max(0);
        let max_y = a.1.max(b.1).max(c.1).min(self.height as i32 - 1);
        let edge = |p0: (i32, i32), p1: (i32, i32), q: (i32, i32)| -> i64 {
            i64::from(q.0 - p0.0) * i64::from(p1.1 - p0.1)
                - i64::from(q.1 - p0.1) * i64::from(p1.0 - p0.0)
        };
        let area = edge(a, b, c);
        if area == 0 {
            return;
        }
        let col = color & 0x00FF_FFFF;
        for py in min_y..=max_y {
            let row = (py as usize) * (self.width as usize);
            for px in min_x..=max_x {
                let p = (px, py);
                let w0 = edge(b, c, p);
                let w1 = edge(c, a, p);
                let w2 = edge(a, b, p);
                let inside = if area > 0 {
                    w0 >= 0 && w1 >= 0 && w2 >= 0
                } else {
                    w0 <= 0 && w1 <= 0 && w2 <= 0
                };
                if inside {
                    self.pixels[row + (px as usize)] = col;
                }
            }
        }
    }

    pub fn draw_arrow(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, color: u32) {
        let dx = i64::from(x1 - x0);
        let dy = i64::from(y1 - y0);
        let len = (dx * dx + dy * dy).isqrt();
        if len < 2 {
            self.fill_circle(x0, y0, thickness.max(2), color);
            return;
        }
        let head_len = i64::from((thickness * 3 + 10).min(28)).min(len.max(6));
        let head_half_w = i64::from((thickness * 2 + 5).min(18));
        // Shaft ends slightly inside the arrowhead base so there's no seam gap.
        let shaft_trim = (head_len * 2) / 3;
        let sx1 = x1 - ((dx * shaft_trim) / len) as i32;
        let sy1 = y1 - ((dy * shaft_trim) / len) as i32;
        // Subtle dark drop shadow for readability over bright or dark screenshots
        self.draw_thick_line(x0 + 1, y0 + 2, sx1 + 1, sy1 + 2, thickness, 0x080D18);
        self.draw_thick_line(x0, y0, sx1, sy1, thickness, color);

        let bx = i64::from(x1) - (dx * head_len) / len;
        let by = i64::from(y1) - (dy * head_len) / len;
        let px = (-dy * head_half_w) / len;
        let py = (dx * head_half_w) / len;
        let p_tip = (x1, y1);
        let p_left = ((bx + px) as i32, (by + py) as i32);
        let p_right = ((bx - px) as i32, (by - py) as i32);
        self.fill_triangle(
            (p_tip.0 + 1, p_tip.1 + 2),
            (p_left.0 + 1, p_left.1 + 2),
            (p_right.0 + 1, p_right.1 + 2),
            0x080D18,
        );
        self.fill_triangle(p_tip, p_left, p_right, color);
    }

    pub fn draw_measure_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, color: u32) {
        let dx = i64::from(x1 - x0);
        let dy = i64::from(y1 - y0);
        let len = (dx * dx + dy * dy).isqrt();
        self.draw_thick_line(x0, y0, x1, y1, thickness, color);
        if len >= 4 {
            let cap = i64::from(thickness + 5);
            let px = ((-dy * cap) / len) as i32;
            let py = ((dx * cap) / len) as i32;
            let t_cap = (thickness / 2).max(2);
            self.draw_thick_line(x0 - px, y0 - py, x0 + px, y0 + py, t_cap, color);
            self.draw_thick_line(x1 - px, y1 - py, x1 + px, y1 + py, t_cap, color);
        }
    }

    pub fn draw_highlight(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        let lx = x0.min(x1);
        let rx = x0.max(x1);
        let ty = y0.min(y1);
        let by = y0.max(y1);
        let w = (rx - lx + 1).max(1);
        let h = (by - ty + 1).max(1);
        self.fill_rect_alpha(lx, ty, w, h, color, 108);
        // Subtle marker edge caps for crisp Shottr highlighter look
        self.fill_rect_alpha(lx, ty, w, 1, color, 175);
        self.fill_rect_alpha(lx, by, w, 1, color, 175);
    }

    pub fn draw_redact(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, style: RedactStyle, color: u32) {
        let lx = x0.min(x1).max(0);
        let rx = x0.max(x1).min(self.width as i32 - 1);
        let ty = y0.min(y1).max(0);
        let by = y0.max(y1).min(self.height as i32 - 1);
        if lx > rx || ty > by {
            return;
        }
        match style {
            RedactStyle::Mosaic => {
                const BLOCK: i32 = 10;
                let mut y = ty;
                while y <= by {
                    let y_end = (y + BLOCK - 1).min(by);
                    let mut x = lx;
                    while x <= rx {
                        let x_end = (x + BLOCK - 1).min(rx);
                        let mut sum_r = 0u32;
                        let mut sum_g = 0u32;
                        let mut sum_b = 0u32;
                        let mut count = 0u32;
                        for py in y..=y_end {
                            let row = (py as usize) * (self.width as usize);
                            for px in x..=x_end {
                                let (r, g, b) = rgb_unpack(self.pixels[row + (px as usize)]);
                                sum_r += r as u32;
                                sum_g += g as u32;
                                sum_b += b as u32;
                                count += 1;
                            }
                        }
                        let avg = if count > 0 {
                            rgb_pack((sum_r / count) as u8, (sum_g / count) as u8, (sum_b / count) as u8)
                        } else {
                            0x1E293B
                        };
                        self.fill_rect(x, y, x_end - x + 1, y_end - y + 1, avg);
                        x += BLOCK;
                    }
                    y += BLOCK;
                }
                self.draw_rect_outline(lx, ty, rx, by, 1, 0x475569);
            }
            RedactStyle::Solid => {
                let fill = if color == 0xF8FAFC { 0x0F172A } else { color };
                self.fill_rect(lx, ty, rx - lx + 1, by - ty + 1, fill);
                // Subtle diagonal privacy hatch
                let stripe = blend_rgb(fill, 0xFFFFFF, 26);
                for py in ty..=by {
                    for px in lx..=rx {
                        if (px + py) % 9 == 0 {
                            self.put_px(px, py, stripe);
                        }
                    }
                }
                self.draw_rect_outline(lx, ty, rx, by, 1, blend_rgb(fill, 0xFFFFFF, 64));
            }
        }
    }

    pub fn draw_step_badge(&mut self, cx: i32, cy: i32, number: u32, thickness: i32, color: u32) {
        let r = step_radius(thickness);
        self.fill_circle_alpha(cx + 1, cy + 2, r + 2, 0x04070E, 140);
        self.fill_circle(cx, cy, r + 2, 0xF8FAFC);
        self.fill_circle(cx, cy, r, color);
        let label = format!("{number}");
        let (cr, cg, cb) = rgb_unpack(color);
        let luma = (cr as u32 * 299 + cg as u32 * 587 + cb as u32 * 114) / 1000;
        let ink = if luma > 165 { 0x0F172A } else { 0xFFFFFF };
        let scale = if r >= 15 && label.len() == 1 { 2 } else { 1 };
        let tw = (label.len() as i32) * (6 * scale) - scale;
        let th = 7 * scale;
        self.draw_mini_text(cx - tw / 2, cy - th / 2, &label, ink, scale);
    }

    pub fn draw_mini_text(&mut self, x: i32, y: i32, text: &str, color: u32, scale: i32) {
        let sc = scale.max(1);
        let mut pen = x;
        for ch in text.bytes() {
            let glyph = mini_glyph_5x7(ch.to_ascii_uppercase());
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits & (1u8 << (4 - col))) != 0 {
                        self.fill_rect(pen + col * sc, y + (row as i32) * sc, sc, sc, color);
                    }
                }
            }
            pen += 6 * sc;
        }
    }

    pub fn render_annotation(&mut self, ann: &Annotation) {
        match &ann.kind {
            AnnotationKind::Arrow { x0, y0, x1, y1 } => {
                self.draw_arrow(*x0, *y0, *x1, *y1, ann.thickness, ann.color);
            }
            AnnotationKind::Rect { x0, y0, x1, y1, filled } => {
                let lx = (*x0).min(*x1);
                let rx = (*x0).max(*x1);
                let ty = (*y0).min(*y1);
                let by = (*y0).max(*y1);
                if *filled {
                    self.fill_rect_alpha(lx, ty, rx - lx + 1, by - ty + 1, ann.color, 52);
                }
                // Crisp outer shadow + outline
                self.draw_rect_outline(lx + 1, ty + 1, rx + 1, by + 1, ann.thickness, 0x070B14);
                self.draw_rect_outline(lx, ty, rx, by, ann.thickness, ann.color);
            }
            AnnotationKind::Highlight { x0, y0, x1, y1 } => {
                self.draw_highlight(*x0, *y0, *x1, *y1, ann.color);
            }
            AnnotationKind::Pen { points } => {
                if points.len() == 1 {
                    let (px, py) = points[0];
                    self.fill_circle(px, py, (ann.thickness / 2).max(1), ann.color);
                } else {
                    for seg in points.windows(2) {
                        self.draw_thick_line(
                            seg[0].0,
                            seg[0].1,
                            seg[1].0,
                            seg[1].1,
                            ann.thickness,
                            ann.color,
                        );
                    }
                }
            }
            AnnotationKind::Redact { x0, y0, x1, y1, style } => {
                self.draw_redact(*x0, *y0, *x1, *y1, *style, ann.color);
            }
            AnnotationKind::Step { x, y, number } => {
                self.draw_step_badge(*x, *y, *number, ann.thickness, ann.color);
            }
            AnnotationKind::Line { x0, y0, x1, y1 } => {
                self.draw_measure_line(*x0, *y0, *x1, *y1, ann.thickness, ann.color);
            }
        }
    }
}

/// Crisp 5x7 ASCII bitmap glyphs for pixel-buffer labels & step numbers.
fn mini_glyph_5x7(b: u8) -> [u8; 7] {
    match b {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        b'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        b'.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        b'-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        b'_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        b'%' => [0b11001, 0b11010, 0b00100, 0b00100, 0b01011, 0b10011, 0b00000],
        b'/' => [0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b00000],
        b'#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
        _ => [0; 7],
    }
}

/// Generate a crisp starter canvas template (pure integer, zero float).
pub fn generate_template(kind: TemplateKind) -> CanvasImage {
    match kind {
        TemplateKind::DemoShot => generate_demo_screenshot(),
        TemplateKind::DarkBoard => {
            let mut img = CanvasImage::new(DEFAULT_CANVAS_W, DEFAULT_CANVAS_H, 0x111827);
            img.draw_rect_outline(0, 0, DEFAULT_CANVAS_W as i32 - 1, DEFAULT_CANVAS_H as i32 - 1, 1, 0x1F2937);
            // Subtle crosshair center markers
            let cx = DEFAULT_CANVAS_W as i32 / 2;
            let cy = DEFAULT_CANVAS_H as i32 / 2;
            img.fill_rect(cx - 10, cy, 21, 1, 0x263449);
            img.fill_rect(cx, cy - 10, 1, 21, 0x263449);
            img
        }
        TemplateKind::LightPaper => {
            let mut img = CanvasImage::new(DEFAULT_CANVAS_W, DEFAULT_CANVAS_H, 0xF8FAFC);
            img.draw_rect_outline(0, 0, DEFAULT_CANVAS_W as i32 - 1, DEFAULT_CANVAS_H as i32 - 1, 1, 0xCBD5E1);
            // Subtle notebook header rule
            img.fill_rect(24, 44, DEFAULT_CANVAS_W as i32 - 48, 1, 0xE2E8F0);
            img
        }
        TemplateKind::DotGrid => {
            let mut img = CanvasImage::new(DEFAULT_CANVAS_W, DEFAULT_CANVAS_H, 0x0F172A);
            let mut y = 20;
            while y < DEFAULT_CANVAS_H as i32 {
                let mut x = 20;
                while x < DEFAULT_CANVAS_W as i32 {
                    let c = if x % 100 == 0 && y % 100 == 0 { 0x38BDF8 } else { 0x24344D };
                    img.fill_rect(x, y, 2, 2, c);
                    x += 20;
                }
                y += 20;
            }
            img.draw_rect_outline(0, 0, DEFAULT_CANVAS_W as i32 - 1, DEFAULT_CANVAS_H as i32 - 1, 1, 0x1E3A5F);
            img
        }
    }
}

/// Synthetic FreeModOS desktop screenshot ("Deploy Telemetry Studio") for immediate visual showcase.
fn generate_demo_screenshot() -> CanvasImage {
    let w = DEFAULT_CANVAS_W as i32;
    let h = DEFAULT_CANVAS_H as i32;
    let mut img = CanvasImage::new(DEFAULT_CANVAS_W, DEFAULT_CANVAS_H, 0x0D1628);

    // Subtle vertical studio gradient wallpaper background
    for py in 0..h {
        let r = 13 + (py * 10) / h;
        let g = 22 + (py * 14) / h;
        let b = 42 + (py * 22) / h;
        img.fill_rect(0, py, w, 1, rgb_pack(r as u8, g as u8, b as u8));
    }

    // Mock captured app window inside the screenshot
    let wx = 20;
    let wy = 16;
    let ww = 520;
    let wh = 328;
    // Drop shadow
    img.fill_rect_alpha(wx + 5, wy + 6, ww, wh, 0x020617, 130);
    // Window frame
    img.fill_rect(wx, wy, ww, wh, 0x141E30);
    img.draw_rect_outline(wx, wy, wx + ww - 1, wy + wh - 1, 1, 0x334868);

    // Mock titlebar
    img.fill_rect(wx + 1, wy + 1, ww - 2, 28, 0x1C2B45);
    img.fill_rect(wx + 1, wy + 29, ww - 2, 1, 0x2F4466);
    img.fill_circle(wx + 16, wy + 15, 4, 0xF43F5E);
    img.fill_circle(wx + 30, wy + 15, 4, 0xF59E0B);
    img.fill_circle(wx + 44, wy + 15, 4, 0x10B981);
    img.draw_mini_text(wx + 62, wy + 11, "FREEMODOS DEPLOY STUDIO V2.4", 0xE2E8F0, 1);
    img.fill_rect(wx + ww - 84, wy + 7, 72, 16, 0x134E4A);
    img.draw_mini_text(wx + ww - 76, wy + 11, "SIGNED OK", 0x5EEAD4, 1);

    // Top row: 3 KPI metric cards
    let cards: [(&str, &str, u32); 3] = [
        ("CPU LOAD", "18%", 0x38BDF8),
        ("MEM USED", "412MB", 0xA78BFA),
        ("LATENCY", "12MS", 0x10B981),
    ];
    for (i, &(label, val, accent)) in cards.iter().enumerate() {
        let cx = wx + 16 + (i as i32) * 166;
        let cy = wy + 42;
        img.fill_rect(cx, cy, 154, 58, 0x1B2940);
        img.draw_rect_outline(cx, cy, cx + 153, cy + 57, 1, 0x2B3F5E);
        img.fill_rect(cx + 1, cy + 1, 4, 56, accent);
        img.draw_mini_text(cx + 14, cy + 11, label, 0x94A3B8, 1);
        img.draw_mini_text(cx + 14, cy + 28, val, 0xF8FAFC, 2);
    }

    // Middle left: Build status + Secret API Token panel (target of Mosaic Redact!)
    let lx = wx + 16;
    let ly = wy + 112;
    img.fill_rect(lx, ly, 168, 120, 0x18253A);
    img.draw_rect_outline(lx, ly, lx + 167, ly + 119, 1, 0x2A3D5C);
    img.draw_mini_text(lx + 10, ly + 10, "RELEASE TARGET", 0x94A3B8, 1);
    img.draw_mini_text(lx + 10, ly + 26, "X86_64-NONE", 0xE2E8F0, 1);
    img.draw_mini_text(lx + 10, ly + 42, "ABI REV: 1", 0x38BDF8, 1);
    img.fill_rect(lx + 10, ly + 58, 148, 1, 0x293B57);
    img.draw_mini_text(lx + 10, ly + 68, "API SECRET KEY", 0xFB7185, 1);
    // Bright legible token text that the Mosaic Redact box pixelates out cleanly!
    img.fill_rect(lx + 10, ly + 82, 148, 26, 0x0F172A);
    img.draw_mini_text(lx + 15, ly + 91, "FMOS_98A7C3F1", 0xFDE047, 1);

    // Middle right: Multi-bar Telemetry Chart (target of Cyan Rect & Rose Arrow!)
    let gx = wx + 196;
    let gy = wy + 112;
    let gw = 308;
    let gh = 120;
    img.fill_rect(gx, gy, gw, gh, 0x162236);
    img.draw_rect_outline(gx, gy, gx + gw - 1, gy + gh - 1, 1, 0x2A3D5C);
    img.draw_mini_text(gx + 12, gy + 10, "FRAME BUDGET / TELEMETRY", 0xCBD5E1, 1);
    // Horizontal chart gridlines
    for step in 0..4 {
        let ry = gy + 32 + step * 20;
        img.fill_rect(gx + 12, ry, gw - 24, 1, 0x22334D);
    }
    let bars: [(i32, u32); 8] = [
        (36, 0x38BDF8),
        (52, 0x38BDF8),
        (44, 0x38BDF8),
        (68, 0x818CF8),
        (78, 0xF43F5E),
        (58, 0x38BDF8),
        (64, 0x10B981),
        (48, 0x10B981),
    ];
    for (i, &(bh, col)) in bars.iter().enumerate() {
        let bx = gx + 20 + (i as i32) * 34;
        let by = gy + gh - 14 - bh;
        img.fill_rect(bx, by, 22, bh, col);
        img.fill_rect(bx, by, 22, 3, blend_rgb(col, 0xFFFFFF, 90));
    }

    // Bottom bar: Console log line (target of Amber Highlight!) + Publish button
    let bx = wx + 16;
    let by = wy + 244;
    img.fill_rect(bx, by, 354, 68, 0x0F1726);
    img.draw_rect_outline(bx, by, bx + 353, by + 67, 1, 0x253652);
    img.draw_mini_text(bx + 10, by + 11, "LOG: VERIFY ELF PASS", 0x94A3B8, 1);
    img.draw_mini_text(bx + 10, by + 29, "BUILD OK: SNAPNOTE.FMP SIGNED", 0xF8FAFC, 1);
    img.draw_mini_text(bx + 10, by + 47, "READY FOR APP STORE PUBLISH", 0x34D399, 1);

    // Emerald Publish CTA button
    let px = wx + 382;
    let py = wy + 256;
    img.fill_rect(px, py, 122, 42, 0x059669);
    img.draw_rect_outline(px, py, px + 121, py + 41, 1, 0x34D399);
    img.draw_mini_text(px + 20, py + 17, "SHIP BUILD", 0xFFFFFF, 1);

    img
}

/// Curated initial annotations on the Demo Screenshot so first launch looks rich & authentic.
pub fn starter_demo_annotations() -> Vec<Annotation> {
    vec![
        Annotation {
            id: 1,
            kind: AnnotationKind::Redact {
                x0: 44,
                y0: 206,
                x1: 198,
                y1: 238,
                style: RedactStyle::Mosaic,
            },
            color: PALETTE[6].rgb,
            thickness: 4,
        },
        Annotation {
            id: 2,
            kind: AnnotationKind::Rect {
                x0: 213,
                y0: 125,
                x1: 527,
                y1: 251,
                filled: false,
            },
            color: PALETTE[3].rgb,
            thickness: 3,
        },
        Annotation {
            id: 3,
            kind: AnnotationKind::Highlight {
                x0: 42,
                y0: 285,
                x1: 230,
                y1: 300,
            },
            color: PALETTE[1].rgb,
            thickness: 4,
        },
        Annotation {
            id: 4,
            kind: AnnotationKind::Arrow {
                x0: 454,
                y0: 266,
                x1: 392,
                y1: 166,
            },
            color: PALETTE[0].rgb,
            thickness: 4,
        },
        Annotation {
            id: 5,
            kind: AnnotationKind::Step { x: 184, y: 62, number: 1 },
            color: PALETTE[0].rgb,
            thickness: 4,
        },
        Annotation {
            id: 6,
            kind: AnnotationKind::Step { x: 520, y: 272, number: 2 },
            color: PALETTE[2].rgb,
            thickness: 4,
        },
    ]
}

// ============================================================================
// BMP & PPM Image Codecs
// ============================================================================

pub fn encode_bmp(img: &CanvasImage) -> Option<Vec<u8>> {
    gui_core::bitmap::encode_bmp(img.width, img.height, &img.pixels)
}

pub fn decode_bmp(bytes: &[u8]) -> Option<CanvasImage> {
    let (w, h, pixels) = gui_core::bitmap::decode_bmp(bytes)?;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return None;
    }
    Some(CanvasImage { width: w, height: h, pixels })
}

/// Encode as binary PPM (`P6\n{w} {h}\n255\n` + RGB triplets).
pub fn encode_ppm(img: &CanvasImage) -> Option<Vec<u8>> {
    if img.width == 0 || img.height == 0 || img.width > MAX_IMAGE_DIM || img.height > MAX_IMAGE_DIM {
        return None;
    }
    let count = (img.width as usize).checked_mul(img.height as usize)?;
    if img.pixels.len() != count {
        return None;
    }
    let header = format!("P6\n{} {}\n255\n", img.width, img.height);
    let total = header.len().checked_add(count.checked_mul(3)?)?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.extend_from_slice(header.as_bytes());
    for &px in &img.pixels {
        let (r, g, b) = rgb_unpack(px);
        out.push(r);
        out.push(g);
        out.push(b);
    }
    Some(out)
}

fn skip_ppm_ws_comments(data: &[u8], pos: &mut usize) {
    while *pos < data.len() {
        let b = data[*pos];
        if b == b'#' {
            while *pos < data.len() && data[*pos] != b'\n' {
                *pos += 1;
            }
        } else if b.is_ascii_whitespace() {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn read_ppm_u32(data: &[u8], pos: &mut usize) -> Option<u32> {
    skip_ppm_ws_comments(data, pos);
    let start = *pos;
    let mut val = 0u32;
    while *pos < data.len() && data[*pos].is_ascii_digit() {
        let d = (data[*pos] - b'0') as u32;
        val = val.checked_mul(10)?.checked_add(d)?;
        *pos += 1;
    }
    if *pos == start { None } else { Some(val) }
}

/// Decode binary (`P6`) or ASCII (`P3`) PPM image safely (zero panics, bounded dimensions).
pub fn decode_ppm(data: &[u8]) -> Option<CanvasImage> {
    if data.len() < 7 || data[0] != b'P' {
        return None;
    }
    let binary = match data[1] {
        b'6' => true,
        b'3' => false,
        _ => return None,
    };
    let mut pos = 2usize;
    let width = read_ppm_u32(data, &mut pos)?;
    let height = read_ppm_u32(data, &mut pos)?;
    let maxval = read_ppm_u32(data, &mut pos)?;
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return None;
    }
    if maxval == 0 || maxval > 65535 {
        return None;
    }
    let count = (width as usize).checked_mul(height as usize)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(count).ok()?;

    let scale = |v: u32| -> u8 {
        if maxval == 255 {
            v.min(255) as u8
        } else {
            ((v.min(maxval) * 255 + maxval / 2) / maxval).min(255) as u8
        }
    };

    if binary {
        // Spec requires exactly one whitespace byte after maxval before binary raster.
        if pos >= data.len() || !data[pos].is_ascii_whitespace() {
            return None;
        }
        pos += 1;
        let bytes_per_sample = if maxval < 256 { 1usize } else { 2usize };
        let needed = count.checked_mul(3)?.checked_mul(bytes_per_sample)?;
        let raster = data.get(pos..pos.checked_add(needed)?)?;
        if bytes_per_sample == 1 {
            for rgb in raster.chunks_exact(3) {
                pixels.push(rgb_pack(scale(rgb[0] as u32), scale(rgb[1] as u32), scale(rgb[2] as u32)));
            }
        } else {
            for rgb in raster.chunks_exact(6) {
                let r = u16::from_be_bytes([rgb[0], rgb[1]]) as u32;
                let g = u16::from_be_bytes([rgb[2], rgb[3]]) as u32;
                let b = u16::from_be_bytes([rgb[4], rgb[5]]) as u32;
                pixels.push(rgb_pack(scale(r), scale(g), scale(b)));
            }
        }
    } else {
        for _ in 0..count {
            let r = read_ppm_u32(data, &mut pos)?;
            let g = read_ppm_u32(data, &mut pos)?;
            let b = read_ppm_u32(data, &mut pos)?;
            pixels.push(rgb_pack(scale(r), scale(g), scale(b)));
        }
    }
    Some(CanvasImage { width, height, pixels })
}

pub fn decode_image_auto(bytes: &[u8]) -> Option<CanvasImage> {
    if bytes.starts_with(b"BM") {
        decode_bmp(bytes)
    } else if bytes.starts_with(b"P6") || bytes.starts_with(b"P3") {
        decode_ppm(bytes)
    } else {
        decode_bmp(bytes).or_else(|| decode_ppm(bytes))
    }
}

/// Sanitize a filename input to safe ASCII characters and attach `.bmp` or `.ppm`.
pub fn format_save_path(raw_name: &str, want_ppm: bool) -> String {
    let mut stem = String::new();
    let mut prev_dot = false;
    for ch in raw_name.trim().chars() {
        let ok = ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.');
        if ok && stem.len() < 40 {
            if ch == '.' && prev_dot {
                continue;
            }
            prev_dot = ch == '.';
            stem.push(ch);
        }
    }
    let lower = stem.to_ascii_lowercase();
    let base = if let Some(s) = lower.strip_suffix(".bmp") {
        &stem[..s.len()]
    } else if let Some(s) = lower.strip_suffix(".ppm") {
        &stem[..s.len()]
    } else {
        stem.as_str()
    };
    let clean = base.trim_matches('.');
    let final_stem = if clean.is_empty() { "snapnote_01" } else { clean };
    let ext = if want_ppm { "ppm" } else { "bmp" };
    format!("/home/{final_stem}.{ext}")
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        let mb10 = (bytes * 10) / (1024 * 1024);
        format!("{}.{}M", mb10 / 10, mb10 % 10)
    } else if bytes >= 1024 {
        format!("{}K", (bytes + 511) / 1024)
    } else {
        format!("{}B", bytes)
    }
}

// ============================================================================
// SnapNote Studio State Engine
// ============================================================================

pub struct SnapNoteEngine {
    pub base: CanvasImage,
    composite: CanvasImage,
    composite_dirty: bool,
    pub annotations: Vec<Annotation>,
    pub undo_stack: Vec<Vec<Annotation>>,
    pub redo_stack: Vec<Vec<Annotation>>,
    pub draft: Option<Annotation>,
    pub selected_layer: Option<usize>,

    pub tool: ToolKind,
    pub color_idx: usize,
    pub stroke: StrokeWidth,
    pub redact_style: RedactStyle,
    pub rect_fill: bool,
    pub zoom_idx: usize,
    pub pan_x: i32,
    pub pan_y: i32,

    pub sidebar_tab: SidebarTab,
    pub browse_dir: BrowseDir,
    pub file_entries: Vec<FileEntry>,
    pub selected_file: Option<usize>,
    pub layer_scroll: usize,
    pub file_scroll: usize,
    pub save_name: String,
    pub filename_focused: bool,

    pub active_template: Option<TemplateKind>,
    pub source_label: String,
    pub status_msg: String,
    pub status_ok: bool,
    pub dirty: bool,

    pub next_id: u32,
    pub next_step: u32,
    pub cursor_canvas: Option<(i32, i32)>,
    pub sem_log: SemanticLogger,
}

impl SnapNoteEngine {
    pub fn new_demo() -> Self {
        let base = generate_template(TemplateKind::DemoShot);
        let annotations = starter_demo_annotations();
        let composite = base.clone();
        let mut eng = Self {
            base,
            composite,
            composite_dirty: true,
            annotations,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            draft: None,
            selected_layer: None,
            tool: ToolKind::Arrow,
            color_idx: 0, // Rose
            stroke: StrokeWidth::Medium,
            redact_style: RedactStyle::Mosaic,
            rect_fill: false,
            zoom_idx: 2, // 100%
            pan_x: 0,
            pan_y: 0,
            sidebar_tab: SidebarTab::Layers,
            browse_dir: BrowseDir::Home,
            file_entries: Vec::new(),
            selected_file: None,
            layer_scroll: 0,
            file_scroll: 0,
            save_name: String::from("snapnote_01.bmp"),
            filename_focused: false,
            active_template: Some(TemplateKind::DemoShot),
            source_label: String::from("Demo Screenshot"),
            status_msg: String::from("Ready — Drag on canvas to annotate"),
            status_ok: true,
            dirty: false,
            next_id: 7,
            next_step: 3,
            cursor_canvas: None,
            sem_log: SemanticLogger::new("snapnote"),
        };
        eng.ensure_composite();
        eng
    }

    pub fn record_startup(&mut self, ts_ms: u64, detail: &str) {
        self.sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "snapnote",
            detail,
        );
    }

    pub fn active_color(&self) -> u32 {
        PALETTE[self.color_idx.min(PALETTE.len() - 1)].rgb
    }

    pub fn active_color_name(&self) -> &'static str {
        PALETTE[self.color_idx.min(PALETTE.len() - 1)].name
    }

    pub fn zoom_pct(&self) -> i32 {
        ZOOM_LEVELS[self.zoom_idx.min(ZOOM_LEVELS.len() - 1)]
    }

    pub fn ensure_composite(&mut self) -> &CanvasImage {
        if self.composite_dirty {
            self.composite = self.base.clone();
            for ann in &self.annotations {
                self.composite.render_annotation(ann);
            }
            if let Some(ref draft) = self.draft {
                self.composite.render_annotation(draft);
            }
            self.composite_dirty = false;
        }
        &self.composite
    }

    /// Export-ready flattened image (excludes live uncommitted draft).
    pub fn render_export_image(&self) -> CanvasImage {
        let mut out = self.base.clone();
        for ann in &self.annotations {
            out.render_annotation(ann);
        }
        out
    }

    /// Screen rectangle where the zoomed canvas sits inside `viewport`.
    pub fn canvas_screen_rect(&self, viewport: Rect) -> Rect {
        let z = self.zoom_pct();
        let sw = ((self.base.width as i32) * z + 50) / 100;
        let sh = ((self.base.height as i32) * z + 50) / 100;
        let cx = viewport.left + (viewport.width() - sw) / 2 + self.pan_x;
        let cy = viewport.top + (viewport.height() - sh) / 2 + self.pan_y;
        Rect::from_xywh(cx, cy, sw.max(1), sh.max(1))
    }

    /// Convert window coordinates `(wx, wy)` to clamped canvas pixel coordinates `(cx, cy)`.
    pub fn window_to_canvas(&self, viewport: Rect, wx: i32, wy: i32) -> (i32, i32) {
        let dst = self.canvas_screen_rect(viewport);
        let z = self.zoom_pct().max(1);
        let cx = ((wx - dst.left) * 100) / z;
        let cy = ((wy - dst.top) * 100) / z;
        (
            cx.clamp(0, self.base.width as i32 - 1),
            cy.clamp(0, self.base.height as i32 - 1),
        )
    }

    /// Convert canvas coordinate to window pixel coordinate.
    pub fn canvas_to_window(&self, viewport: Rect, cx: i32, cy: i32) -> (i32, i32) {
        let dst = self.canvas_screen_rect(viewport);
        let z = self.zoom_pct();
        (dst.left + (cx * z) / 100, dst.top + (cy * z) / 100)
    }

    pub fn set_tool(&mut self, tool: ToolKind) {
        self.tool = tool;
        self.draft = None;
        self.composite_dirty = true;
        // Automatically pick natural default colors when switching to Highlight or Redact?
        // Keep user's explicit color choice, just give helpful hint!
        self.status_msg = format!("Tool: {} — {}", tool.label(), tool.hint());
        self.status_ok = true;
    }

    pub fn set_color(&mut self, idx: usize) {
        if idx < PALETTE.len() {
            self.color_idx = idx;
            self.status_msg = format!("Color: {}", PALETTE[idx].name);
            self.status_ok = true;
        }
    }

    pub fn cycle_color(&mut self) {
        let next = (self.color_idx + 1) % PALETTE.len();
        self.set_color(next);
    }

    pub fn set_stroke(&mut self, sw: StrokeWidth) {
        self.stroke = sw;
        self.status_msg = format!("Stroke width: {} ({}px)", sw.label(), sw.px());
        self.status_ok = true;
    }

    pub fn toggle_mode(&mut self) {
        if self.tool == ToolKind::Rect {
            self.rect_fill = !self.rect_fill;
            self.status_msg = format!(
                "Rect style: {}",
                if self.rect_fill { "Filled Tint" } else { "Outline Only" }
            );
        } else {
            self.redact_style = self.redact_style.toggle();
            self.status_msg = format!("Redact mode: {}", self.redact_style.label());
        }
        self.status_ok = true;
    }

    pub fn mode_toggle_label(&self) -> &'static str {
        if self.tool == ToolKind::Rect {
            if self.rect_fill { "Rect: Fill" } else { "Rect: Line" }
        } else {
            match self.redact_style {
                RedactStyle::Mosaic => "Redact: Mosaic",
                RedactStyle::Solid => "Redact: Solid",
            }
        }
    }

    pub fn zoom_in(&mut self) {
        if self.zoom_idx + 1 < ZOOM_LEVELS.len() {
            self.zoom_idx += 1;
            self.status_msg = format!("Zoom: {}%", self.zoom_pct());
            self.status_ok = true;
        } else {
            self.status_msg = format!("Zoom at maximum ({}%)", self.zoom_pct());
            self.status_ok = true;
        }
    }

    pub fn zoom_out(&mut self) {
        if self.zoom_idx > 0 {
            self.zoom_idx -= 1;
            if self.zoom_pct() <= 100 {
                self.pan_x = 0;
                self.pan_y = 0;
            }
            self.status_msg = format!("Zoom: {}%", self.zoom_pct());
            self.status_ok = true;
        } else {
            self.status_msg = format!("Zoom at minimum ({}%)", self.zoom_pct());
            self.status_ok = true;
        }
    }

    pub fn zoom_reset(&mut self) {
        self.zoom_idx = 2;
        self.pan_x = 0;
        self.pan_y = 0;
        self.status_msg = String::from("Zoom reset to 100%");
        self.status_ok = true;
    }

    pub fn set_zoom_pct(&mut self, target_pct: i32) {
        let mut best_idx = 0usize;
        let mut best_dist = i32::MAX;
        for (i, &lvl) in ZOOM_LEVELS.iter().enumerate() {
            let d = (lvl - target_pct).abs();
            if d < best_dist {
                best_dist = d;
                best_idx = i;
            }
        }
        self.zoom_idx = best_idx;
        if self.zoom_pct() <= 100 {
            self.pan_x = 0;
            self.pan_y = 0;
        }
        self.status_msg = format!("Zoom: {}%", self.zoom_pct());
        self.status_ok = true;
    }

    pub fn pan_by(&mut self, dx: i32, dy: i32) {
        self.pan_x = (self.pan_x + dx).clamp(-480, 480);
        self.pan_y = (self.pan_y + dy).clamp(-360, 360);
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.annotations.clone());
        self.redo_stack.clear();
    }

    pub fn begin_stroke(&mut self, cx: i32, cy: i32) {
        self.filename_focused = false;
        let color = self.active_color();
        let thickness = self.stroke.px();
        let id = self.next_id;
        let kind = match self.tool {
            ToolKind::Arrow => AnnotationKind::Arrow { x0: cx, y0: cy, x1: cx, y1: cy },
            ToolKind::Rect => AnnotationKind::Rect {
                x0: cx,
                y0: cy,
                x1: cx,
                y1: cy,
                filled: self.rect_fill,
            },
            ToolKind::Highlight => AnnotationKind::Highlight { x0: cx, y0: cy, x1: cx, y1: cy },
            ToolKind::Pen => AnnotationKind::Pen { points: vec![(cx, cy)] },
            ToolKind::Redact => AnnotationKind::Redact {
                x0: cx,
                y0: cy,
                x1: cx,
                y1: cy,
                style: self.redact_style,
            },
            ToolKind::Step => AnnotationKind::Step { x: cx, y: cy, number: self.next_step },
            ToolKind::Line => AnnotationKind::Line { x0: cx, y0: cy, x1: cx, y1: cy },
        };
        self.draft = Some(Annotation { id, kind, color, thickness });
        self.composite_dirty = true;
    }

    pub fn update_stroke(&mut self, cx: i32, cy: i32) {
        let Some(ref mut draft) = self.draft else { return };
        match &mut draft.kind {
            AnnotationKind::Arrow { x1, y1, .. }
            | AnnotationKind::Rect { x1, y1, .. }
            | AnnotationKind::Highlight { x1, y1, .. }
            | AnnotationKind::Redact { x1, y1, .. }
            | AnnotationKind::Line { x1, y1, .. } => {
                *x1 = cx;
                *y1 = cy;
            }
            AnnotationKind::Step { x, y, .. } => {
                *x = cx;
                *y = cy;
            }
            AnnotationKind::Pen { points } => {
                if let Some(&(lx, ly)) = points.last() {
                    if (cx - lx).abs() + (cy - ly).abs() >= 2 && points.len() < 1024 {
                        points.push((cx, cy));
                    }
                } else {
                    points.push((cx, cy));
                }
            }
        }
        self.composite_dirty = true;
    }

    pub fn finish_stroke(&mut self) -> bool {
        let Some(ann) = self.draft.take() else { return false };
        let valid = match &ann.kind {
            AnnotationKind::Step { .. } | AnnotationKind::Pen { .. } => true,
            AnnotationKind::Arrow { x0, y0, x1, y1 }
            | AnnotationKind::Line { x0, y0, x1, y1 } => {
                (x1 - x0).abs() + (y1 - y0).abs() >= 4
            }
            AnnotationKind::Rect { x0, y0, x1, y1, .. }
            | AnnotationKind::Highlight { x0, y0, x1, y1 }
            | AnnotationKind::Redact { x0, y0, x1, y1, .. } => {
                (x1 - x0).abs() >= 3 || (y1 - y0).abs() >= 3
            }
        };
        if !valid {
            // Treat a tiny click as layer selection hit-test on canvas!
            if let AnnotationKind::Arrow { x0, y0, .. }
            | AnnotationKind::Rect { x0, y0, .. }
            | AnnotationKind::Highlight { x0, y0, .. }
            | AnnotationKind::Redact { x0, y0, .. }
            | AnnotationKind::Line { x0, y0, .. } = ann.kind
            {
                self.select_layer_at_canvas(x0, y0);
            }
            self.composite_dirty = true;
            return false;
        }
        self.push_undo();
        if matches!(ann.kind, AnnotationKind::Step { .. }) {
            self.next_step = self.next_step.saturating_add(1).min(99);
        }
        self.next_id = self.next_id.saturating_add(1);
        let summary = ann.summary();
        self.annotations.push(ann);
        self.selected_layer = Some(self.annotations.len() - 1);
        self.dirty = true;
        self.composite_dirty = true;
        self.status_msg = format!("Added {summary}");
        self.status_ok = true;
        true
    }

    pub fn cancel_stroke(&mut self) {
        if self.draft.take().is_some() {
            self.composite_dirty = true;
            self.status_msg = String::from("Cancelled stroke");
            self.status_ok = true;
        } else if self.filename_focused {
            self.filename_focused = false;
            self.status_msg = String::from("Filename editing closed");
            self.status_ok = true;
        } else if self.selected_layer.take().is_some() {
            self.status_msg = String::from("Selection cleared");
            self.status_ok = true;
        }
    }

    pub fn layer_semantic_value(&self, idx: usize) -> String {
        let Some(ann) = self.annotations.get(idx) else {
            return String::new();
        };
        let b = ann.bounds();
        let col = color_name_for_rgb(ann.color);
        format!(
            "{} | {},{}..{},{} | {}px",
            col, b.left, b.top, b.right, b.bottom, ann.thickness
        )
    }

    pub fn select_next_layer(&mut self) -> bool {
        let vis = self.annotations.len().min(SIDEBAR_VISIBLE_ROWS);
        if vis == 0 {
            self.status_msg = String::from("No annotations to select");
            self.status_ok = true;
            return false;
        }
        let next_row = match self.selected_layer {
            Some(sel_idx) => {
                let cur_row = self.annotations.len().saturating_sub(1).saturating_sub(sel_idx);
                if cur_row + 1 < vis { cur_row + 1 } else { 0 }
            }
            None => 0,
        };
        self.select_visible_layer(next_row);
        true
    }

    pub fn select_prev_layer(&mut self) -> bool {
        let vis = self.annotations.len().min(SIDEBAR_VISIBLE_ROWS);
        if vis == 0 {
            self.status_msg = String::from("No annotations to select");
            self.status_ok = true;
            return false;
        }
        let prev_row = match self.selected_layer {
            Some(sel_idx) => {
                let cur_row = self.annotations.len().saturating_sub(1).saturating_sub(sel_idx);
                if cur_row > 0 && cur_row < vis { cur_row - 1 } else { vis - 1 }
            }
            None => vis - 1,
        };
        self.select_visible_layer(prev_row);
        true
    }

    pub fn select_next_file(&mut self) -> bool {
        let vis = self.file_entries.len().min(SIDEBAR_VISIBLE_ROWS);
        if vis == 0 {
            self.status_msg = String::from("No image files in folder");
            self.status_ok = true;
            return false;
        }
        let next = match self.selected_file {
            Some(cur) if cur + 1 < vis => cur + 1,
            _ => 0,
        };
        self.selected_file = Some(next);
        self.status_msg = format!("Selected {} (Enter to open)", self.file_entries[next].name);
        self.status_ok = true;
        true
    }

    pub fn select_prev_file(&mut self) -> bool {
        let vis = self.file_entries.len().min(SIDEBAR_VISIBLE_ROWS);
        if vis == 0 {
            self.status_msg = String::from("No image files in folder");
            self.status_ok = true;
            return false;
        }
        let prev = match self.selected_file {
            Some(cur) if cur > 0 && cur < vis => cur - 1,
            _ => vis - 1,
        };
        self.selected_file = Some(prev);
        self.status_msg = format!("Selected {} (Enter to open)", self.file_entries[prev].name);
        self.status_ok = true;
        true
    }

    pub fn set_save_name(&mut self, raw: &str) -> bool {
        let mut clean = String::new();
        for ch in raw.trim().chars() {
            let ok = ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.');
            if ok && clean.len() < 32 {
                clean.push(ch);
            }
        }
        if clean.is_empty() {
            clean.push_str("snapnote_01.bmp");
        }
        self.save_name = clean;
        self.status_msg = format!("Filename set to {}", self.save_name);
        self.status_ok = true;
        true
    }

    pub fn clear_save_name(&mut self) {
        self.save_name.clear();
        self.status_msg = String::from("Filename cleared — type new name");
        self.status_ok = true;
    }

    /// Place a clean, cascading annotation on the canvas using the active tool & style.
    /// Useful for zero-coordinate semantic actions (`Invoke` on canvas).
    pub fn add_quick_annotation(&mut self) -> bool {
        let w = (self.base.width as i32).max(16);
        let h = (self.base.height as i32).max(16);
        let slot = (self.annotations.len() as i32) % 6;
        let ox = ((w / 4) + slot * 28).clamp(20, (w - 110).max(20));
        let oy = ((h / 4) + slot * 22).clamp(20, (h - 70).max(20));
        let x1 = (ox + 110).min(w - 12);
        let y1 = (oy + 56).min(h - 12);

        self.begin_stroke(ox, oy);
        match self.tool {
            ToolKind::Step => {
                self.update_stroke(ox + 20, oy + 20);
            }
            ToolKind::Highlight => {
                self.update_stroke(x1, (oy + 18).min(h - 12));
            }
            ToolKind::Pen => {
                self.update_stroke(ox + 28, oy + 16);
                self.update_stroke(ox + 56, oy + 4);
                self.update_stroke(ox + 88, oy + 24);
            }
            _ => {
                self.update_stroke(x1, y1);
            }
        }
        self.finish_stroke()
    }

    /// Parse a structured semantic draw command and add an annotation directly.
    /// Examples:
    /// - `"arrow 80,220 240,120"`
    /// - `"rect 60,60 220,180"`
    /// - `"highlight 40,280 220,296"`
    /// - `"redact 44,206 198,238"`
    /// - `"step 300,150"`
    /// - `"line 50,50 250,50"`
    /// - `"pen 40,40 80,60 120,50"`
    /// - `"100,100 220,180"` (uses current active tool)
    pub fn add_annotation_from_command(&mut self, cmd: &str) -> bool {
        let tokens: Vec<&str> = cmd.split_whitespace().collect();
        if tokens.is_empty() {
            return false;
        }
        let (tool, coord_tokens) = if let Some(t) = ToolKind::from_id_str(&tokens[0].to_ascii_lowercase()) {
            (t, &tokens[1..])
        } else if tokens[0].eq_ignore_ascii_case("hilite") {
            (ToolKind::Highlight, &tokens[1..])
        } else {
            (self.tool, &tokens[..])
        };

        let parse_pt = |s: &str| -> Option<(i32, i32)> {
            let (xs, ys) = s.split_once(',')?;
            let x = xs.trim().parse::<i32>().ok()?;
            let y = ys.trim().parse::<i32>().ok()?;
            Some((
                x.clamp(0, (self.base.width as i32).saturating_sub(1)),
                y.clamp(0, (self.base.height as i32).saturating_sub(1)),
            ))
        };

        let mut pts = Vec::new();
        for &tok in coord_tokens.iter().take(64) {
            let Some(pt) = parse_pt(tok) else { return false };
            pts.push(pt);
        }

        let prev_tool = self.tool;
        self.tool = tool;
        let ok = match tool {
            ToolKind::Step => {
                let Some(&(x, y)) = pts.first() else {
                    self.tool = prev_tool;
                    return false;
                };
                self.begin_stroke(x, y);
                self.finish_stroke()
            }
            ToolKind::Pen => {
                if pts.is_empty() {
                    self.tool = prev_tool;
                    return false;
                }
                self.begin_stroke(pts[0].0, pts[0].1);
                for &(x, y) in &pts[1..] {
                    self.update_stroke(x, y);
                }
                self.finish_stroke()
            }
            _ => {
                if pts.len() < 2 {
                    self.tool = prev_tool;
                    return false;
                }
                self.begin_stroke(pts[0].0, pts[0].1);
                self.update_stroke(pts[1].0, pts[1].1);
                self.finish_stroke()
            }
        };
        if !ok {
            self.tool = prev_tool;
        }
        ok
    }

    pub fn select_layer_at_canvas(&mut self, cx: i32, cy: i32) {
        self.selected_layer = None;
        for (i, ann) in self.annotations.iter().enumerate().rev() {
            if ann.bounds().contains_point(cx, cy) {
                self.selected_layer = Some(i);
                self.status_msg = format!("Selected #{} {}", i + 1, ann.summary());
                self.status_ok = true;
                return;
            }
        }
    }

    pub fn select_visible_layer(&mut self, row: usize) {
        if let Some(idx) = self.visible_layer_to_index(row) {
            self.selected_layer = Some(idx);
            self.status_msg = format!("Selected #{} {}", idx + 1, self.annotations[idx].summary());
            self.status_ok = true;
        }
    }

    /// Layers list displays newest-first so latest markup is always visible at top.
    pub fn visible_layer_to_index(&self, row: usize) -> Option<usize> {
        let len = self.annotations.len();
        let max_s = len.saturating_sub(SIDEBAR_VISIBLE_ROWS);
        let rev_idx = self.layer_scroll.min(max_s) + row;
        if rev_idx >= len || row >= SIDEBAR_VISIBLE_ROWS {
            return None;
        }
        Some(len - 1 - rev_idx)
    }

    pub fn visible_file_to_index(&self, row: usize) -> Option<usize> {
        let len = self.file_entries.len();
        let max_s = len.saturating_sub(SIDEBAR_VISIBLE_ROWS);
        let idx = self.file_scroll.min(max_s) + row;
        if idx >= len || row >= SIDEBAR_VISIBLE_ROWS {
            return None;
        }
        Some(idx)
    }

    pub fn delete_layer_by_index(&mut self, idx: usize) -> bool {
        if idx >= self.annotations.len() {
            return false;
        }
        self.push_undo();
        let removed = self.annotations.remove(idx);
        self.selected_layer = if self.annotations.is_empty() {
            None
        } else {
            Some(idx.min(self.annotations.len() - 1))
        };
        self.dirty = true;
        self.composite_dirty = true;
        self.status_msg = format!("Removed {}", removed.summary());
        self.status_ok = true;
        true
    }

    pub fn delete_selected_layer(&mut self) -> bool {
        if let Some(idx) = self.selected_layer {
            self.delete_layer_by_index(idx)
        } else {
            false
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status_msg = String::from("Nothing to undo");
            self.status_ok = false;
            return false;
        };
        self.redo_stack.push(core::mem::replace(&mut self.annotations, prev));
        self.draft = None;
        self.selected_layer = None;
        self.composite_dirty = true;
        self.dirty = true;
        self.status_msg = format!("Undo ({} layer(s))", self.annotations.len());
        self.status_ok = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status_msg = String::from("Nothing to redo");
            self.status_ok = false;
            return false;
        };
        self.undo_stack.push(core::mem::replace(&mut self.annotations, next));
        self.draft = None;
        self.selected_layer = None;
        self.composite_dirty = true;
        self.dirty = true;
        self.status_msg = format!("Redo ({} layer(s))", self.annotations.len());
        self.status_ok = true;
        true
    }

    pub fn clear_annotations(&mut self) -> bool {
        if self.annotations.is_empty() {
            self.status_msg = String::from("Canvas already clean");
            self.status_ok = true;
            return false;
        }
        self.push_undo();
        self.annotations.clear();
        self.selected_layer = None;
        self.draft = None;
        self.next_step = 1;
        self.composite_dirty = true;
        self.dirty = true;
        self.status_msg = String::from("Cleared all annotations (Undo to restore)");
        self.status_ok = true;
        true
    }

    pub fn load_template(&mut self, kind: TemplateKind) {
        self.base = generate_template(kind);
        self.active_template = Some(kind);
        self.source_label = String::from(kind.title());
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.draft = None;
        self.selected_layer = None;
        if kind == TemplateKind::DemoShot {
            self.annotations = starter_demo_annotations();
            self.next_id = 7;
            self.next_step = 3;
        } else {
            self.annotations.clear();
            self.next_id = 1;
            self.next_step = 1;
        }
        self.zoom_idx = 2;
        self.pan_x = 0;
        self.pan_y = 0;
        self.composite_dirty = true;
        self.dirty = false;
        self.status_msg = format!("Loaded {} ({}x{})", kind.title(), self.base.width, self.base.height);
        self.status_ok = true;
    }

    pub fn load_image(&mut self, img: CanvasImage, label: &str) {
        let w = img.width;
        let h = img.height;
        self.base = img;
        self.active_template = None;
        self.source_label = String::from(label);
        self.annotations.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.draft = None;
        self.selected_layer = None;
        self.next_id = 1;
        self.next_step = 1;
        // Auto-fit zoom if loaded image is wider/taller than viewport
        self.zoom_idx = if w > 900 || h > 640 {
            0 // 50%
        } else if w > 600 || h > 400 {
            1 // 75%
        } else {
            2 // 100%
        };
        self.pan_x = 0;
        self.pan_y = 0;
        self.composite_dirty = true;
        self.dirty = false;
        self.status_msg = format!("Opened {label} ({w}x{h})");
        self.status_ok = true;
    }

    pub fn type_filename_char(&mut self, ch: u8) -> bool {
        if !self.filename_focused {
            return false;
        }
        if ch == 0x7F {
            self.save_name.pop();
            return true;
        }
        let ok = ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'-' | b'.');
        if ok && self.save_name.len() < 32 {
            self.save_name.push(ch as char);
            return true;
        }
        false
    }

    // ========================================================================
    // Lightweight Session Persistence (`/home/.appdata/snapnote/state.snote`)
    // ========================================================================

    pub fn serialize_session(&self) -> String {
        let mut out = String::new();
        out.push_str("SNAPNOTE_V1\n");
        out.push_str(&format!("tool={}\n", self.tool.id_str()));
        out.push_str(&format!("color={}\n", self.color_idx));
        out.push_str(&format!("stroke={}\n", self.stroke.id_str()));
        out.push_str(&format!("redact={}\n", self.redact_style.id_str()));
        out.push_str(&format!("rect_fill={}\n", if self.rect_fill { 1 } else { 0 }));
        out.push_str(&format!("save_name={}\n", self.save_name));
        if let Some(tpl) = self.active_template {
            out.push_str(&format!("template={}\n", tpl.id_str()));
        }
        out.push_str(&format!("ann_count={}\n", self.annotations.len()));
        for ann in &self.annotations {
            match &ann.kind {
                AnnotationKind::Arrow { x0, y0, x1, y1 } => {
                    out.push_str(&format!("ann=arrow,{:06X},{},{x0},{y0},{x1},{y1}\n", ann.color, ann.thickness));
                }
                AnnotationKind::Rect { x0, y0, x1, y1, filled } => {
                    let f = if *filled { 1 } else { 0 };
                    out.push_str(&format!("ann=rect,{:06X},{},{x0},{y0},{x1},{y1},{f}\n", ann.color, ann.thickness));
                }
                AnnotationKind::Highlight { x0, y0, x1, y1 } => {
                    out.push_str(&format!("ann=highlight,{:06X},{},{x0},{y0},{x1},{y1}\n", ann.color, ann.thickness));
                }
                AnnotationKind::Redact { x0, y0, x1, y1, style } => {
                    out.push_str(&format!("ann=redact,{:06X},{},{x0},{y0},{x1},{y1},{}\n", ann.color, ann.thickness, style.id_str()));
                }
                AnnotationKind::Step { x, y, number } => {
                    out.push_str(&format!("ann=step,{:06X},{},{x},{y},{number}\n", ann.color, ann.thickness));
                }
                AnnotationKind::Line { x0, y0, x1, y1 } => {
                    out.push_str(&format!("ann=line,{:06X},{},{x0},{y0},{x1},{y1}\n", ann.color, ann.thickness));
                }
                AnnotationKind::Pen { points } => {
                    out.push_str(&format!("ann=pen,{:06X},{}", ann.color, ann.thickness));
                    for &(px, py) in points.iter().take(256) {
                        out.push_str(&format!(",{px},{py}"));
                    }
                    out.push('\n');
                }
            }
        }
        out
    }

    pub fn deserialize_session(&mut self, text: &str) -> bool {
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some("SNAPNOTE_V1") {
            return false;
        }
        let mut parsed_anns = Vec::new();
        let mut parsed_template: Option<TemplateKind> = None;
        let mut parsed_ann_count: Option<usize> = None;
        let mut max_step = 0u32;
        let mut next_id = 1u32;

        for line in lines {
            let line = line.trim();
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "tool" => {
                    if let Some(t) = ToolKind::from_id_str(v) {
                        self.tool = t;
                    }
                }
                "color" => {
                    if let Ok(idx) = v.parse::<usize>() {
                        if idx < PALETTE.len() {
                            self.color_idx = idx;
                        }
                    }
                }
                "stroke" => {
                    if let Some(sw) = StrokeWidth::from_id_str(v) {
                        self.stroke = sw;
                    }
                }
                "redact" => {
                    if let Some(rs) = RedactStyle::from_id_str(v) {
                        self.redact_style = rs;
                    }
                }
                "rect_fill" => {
                    self.rect_fill = v == "1";
                }
                "save_name" => {
                    let clean: String = v
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
                        .take(32)
                        .collect();
                    if !clean.is_empty() {
                        self.save_name = clean;
                    }
                }
                "template" => {
                    parsed_template = TemplateKind::from_id_str(v);
                }
                "ann_count" => {
                    parsed_ann_count = v.parse::<usize>().ok();
                }
                "ann" => {
                    if let Some(ann) = parse_annotation_line(v, next_id) {
                        if let AnnotationKind::Step { number, .. } = ann.kind {
                            if number > max_step {
                                max_step = number;
                            }
                        }
                        next_id = next_id.saturating_add(1);
                        parsed_anns.push(ann);
                    }
                }
                _ => {}
            }
        }
        if let Some(tpl) = parsed_template {
            self.base = generate_template(tpl);
            self.active_template = Some(tpl);
            self.source_label = String::from(tpl.title());
        }
        if !parsed_anns.is_empty() {
            self.annotations = parsed_anns;
            self.next_id = next_id;
            self.next_step = (max_step + 1).min(99);
        } else if parsed_ann_count == Some(0)
            || (parsed_template.is_some() && parsed_template != Some(TemplateKind::DemoShot))
        {
            self.annotations.clear();
            self.next_id = 1;
            self.next_step = 1;
        }
        self.composite_dirty = true;
        self.ensure_composite();
        true
    }
}

fn parse_annotation_line(v: &str, id: u32) -> Option<Annotation> {
    let parts: Vec<&str> = v.split(',').collect();
    if parts.len() < 5 {
        return None;
    }
    let kind_tag = parts[0];
    let color = u32::from_str_radix(parts[1], 16).ok()? & 0x00FF_FFFF;
    let thickness = parts[2].parse::<i32>().ok()?.clamp(1, 16);
    let kind = match kind_tag {
        "arrow" if parts.len() >= 7 => AnnotationKind::Arrow {
            x0: parts[3].parse().ok()?,
            y0: parts[4].parse().ok()?,
            x1: parts[5].parse().ok()?,
            y1: parts[6].parse().ok()?,
        },
        "rect" if parts.len() >= 8 => AnnotationKind::Rect {
            x0: parts[3].parse().ok()?,
            y0: parts[4].parse().ok()?,
            x1: parts[5].parse().ok()?,
            y1: parts[6].parse().ok()?,
            filled: parts[7] == "1",
        },
        "highlight" if parts.len() >= 7 => AnnotationKind::Highlight {
            x0: parts[3].parse().ok()?,
            y0: parts[4].parse().ok()?,
            x1: parts[5].parse().ok()?,
            y1: parts[6].parse().ok()?,
        },
        "redact" if parts.len() >= 8 => AnnotationKind::Redact {
            x0: parts[3].parse().ok()?,
            y0: parts[4].parse().ok()?,
            x1: parts[5].parse().ok()?,
            y1: parts[6].parse().ok()?,
            style: RedactStyle::from_id_str(parts[7])?,
        },
        "step" if parts.len() >= 6 => AnnotationKind::Step {
            x: parts[3].parse().ok()?,
            y: parts[4].parse().ok()?,
            number: parts[5].parse::<u32>().ok()?.clamp(1, 99),
        },
        "line" if parts.len() >= 7 => AnnotationKind::Line {
            x0: parts[3].parse().ok()?,
            y0: parts[4].parse().ok()?,
            x1: parts[5].parse().ok()?,
            y1: parts[6].parse().ok()?,
        },
        "pen" if parts.len() >= 5 => {
            let mut points = Vec::new();
            let mut i = 3;
            while i + 1 < parts.len() {
                points.push((parts[i].parse().ok()?, parts[i + 1].parse().ok()?));
                i += 2;
            }
            if points.is_empty() {
                return None;
            }
            AnnotationKind::Pen { points }
        }
        _ => return None,
    };
    Some(Annotation { id, kind, color, thickness })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::*;

    #[test]
    fn bmp_encode_decode_roundtrip() {
        let mut img = CanvasImage::new(19, 13, 0x102030);
        img.put_px(0, 0, 0xF43F5E);
        img.put_px(18, 12, 0x38BDF8);
        img.fill_rect(4, 3, 7, 5, 0x10B981);
        let bytes = encode_bmp(&img).expect("encode_bmp");
        assert_eq!(&bytes[..2], b"BM");
        let decoded = decode_bmp(&bytes).expect("decode_bmp");
        assert_eq!(decoded, img);
        assert!(decode_image_auto(&bytes) == Some(img));
    }

    #[test]
    fn ppm_p6_and_p3_roundtrip_and_malformed_rejection() {
        let mut img = CanvasImage::new(7, 5, 0x0A141E);
        img.put_px(2, 1, 0xFF00AA);
        img.put_px(6, 4, 0x11EE22);
        let p6 = encode_ppm(&img).expect("encode_ppm");
        assert!(p6.starts_with(b"P6\n7 5\n255\n"));
        assert_eq!(decode_ppm(&p6), Some(img.clone()));

        // ASCII P3 with comments and non-255 maxval (15 -> 255 scaling)
        let p3 = b"P3\n# comment line\n2 1\n# maxval\n15\n15 0 0  0 15 15\n";
        let dec = decode_ppm(p3).expect("decode P3");
        assert_eq!(dec.width, 2);
        assert_eq!(dec.height, 1);
        assert_eq!(dec.get_px(0, 0), 0xFF0000);
        assert_eq!(dec.get_px(1, 0), 0x00FFFF);

        // Reject truncated / invalid PPMs without panicking
        assert!(decode_ppm(b"").is_none());
        assert!(decode_ppm(b"P6\n0 5\n255\n").is_none());
        assert!(decode_ppm(b"P6\n3000 3000\n255\n").is_none());
        assert!(decode_ppm(&p6[..p6.len() - 1]).is_none());
    }

    #[test]
    fn arrow_rect_highlight_and_pen_rasterize_pixels() {
        let mut img = CanvasImage::new(120, 80, 0x101010);
        img.render_annotation(&Annotation {
            id: 1,
            kind: AnnotationKind::Rect { x0: 10, y0: 10, x1: 50, y1: 40, filled: false },
            color: 0x38BDF8,
            thickness: 3,
        });
        assert_eq!(img.get_px(10, 10), 0x38BDF8);
        assert_eq!(img.get_px(30, 25), 0x101010); // interior untouched when outline-only

        // Highlight blends with underlying pixel (neither original nor pure opaque color)
        img.render_annotation(&Annotation {
            id: 2,
            kind: AnnotationKind::Highlight { x0: 20, y0: 20, x1: 40, y1: 30 },
            color: 0xF59E0B,
            thickness: 4,
        });
        let blended = img.get_px(30, 25);
        assert_ne!(blended, 0x101010);
        assert_ne!(blended, 0xF59E0B);

        // Arrow paints shaft and arrowhead tip
        img.render_annotation(&Annotation {
            id: 3,
            kind: AnnotationKind::Arrow { x0: 60, y0: 70, x1: 100, y1: 20 },
            color: 0xF43F5E,
            thickness: 4,
        });
        assert_eq!(img.get_px(60, 70), 0xF43F5E);
        assert_eq!(img.get_px(100, 20), 0xF43F5E);

        // Pen paints freehand vertices
        img.render_annotation(&Annotation {
            id: 4,
            kind: AnnotationKind::Pen { points: vec![(5, 60), (20, 65), (35, 72)] },
            color: 0x10B981,
            thickness: 4,
        });
        assert_eq!(img.get_px(20, 65), 0x10B981);
    }

    #[test]
    fn redact_mosaic_averages_blocks_and_hides_detail() {
        let mut img = CanvasImage::new(40, 40, 0x000000);
        // Alternating black & white stripes inside 10..30 x 10..30
        for y in 10..30 {
            for x in 10..30 {
                if x % 2 == 0 {
                    img.put_px(x, y, 0xFFFFFF);
                }
            }
        }
        assert_eq!(img.get_px(12, 15), 0xFFFFFF);
        assert_eq!(img.get_px(13, 15), 0x000000);

        img.draw_redact(10, 10, 29, 29, RedactStyle::Mosaic, 0x0F172A);
        // After mosaic pixelation, adjacent interior pixels in same 10x10 block are identical gray (~0x7F7F7F)
        let p1 = img.get_px(12, 15);
        let p2 = img.get_px(13, 15);
        assert_eq!(p1, p2);
        let (r, g, b) = rgb_unpack(p1);
        assert!((120..=135).contains(&r) && r == g && g == b);
    }

    #[test]
    fn step_badge_and_measure_line_render_cleanly() {
        let mut img = CanvasImage::new(100, 80, 0x111827);
        img.draw_step_badge(40, 40, 7, 4, 0xF43F5E);
        // Outer white ring around radius 13..15
        assert_eq!(img.get_px(40 + 14, 40), 0xF8FAFC);
        // Interior filled circle color
        assert_eq!(img.get_px(40 + 8, 40), 0xF43F5E);

        img.draw_measure_line(10, 70, 90, 70, 3, 0xA3E635);
        assert_eq!(img.get_px(50, 70), 0xA3E635);
        // Perpendicular end cap ticks exist above/below line endpoints
        assert_eq!(img.get_px(10, 66), 0xA3E635);
        assert_eq!(img.get_px(90, 74), 0xA3E635);
    }

    #[test]
    fn undo_redo_delete_and_clear_workflow() {
        let mut eng = SnapNoteEngine::new_demo();
        let initial = eng.annotations.len();
        assert_eq!(initial, 6);

        eng.set_tool(ToolKind::Rect);
        eng.begin_stroke(30, 30);
        eng.update_stroke(120, 90);
        assert!(eng.finish_stroke());
        assert_eq!(eng.annotations.len(), initial + 1);
        assert_eq!(eng.undo_stack.len(), 1);

        assert!(eng.undo());
        assert_eq!(eng.annotations.len(), initial);
        assert_eq!(eng.redo_stack.len(), 1);

        assert!(eng.redo());
        assert_eq!(eng.annotations.len(), initial + 1);

        // Delete top-most visible layer (index = annotations.len() - 1)
        assert!(eng.delete_layer_by_index(eng.annotations.len() - 1));
        assert_eq!(eng.annotations.len(), initial);

        // Clear all, then undo recovers everything
        assert!(eng.clear_annotations());
        assert!(eng.annotations.is_empty());
        assert!(eng.undo());
        assert_eq!(eng.annotations.len(), initial);
    }

    #[test]
    fn zoom_and_pan_coordinate_roundtrip() {
        let mut eng = SnapNoteEngine::new_demo();
        let vp = viewport_rect();
        assert_eq!(eng.zoom_pct(), 100);
        let (wx, wy) = eng.canvas_to_window(vp, 200, 150);
        let (cx, cy) = eng.window_to_canvas(vp, wx, wy);
        assert_eq!((cx, cy), (200, 150));

        eng.zoom_in(); // 150%
        assert_eq!(eng.zoom_pct(), 150);
        eng.pan_by(24, -18);
        let (wx2, wy2) = eng.canvas_to_window(vp, 280, 180);
        let (cx2, cy2) = eng.window_to_canvas(vp, wx2, wy2);
        assert!((cx2 - 280).abs() <= 1 && (cy2 - 180).abs() <= 1);

        eng.zoom_reset();
        assert_eq!((eng.zoom_pct(), eng.pan_x, eng.pan_y), (100, 0, 0));
    }

    #[test]
    fn session_serialize_and_deserialize_roundtrip() {
        let mut eng = SnapNoteEngine::new_demo();
        eng.set_tool(ToolKind::Highlight);
        eng.set_color(3);
        eng.set_stroke(StrokeWidth::Thick);
        eng.redact_style = RedactStyle::Solid;
        eng.save_name = String::from("bug_report_42.bmp");
        eng.set_tool(ToolKind::Pen);
        eng.begin_stroke(15, 25);
        eng.update_stroke(25, 35);
        eng.update_stroke(40, 42);
        assert!(eng.finish_stroke());

        let saved = eng.serialize_session();
        let mut restored = SnapNoteEngine::new_demo();
        restored.load_template(TemplateKind::LightPaper);
        assert!(restored.deserialize_session(&saved));
        assert_eq!(restored.tool, ToolKind::Pen);
        assert_eq!(restored.color_idx, 3);
        assert_eq!(restored.stroke, StrokeWidth::Thick);
        assert_eq!(restored.redact_style, RedactStyle::Solid);
        assert_eq!(restored.save_name, "bug_report_42.bmp");
        assert_eq!(restored.annotations.len(), eng.annotations.len());
        assert_eq!(restored.active_template, Some(TemplateKind::DemoShot));

        // Corrupt input must be rejected gracefully
        assert!(!restored.deserialize_session("NOT_A_VALID_HEADER\ntool=arrow\n"));
    }

    #[test]
    fn filename_sanitization_and_extensions() {
        assert_eq!(format_save_path("capture_01.bmp", false), "/home/capture_01.bmp");
        assert_eq!(format_save_path("capture_01.bmp", true), "/home/capture_01.ppm");
        assert_eq!(format_save_path("my shot! / ../test", false), "/home/myshot.test.bmp");
        assert_eq!(format_save_path("   ...   ", true), "/home/snapnote_01.ppm");
    }

    #[test]
    fn layout_rects_fit_window_and_never_overlap() {
        let win = Rect::from_xywh(0, 0, WIN_W as i32, WIN_H as i32);

        // Top toolbar items
        let mut top_rects = Vec::new();
        for t in ToolKind::ALL { top_rects.push(tool_rect(t)); }
        top_rects.push(undo_rect());
        top_rects.push(redo_rect());
        top_rects.push(clear_rect());
        top_rects.push(save_bmp_rect());
        top_rects.push(save_ppm_rect());
        for (i, &a) in top_rects.iter().enumerate() {
            assert_eq!(a.intersect(win), a, "top rect {i} out of bounds");
            for (j, &b) in top_rects.iter().enumerate().skip(i + 1) {
                assert!(a.intersect(b).is_empty(), "top rects {i} and {j} overlap");
            }
        }

        // Sub-toolbar items
        let mut sub_rects = Vec::new();
        for idx in 0..COLOR_COUNT { sub_rects.push(color_swatch_rect(idx)); }
        for sw in StrokeWidth::ALL { sub_rects.push(stroke_rect(sw)); }
        sub_rects.push(toggle_mode_rect());
        for tpl in TemplateKind::ALL { sub_rects.push(template_rect(tpl)); }
        sub_rects.push(zoom_out_rect());
        sub_rects.push(zoom_reset_rect());
        sub_rects.push(zoom_in_rect());
        for (i, &a) in sub_rects.iter().enumerate() {
            assert_eq!(a.intersect(win), a, "sub rect {i} out of bounds");
            for (j, &b) in sub_rects.iter().enumerate().skip(i + 1) {
                assert!(a.intersect(b).is_empty(), "sub rects {i} and {j} overlap");
            }
        }

        // Sidebar and Viewport disjoint and inside window
        assert!(sidebar_rect().intersect(viewport_rect()).is_empty());
        assert!(sidebar_rect().intersect(status_rect()).is_empty());
        assert!(viewport_rect().intersect(status_rect()).is_empty());

        // Hit-test Files tab center and verify exact QEMU interact_click math
        let files_tab = sidebar_tab_rect(SidebarTab::Files);
        let cx = (files_tab.left + files_tab.right) / 2;
        let cy = (files_tab.top + files_tab.bottom) / 2;
        assert_eq!(hit_test(cx, cy, SidebarTab::Layers, 5, 0), Some(HitTarget::SidebarTab(SidebarTab::Files)));
        assert_eq!((WIN_X + cx, WIN_Y + cy), (237, 189));
    }

    #[test]
    fn template_generation_and_export_consistency() {
        let mut eng = SnapNoteEngine::new_demo();
        let exported = eng.render_export_image();
        let composite = eng.ensure_composite().clone();
        assert_eq!(exported, composite);
        assert_eq!((exported.width, exported.height), (DEFAULT_CANVAS_W, DEFAULT_CANVAS_H));

        for tpl in TemplateKind::ALL {
            eng.load_template(tpl);
            let img = eng.ensure_composite();
            assert_eq!((img.width, img.height), (DEFAULT_CANVAS_W, DEFAULT_CANVAS_H));
            assert!(!tpl.label().is_empty());
        }
    }

    #[test]
    fn studio_controls_filename_editing_and_image_loading() {
        let mut eng = SnapNoteEngine::new_demo();
        assert_eq!(eng.active_color_name(), "Rose");
        eng.cycle_color();
        assert_eq!(eng.active_color_name(), "Amber");
        assert_eq!(eng.mode_toggle_label(), "Redact: Mosaic");
        eng.toggle_mode();
        assert_eq!(eng.mode_toggle_label(), "Redact: Solid");
        eng.set_tool(ToolKind::Rect);
        assert_eq!(eng.mode_toggle_label(), "Rect: Line");
        eng.toggle_mode();
        assert_eq!(eng.mode_toggle_label(), "Rect: Fill");

        assert_eq!(StrokeWidth::Thin.next(), StrokeWidth::Medium);
        assert_eq!(StrokeWidth::Thin.prev(), StrokeWidth::Thick);
        assert_eq!(BrowseDir::Home.path(), "/home");
        assert_eq!(BrowseDir::AppData.path(), "/home/.appdata/snapnote");
        assert_eq!(format_file_size(512), "512B");
        assert_eq!(format_file_size(4096), "4K");
        assert_eq!(format_file_size(2 * 1024 * 1024), "2.0M");

        // Live draft readout and cancel
        eng.begin_stroke(10, 10);
        eng.update_stroke(60, 40);
        assert_eq!(eng.draft.as_ref().and_then(|d| d.dimension_readout()).as_deref(), Some("50 x 30 px"));
        eng.cancel_stroke();
        assert!(eng.draft.is_none());

        // Visible layer selection & deletion
        eng.select_visible_layer(0);
        let before = eng.annotations.len();
        assert!(eng.delete_selected_layer());
        assert_eq!(eng.annotations.len(), before - 1);

        // Filename input typing + backspace
        eng.save_name.clear();
        eng.filename_focused = true;
        for &b in b"shot_9!" {
            let _ = eng.type_filename_char(b);
        }
        assert_eq!(eng.save_name, "shot_9");
        assert!(eng.type_filename_char(0x7F));
        assert_eq!(eng.save_name, "shot_");

        // Large image auto-zoom
        let big = CanvasImage::new(1024, 768, 0x223344);
        eng.load_image(big, "desktop.bmp");
        assert_eq!(eng.zoom_pct(), 50);
        eng.zoom_out(); // stays clamped at 50%
        assert_eq!(eng.zoom_pct(), 50);

        // Touch layout helpers for host coverage
        assert!(!toolbar_rect().is_empty());
        assert!(!subbar_rect().is_empty());
        assert_eq!(eng.sidebar_tab, SidebarTab::Layers);
        assert_eq!(eng.browse_dir, BrowseDir::Home);
        assert!(eng.file_entries.is_empty());
        assert!(eng.selected_file.is_none());
        assert!(eng.cursor_canvas.is_none());
    }

    #[test]
    fn blank_template_session_roundtrip_does_not_leak_demo_annotations() {
        let mut eng = SnapNoteEngine::new_demo();
        eng.load_template(TemplateKind::DarkBoard);
        assert!(eng.annotations.is_empty());
        let saved = eng.serialize_session();

        let mut restored = SnapNoteEngine::new_demo();
        assert_eq!(restored.annotations.len(), 6);
        assert!(restored.deserialize_session(&saved));
        assert_eq!(restored.active_template, Some(TemplateKind::DarkBoard));
        assert!(restored.annotations.is_empty());
    }

    #[test]
    fn keyboard_navigation_tool_cycling_and_command_drawing() {
        let mut eng = SnapNoteEngine::new_demo();
        assert_eq!(ToolKind::Arrow.next(), ToolKind::Rect);
        assert_eq!(ToolKind::Arrow.prev(), ToolKind::Line);

        // Layer up/down selection
        assert!(eng.select_next_layer());
        assert_eq!(eng.selected_layer, Some(5)); // newest layer (#6)
        assert!(eng.select_next_layer());
        assert_eq!(eng.selected_layer, Some(4));
        assert!(eng.select_prev_layer());
        assert_eq!(eng.selected_layer, Some(5));

        // File up/down selection
        eng.file_entries = vec![
            FileEntry {
                name: String::from("a.bmp"),
                path: String::from("/home/a.bmp"),
                size: 1024,
                is_ppm: false,
            },
            FileEntry {
                name: String::from("b.ppm"),
                path: String::from("/home/b.ppm"),
                size: 2048,
                is_ppm: true,
            },
        ];
        assert!(eng.select_next_file());
        assert_eq!(eng.selected_file, Some(0));
        assert!(eng.select_next_file());
        assert_eq!(eng.selected_file, Some(1));
        assert!(eng.select_prev_file());
        assert_eq!(eng.selected_file, Some(0));

        // Save name sanitization & clear
        eng.set_save_name("  report / 2026!.bmp ");
        assert_eq!(eng.save_name, "report2026.bmp");
        eng.clear_save_name();
        assert!(eng.save_name.is_empty());
        eng.set_save_name("   ");
        assert_eq!(eng.save_name, "snapnote_01.bmp");

        // Structured draw commands across tools
        let base_count = eng.annotations.len();
        assert!(eng.add_annotation_from_command("rect 20,20 120,90"));
        assert!(eng.add_annotation_from_command("step 250,140"));
        assert!(eng.add_annotation_from_command("pen 10,10 30,20 50,15"));
        assert!(eng.add_annotation_from_command("line 40,40 140,40"));
        assert!(eng.add_annotation_from_command("highlight 40,200 180,220"));
        assert!(eng.add_annotation_from_command("redact 50,50 130,90"));
        assert_eq!(eng.annotations.len(), base_count + 6);
        assert!(!eng.add_annotation_from_command(""));
        assert!(!eng.add_annotation_from_command("arrow only_one_arg"));

        // Verify updated Files tab buttons & layer label/delete rects are disjoint
        let r_home = browse_dir_rect(BrowseDir::Home);
        let r_app = browse_dir_rect(BrowseDir::AppData);
        let r_rel = refresh_files_rect();
        assert!(r_home.intersect(r_app).is_empty());
        assert!(r_app.intersect(r_rel).is_empty());
        assert!(r_home.intersect(r_rel).is_empty());
        for row in 0..SIDEBAR_VISIBLE_ROWS {
            assert!(layer_row_label_rect(row).intersect(layer_delete_rect(row)).is_empty());
        }
    }
}
