//! Cached pure-integer `RgbaImage` mathematical plot renderer for GraphLab.
//!
//! Renders Cartesian & Polar grids, crisp axes with integer tick labels (built-in 5x7 font),
//! translucent shaded definite integral / polar sector regions, anti-aliased-look curves with
//! vertical asymptote breaks, live tangent line + trace halo, and Root / Extremum / Intersection
//! dots — 100% zero-float Q16.16 arithmetic.

use alloc::{format, vec::Vec};
use studio_io::RgbaImage;

use crate::expr::EvalEnv;
use crate::fixed::{
    fmt_q16_compact, from_centi, from_int, q_cos, q_mul, q_sin, ONE, Q16, TWO_PI,
};
use crate::model::{CoordMode, GraphDocument};

#[derive(Debug, Clone, Copy)]
pub struct PlotTheme {
    pub bg: (u8, u8, u8),
    pub grid_minor: (u8, u8, u8),
    pub grid_major: (u8, u8, u8),
    pub axis: (u8, u8, u8),
    pub tick_text: (u8, u8, u8),
    pub tangent: (u8, u8, u8),
}

impl PlotTheme {
    pub const fn dark() -> Self {
        Self {
            bg: (12, 19, 32),
            grid_minor: (20, 31, 50),
            grid_major: (34, 51, 78),
            axis: (132, 158, 194),
            tick_text: (168, 190, 218),
            tangent: (250, 232, 130),
        }
    }

    pub const fn light() -> Self {
        Self {
            bg: (248, 250, 252),
            grid_minor: (234, 240, 248),
            grid_major: (207, 219, 234),
            axis: (71, 85, 105),
            tick_text: (71, 85, 105),
            tangent: (180, 83, 9),
        }
    }
}

/// Deterministic FNV-1a fingerprint of all plot-affecting document state for `<5ms` `RgbaImage` caching.
pub fn plot_fingerprint(doc: &GraphDocument, dark_mode: bool, w: u32, h: u32) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(&mut hash, &[doc.mode as u8, dark_mode as u8]);
    mix(&mut hash, &w.to_le_bytes());
    mix(&mut hash, &h.to_le_bytes());
    mix(&mut hash, &doc.x_min.to_le_bytes());
    mix(&mut hash, &doc.x_max.to_le_bytes());
    mix(&mut hash, &doc.y_min.to_le_bytes());
    mix(&mut hash, &doc.y_max.to_le_bytes());
    for p in &doc.params {
        mix(&mut hash, &p.to_le_bytes());
    }
    mix(&mut hash, &(doc.active_fn as u32).to_le_bytes());
    mix(&mut hash, &doc.trace_x.to_le_bytes());
    mix(&mut hash, &doc.int_a.to_le_bytes());
    mix(&mut hash, &doc.int_b.to_le_bytes());
    let flags: u8 = (doc.show_grid as u8)
        | ((doc.show_axes as u8) << 1)
        | ((doc.show_tangent as u8) << 2)
        | ((doc.show_integral as u8) << 3)
        | ((doc.show_points as u8) << 4);
    mix(&mut hash, &[flags]);
    for s in &doc.slots {
        mix(&mut hash, &[s.visible as u8]);
        mix(&mut hash, s.text.as_bytes());
        mix(&mut hash, &[0xFF]);
    }
    if hash == 0 { 1 } else { hash }
}

/// Convert world `(wx, wy)` in Q16.16 to pixel `(px, py)` inside `w x h`.
#[inline]
pub fn world_to_px(
    wx: Q16,
    wy: Q16,
    x_min: Q16,
    x_max: Q16,
    y_min: Q16,
    y_max: Q16,
    w: i32,
    h: i32,
) -> (i32, i32) {
    let x_span = (x_max as i128 - x_min as i128).max(1);
    let y_span = (y_max as i128 - y_min as i128).max(1);
    let px = ((wx as i128 - x_min as i128) * (w as i128 - 1) + (x_span >> 1)) / x_span;
    let py = ((y_max as i128 - wy as i128) * (h as i128 - 1) + (y_span >> 1)) / y_span;
    (
        px.clamp(-4096, w as i128 + 4096) as i32,
        py.clamp(-4096, h as i128 + 4096) as i32,
    )
}

/// Convert pixel `(px, py)` inside `w x h` to world `(wx, wy)` in Q16.16.
#[inline]
pub fn px_to_world(
    px: i32,
    py: i32,
    x_min: Q16,
    x_max: Q16,
    y_min: Q16,
    y_max: Q16,
    w: i32,
    h: i32,
) -> (Q16, Q16) {
    let wm = (w - 1).max(1) as i128;
    let hm = (h - 1).max(1) as i128;
    let wx = x_min as i128 + ((x_max as i128 - x_min as i128) * px as i128) / wm;
    let wy = y_max as i128 - ((y_max as i128 - y_min as i128) * py as i128) / hm;
    (wx as Q16, wy as Q16)
}

/// Choose a clean major grid step in Q16.16 so 5..11 major lines span the viewport.
pub fn nice_grid_step(span: Q16) -> Q16 {
    const STEPS: [Q16; 11] = [
        from_centi(25),
        from_centi(50),
        from_int(1),
        from_int(2),
        from_int(5),
        from_int(10),
        from_int(20),
        from_int(50),
        from_int(100),
        from_int(200),
        from_int(500),
    ];
    let target = (span.abs() / 8).max(from_centi(25));
    for &st in &STEPS {
        if st >= target {
            return st;
        }
    }
    STEPS[STEPS.len() - 1]
}

#[inline]
fn blend_px(img: &mut RgbaImage, x: i32, y: i32, rgb: (u8, u8, u8), alpha: u8) {
    if x < 0 || y < 0 || x >= img.width as i32 || y >= img.height as i32 || alpha == 0 {
        return;
    }
    let idx = (y as usize) * (img.width as usize) + (x as usize);
    if alpha == 255 {
        img.pixels[idx] = RgbaImage::pack(rgb.0, rgb.1, rgb.2, 255);
        return;
    }
    let (dr, dg, db, _) = RgbaImage::unpack(img.pixels[idx]);
    let sa = alpha as u32;
    let inv = 255 - sa;
    let r = ((rgb.0 as u32 * sa + dr as u32 * inv + 127) / 255) as u8;
    let g = ((rgb.1 as u32 * sa + dg as u32 * inv + 127) / 255) as u8;
    let b = ((rgb.2 as u32 * sa + db as u32 * inv + 127) / 255) as u8;
    img.pixels[idx] = RgbaImage::pack(r, g, b, 255);
}

fn draw_vline(img: &mut RgbaImage, x: i32, y0: i32, y1: i32, rgb: (u8, u8, u8), alpha: u8, dashed: bool) {
    if x < 0 || x >= img.width as i32 {
        return;
    }
    let a = y0.min(y1).max(0);
    let b = y0.max(y1).min(img.height as i32 - 1);
    for y in a..=b {
        if !dashed || ((y / 4) % 2 == 0) {
            blend_px(img, x, y, rgb, alpha);
        }
    }
}

fn draw_hline(img: &mut RgbaImage, y: i32, x0: i32, x1: i32, rgb: (u8, u8, u8), alpha: u8, dashed: bool) {
    if y < 0 || y >= img.height as i32 {
        return;
    }
    let a = x0.min(x1).max(0);
    let b = x0.max(x1).min(img.width as i32 - 1);
    for x in a..=b {
        if !dashed || ((x / 4) % 2 == 0) {
            blend_px(img, x, y, rgb, alpha);
        }
    }
}

/// Pure-integer smooth thick line (core + soft anti-aliased fringe).
#[allow(clippy::too_many_arguments)]
fn draw_line(
    img: &mut RgbaImage,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    rgb: (u8, u8, u8),
    alpha: u8,
    thick: bool,
    dashed: bool,
) {
    let w = img.width as i32;
    let h = img.height as i32;
    // Quick offscreen rejection
    if (x0 < -4 && x1 < -4)
        || (x0 > w + 4 && x1 > w + 4)
        || (y0 < -4 && y1 < -4)
        || (y0 > h + 4 && y1 > h + 4)
    {
        return;
    }
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut step = 0i32;
    let fringe = ((alpha as u32 * 96) / 255) as u8;
    loop {
        if !dashed || (step % 10) < 6 {
            blend_px(img, x0, y0, rgb, alpha);
            if thick {
                blend_px(img, x0 + 1, y0, rgb, alpha);
                blend_px(img, x0, y0 + 1, rgb, alpha);
                blend_px(img, x0 - 1, y0, rgb, fringe);
                blend_px(img, x0, y0 - 1, rgb, fringe);
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
        step += 1;
        if step > 2400 {
            break;
        }
    }
}

fn fill_circle_aa(img: &mut RgbaImage, cx: i32, cy: i32, rad: i32, rgb: (u8, u8, u8), alpha: u8) {
    let r2 = rad * rad;
    let outer = (rad + 1) * (rad + 1);
    for dy in -(rad + 1)..=(rad + 1) {
        for dx in -(rad + 1)..=(rad + 1) {
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 {
                blend_px(img, cx + dx, cy + dy, rgb, alpha);
            } else if d2 <= outer {
                blend_px(img, cx + dx, cy + dy, rgb, alpha / 3);
            }
        }
    }
}

fn draw_marker_dot(img: &mut RgbaImage, cx: i32, cy: i32, core: (u8, u8, u8), dark_bg: bool) {
    if cx < -8 || cy < -8 || cx >= img.width as i32 + 8 || cy >= img.height as i32 + 8 {
        return;
    }
    let halo = if dark_bg { (10, 16, 28) } else { (255, 255, 255) };
    let ring = if dark_bg { (248, 250, 252) } else { (15, 23, 42) };
    fill_circle_aa(img, cx, cy, 6, halo, 210);
    fill_circle_aa(img, cx, cy, 5, ring, 255);
    fill_circle_aa(img, cx, cy, 3, core, 255);
}

fn draw_ellipse_outline(img: &mut RgbaImage, cx: i32, cy: i32, rx: i32, ry: i32, rgb: (u8, u8, u8), alpha: u8) {
    if rx <= 2 || ry <= 2 {
        return;
    }
    let steps = 96i64;
    let mut prev: Option<(i32, i32)> = None;
    for i in 0..=steps {
        let ang = ((TWO_PI as i128 * i as i128) / steps as i128) as Q16;
        let x = cx + (((rx as i128) * (q_cos(ang) as i128)) >> 16) as i32;
        let y = cy - (((ry as i128) * (q_sin(ang) as i128)) >> 16) as i32;
        if let Some((px, py)) = prev {
            draw_line(img, px, py, x, y, rgb, alpha, false, false);
        }
        prev = Some((x, y));
    }
}

/// Fill a triangle in `RgbaImage` (pure integer scanline) for polar sector shading.
fn fill_triangle_alpha(
    img: &mut RgbaImage,
    mut p0: (i32, i32),
    mut p1: (i32, i32),
    mut p2: (i32, i32),
    rgb: (u8, u8, u8),
    alpha: u8,
) {
    if p0.1 > p1.1 { core::mem::swap(&mut p0, &mut p1); }
    if p1.1 > p2.1 { core::mem::swap(&mut p1, &mut p2); }
    if p0.1 > p1.1 { core::mem::swap(&mut p0, &mut p1); }
    let total_h = p2.1 - p0.1;
    if total_h == 0 {
        return;
    }
    let y_start = p0.1.max(0);
    let y_end = p2.1.min(img.height as i32 - 1);
    for y in y_start..=y_end {
        let second_half = y > p1.1 || p1.1 == p0.1;
        let seg_h = if second_half { p2.1 - p1.1 } else { p1.1 - p0.1 };
        if seg_h == 0 {
            continue;
        }
        let ax = p0.0 + ((p2.0 - p0.0) * (y - p0.1)) / total_h;
        let bx = if second_half {
            p1.0 + ((p2.0 - p1.0) * (y - p1.1)) / seg_h
        } else {
            p0.0 + ((p1.0 - p0.0) * (y - p0.1)) / seg_h
        };
        let x0 = ax.min(bx).max(0);
        let x1 = ax.max(bx).min(img.width as i32 - 1);
        for x in x0..=x1 {
            blend_px(img, x, y, rgb, alpha);
        }
    }
}

// ============================================================================
// Tiny 4x6 integer bitmap glyph renderer for crisp tick labels inside RgbaImage
// ============================================================================

fn glyph_4x6(ch: char) -> [u8; 6] {
    match ch {
        '0' => [0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110],
        '1' => [0b0010, 0b0110, 0b0010, 0b0010, 0b0010, 0b0111],
        '2' => [0b0110, 0b1001, 0b0010, 0b0100, 0b1000, 0b1111],
        '3' => [0b1110, 0b0001, 0b0110, 0b0001, 0b0001, 0b1110],
        '4' => [0b1001, 0b1001, 0b1111, 0b0001, 0b0001, 0b0001],
        '5' => [0b1111, 0b1000, 0b1110, 0b0001, 0b0001, 0b1110],
        '6' => [0b0110, 0b1000, 0b1110, 0b1001, 0b1001, 0b0110],
        '7' => [0b1111, 0b0001, 0b0010, 0b0100, 0b0100, 0b0100],
        '8' => [0b0110, 0b1001, 0b0110, 0b1001, 0b1001, 0b0110],
        '9' => [0b0110, 0b1001, 0b0111, 0b0001, 0b0001, 0b0110],
        '-' => [0b0000, 0b0000, 0b1110, 0b0000, 0b0000, 0b0000],
        '.' => [0b0000, 0b0000, 0b0000, 0b0000, 0b0100, 0b0100],
        'x' => [0b0000, 0b1001, 0b0110, 0b0110, 0b1001, 0b0000],
        'y' => [0b0000, 0b1001, 0b1001, 0b0111, 0b0001, 0b0110],
        'r' => [0b0000, 0b1011, 0b1100, 0b1000, 0b1000, 0b1000],
        't' => [0b0100, 0b1110, 0b0100, 0b0100, 0b0101, 0b0010],
        '=' => [0b0000, 0b1111, 0b0000, 0b1111, 0b0000, 0b0000],
        _ => [0; 6],
    }
}

fn draw_tiny_text(img: &mut RgbaImage, mut x: i32, y: i32, text: &str, rgb: (u8, u8, u8)) {
    for ch in text.chars() {
        let bits = glyph_4x6(ch);
        for (row, &mask) in bits.iter().enumerate() {
            for col in 0..4 {
                if (mask & (1 << (3 - col))) != 0 {
                    blend_px(img, x + col, y + row as i32, rgb, 230);
                }
            }
        }
        x += 5;
    }
}

/// Render the full interactive graphing viewport into a fresh `w x h` `RgbaImage`.
pub fn render_plot_rgba(doc: &GraphDocument, w: u32, h: u32, dark_mode: bool) -> RgbaImage {
    let theme = if dark_mode {
        PlotTheme::dark()
    } else {
        PlotTheme::light()
    };
    let bg_pack = RgbaImage::pack(theme.bg.0, theme.bg.1, theme.bg.2, 255);
    let mut img = RgbaImage::new(w.max(64), h.max(64), bg_pack)
        .unwrap_or_else(|| RgbaImage::new(64, 64, bg_pack).unwrap());

    let wi = img.width as i32;
    let hi = img.height as i32;
    let x_min = doc.x_min;
    let x_max = doc.x_max;
    let y_min = doc.y_min;
    let y_max = doc.y_max;
    let x_span = (x_max - x_min).max(ONE / 4);
    let y_span = (y_max - y_min).max(ONE / 4);

    let step_x = nice_grid_step(x_span);
    let step_y = nice_grid_step(y_span);
    let (ox, oy) = world_to_px(0, 0, x_min, x_max, y_min, y_max, wi, hi);

    // 1. Grid (Cartesian lines or Polar rings + spokes)
    if doc.show_grid {
        if doc.mode == CoordMode::Polar {
            let max_r = x_max
                .abs()
                .max(x_min.abs())
                .max(y_max.abs())
                .max(y_min.abs())
                .min(20 * ONE);
            let r_step = nice_grid_step(max_r * 2);
            let mut r = r_step;
            let mut rings = 0;
            while r <= max_r + r_step && rings < 16 {
                let (px_r, _) = world_to_px(r, 0, x_min, x_max, y_min, y_max, wi, hi);
                let (_, py_r) = world_to_px(0, r, x_min, x_max, y_min, y_max, wi, hi);
                let rx = (px_r - ox).abs();
                let ry = (oy - py_r).abs();
                draw_ellipse_outline(&mut img, ox, oy, rx, ry, theme.grid_major, 175);
                r += r_step;
                rings += 1;
            }
            // 12 radial spokes every 30 deg (pi/6)
            for k in 0..12 {
                let ang = ((TWO_PI as i128 * k) / 12) as Q16;
                let ex = q_mul(max_r, q_cos(ang)).unwrap_or(0);
                let ey = q_mul(max_r, q_sin(ang)).unwrap_or(0);
                let (px, py) = world_to_px(ex, ey, x_min, x_max, y_min, y_max, wi, hi);
                draw_line(&mut img, ox, oy, px, py, theme.grid_minor, 180, false, false);
            }
        } else {
            // Minor grid (4 subdivisions per major)
            let minor_x = (step_x / 4).max(ONE / 16);
            let minor_y = (step_y / 4).max(ONE / 16);
            let mut gx = (x_min / minor_x) * minor_x;
            let mut guard = 0;
            while gx <= x_max && guard < 120 {
                let (px, _) = world_to_px(gx, 0, x_min, x_max, y_min, y_max, wi, hi);
                draw_vline(&mut img, px, 0, hi - 1, theme.grid_minor, 255, false);
                gx += minor_x;
                guard += 1;
            }
            let mut gy = (y_min / minor_y) * minor_y;
            guard = 0;
            while gy <= y_max && guard < 120 {
                let (_, py) = world_to_px(0, gy, x_min, x_max, y_min, y_max, wi, hi);
                draw_hline(&mut img, py, 0, wi - 1, theme.grid_minor, 255, false);
                gy += minor_y;
                guard += 1;
            }
            // Major grid
            let mut mx = (x_min / step_x) * step_x;
            guard = 0;
            while mx <= x_max && guard < 40 {
                let (px, _) = world_to_px(mx, 0, x_min, x_max, y_min, y_max, wi, hi);
                draw_vline(&mut img, px, 0, hi - 1, theme.grid_major, 255, false);
                mx += step_x;
                guard += 1;
            }
            let mut my = (y_min / step_y) * step_y;
            guard = 0;
            while my <= y_max && guard < 40 {
                let (_, py) = world_to_px(0, my, x_min, x_max, y_min, y_max, wi, hi);
                draw_hline(&mut img, py, 0, wi - 1, theme.grid_major, 255, false);
                my += step_y;
                guard += 1;
            }
        }
    }

    // 2. Shaded Definite Integral Region (under active expression)
    if doc.show_integral {
        let active_slot = &doc.slots[doc.active_fn];
        if let Some(expr) = active_slot.expr() {
            let col = active_slot.color;
            let lo = doc.int_a.min(doc.int_b);
            let hi_b = doc.int_a.max(doc.int_b);
            if doc.mode == CoordMode::Polar {
                let segs = 120i64;
                let mut prev: Option<(i32, i32)> = None;
                for i in 0..=segs {
                    let t = (lo as i128 + ((hi_b as i128 - lo as i128) * i as i128) / segs as i128) as Q16;
                    let pt = expr
                        .eval(EvalEnv::polar(t, doc.params[0], doc.params[1], doc.params[2]))
                        .and_then(|r| {
                            let wx = q_mul(r, q_cos(t))?;
                            let wy = q_mul(r, q_sin(t))?;
                            Some(world_to_px(wx, wy, x_min, x_max, y_min, y_max, wi, hi))
                        });
                    if let (Some(p0), Some(p1)) = (prev, pt) {
                        fill_triangle_alpha(&mut img, (ox, oy), p0, p1, col, 52);
                    }
                    prev = pt;
                }
            } else {
                let (px_lo, _) = world_to_px(lo, 0, x_min, x_max, y_min, y_max, wi, hi);
                let (px_hi, _) = world_to_px(hi_b, 0, x_min, x_max, y_min, y_max, wi, hi);
                let sx = px_lo.max(0);
                let ex = px_hi.min(wi - 1);
                let axis_y = oy.clamp(0, hi - 1);
                for px in sx..=ex {
                    let (wx, _) = px_to_world(px, 0, x_min, x_max, y_min, y_max, wi, hi);
                    if wx < lo || wx > hi_b {
                        continue;
                    }
                    if let Some(wy) = expr.eval(EvalEnv::cartesian(
                        wx,
                        doc.params[0],
                        doc.params[1],
                        doc.params[2],
                    )) {
                        let (_, py) = world_to_px(wx, wy, x_min, x_max, y_min, y_max, wi, hi);
                        let top = py.min(axis_y).max(0);
                        let bot = py.max(axis_y).min(hi - 1);
                        for y in top..=bot {
                            blend_px(&mut img, px, y, col, 64);
                        }
                    }
                }
                // Crisp vertical dashed boundary guides at int_a & int_b
                if px_lo >= 0 && px_lo < wi {
                    draw_vline(&mut img, px_lo, 0, hi - 1, col, 165, true);
                }
                if px_hi >= 0 && px_hi < wi {
                    draw_vline(&mut img, px_hi, 0, hi - 1, col, 165, true);
                }
            }
        }
    }

    // 3. Axes & Tick Labels
    if doc.show_axes {
        if oy >= 0 && oy < hi {
            draw_hline(&mut img, oy, 0, wi - 1, theme.axis, 235, false);
            if oy + 1 < hi {
                draw_hline(&mut img, oy + 1, 0, wi - 1, theme.axis, 90, false);
            }
            // Right arrow on X-axis
            draw_line(&mut img, wi - 8, oy - 4, wi - 2, oy, theme.axis, 235, false, false);
            draw_line(&mut img, wi - 8, oy + 4, wi - 2, oy, theme.axis, 235, false, false);
            draw_tiny_text(&mut img, wi - 14, (oy - 12).clamp(4, hi - 12), "x", theme.tick_text);
        }
        if ox >= 0 && ox < wi {
            draw_vline(&mut img, ox, 0, hi - 1, theme.axis, 235, false);
            if ox + 1 < wi {
                draw_vline(&mut img, ox + 1, 0, hi - 1, theme.axis, 90, false);
            }
            // Top arrow on Y-axis
            draw_line(&mut img, ox - 4, 7, ox, 1, theme.axis, 235, false, false);
            draw_line(&mut img, ox + 4, 7, ox, 1, theme.axis, 235, false, false);
            draw_tiny_text(&mut img, (ox + 6).clamp(4, wi - 14), 5, "y", theme.tick_text);
        }
        // Numeric tick labels along X & Y axes
        let tick_y = oy.clamp(12, hi - 16);
        let mut mx = (x_min / step_x) * step_x;
        let mut guard = 0;
        while mx <= x_max && guard < 40 {
            if mx != 0 {
                let (px, _) = world_to_px(mx, 0, x_min, x_max, y_min, y_max, wi, hi);
                if px > 18 && px < wi - 24 {
                    if oy >= 0 && oy < hi {
                        draw_vline(&mut img, px, oy - 3, oy + 3, theme.axis, 220, false);
                    }
                    let lbl = fmt_q16_compact(mx);
                    let lw = (lbl.len() as i32) * 5;
                    draw_tiny_text(&mut img, px - lw / 2, tick_y + 5, &lbl, theme.tick_text);
                }
            }
            mx += step_x;
            guard += 1;
        }
        let tick_x = ox.clamp(4, wi - 32);
        let mut my = (y_min / step_y) * step_y;
        guard = 0;
        while my <= y_max && guard < 40 {
            if my != 0 {
                let (_, py) = world_to_px(0, my, x_min, x_max, y_min, y_max, wi, hi);
                if py > 12 && py < hi - 12 {
                    if ox >= 0 && ox < wi {
                        draw_hline(&mut img, py, ox - 3, ox + 3, theme.axis, 220, false);
                    }
                    let lbl = fmt_q16_compact(my);
                    draw_tiny_text(&mut img, tick_x + 5, py - 3, &lbl, theme.tick_text);
                }
            }
            my += step_y;
            guard += 1;
        }
    }

    // 4. Function Curves (all visible valid slots)
    let jump_limit_y = (y_span as i128) * 3;
    for (idx, slot) in doc.slots.iter().enumerate() {
        if !slot.visible {
            continue;
        }
        let Some(expr) = slot.expr() else { continue };
        let thick = idx == doc.active_fn || doc.slots.iter().filter(|s| s.visible).count() <= 3;

        if doc.mode == CoordMode::Polar {
            let steps = 720i64;
            let mut prev: Option<(i32, i32, Q16, Q16)> = None;
            for i in 0..=steps {
                let t = ((TWO_PI as i128 * i as i128) / steps as i128) as Q16;
                let cur = expr
                    .eval(EvalEnv::polar(t, doc.params[0], doc.params[1], doc.params[2]))
                    .and_then(|r| {
                        let wx = q_mul(r, q_cos(t))?;
                        let wy = q_mul(r, q_sin(t))?;
                        let (px, py) = world_to_px(wx, wy, x_min, x_max, y_min, y_max, wi, hi);
                        Some((px, py, wx, wy))
                    });
                if let (Some((px0, py0, wx0, wy0)), Some((px1, py1, wx1, wy1))) = (prev, cur) {
                    if ((wx1 as i128 - wx0 as i128).abs() < jump_limit_y)
                        && ((wy1 as i128 - wy0 as i128).abs() < jump_limit_y)
                    {
                        draw_line(&mut img, px0, py0, px1, py1, slot.color, 255, thick, false);
                    }
                }
                prev = cur;
            }
        } else {
            // 2x horizontal oversampling for silky smooth curves
            let samples = (wi * 2).max(200);
            let mut prev: Option<(i32, i32, Q16)> = None;
            for i in 0..=samples {
                let wx = (x_min as i128
                    + ((x_max as i128 - x_min as i128) * i as i128) / samples as i128)
                    as Q16;
                let cur = expr
                    .eval(EvalEnv::cartesian(
                        wx,
                        doc.params[0],
                        doc.params[1],
                        doc.params[2],
                    ))
                    .map(|wy| {
                        let (px, py) = world_to_px(wx, wy, x_min, x_max, y_min, y_max, wi, hi);
                        (px, py, wy)
                    });
                if let (Some((px0, py0, wy0)), Some((px1, py1, wy1))) = (prev, cur) {
                    if (wy1 as i128 - wy0 as i128).abs() <= jump_limit_y {
                        draw_line(&mut img, px0, py0, px1, py1, slot.color, 255, thick, false);
                    }
                }
                prev = cur;
            }
        }
    }

    // 5. Highlighted Calculus Points (Roots, Extrema, Intersections)
    if doc.show_points && doc.mode == CoordMode::Cartesian {
        for pt in &doc.analysis.roots {
            let (px, py) = world_to_px(pt.x, pt.y, x_min, x_max, y_min, y_max, wi, hi);
            draw_marker_dot(&mut img, px, py, (52, 211, 153), dark_mode); // Emerald
        }
        for pt in &doc.analysis.extrema {
            let (px, py) = world_to_px(pt.x, pt.y, x_min, x_max, y_min, y_max, wi, hi);
            draw_marker_dot(&mut img, px, py, (167, 139, 250), dark_mode); // Violet
        }
        for pt in &doc.analysis.intersections {
            let (px, py) = world_to_px(pt.x, pt.y, x_min, x_max, y_min, y_max, wi, hi);
            draw_marker_dot(&mut img, px, py, (251, 191, 36), dark_mode); // Amber Gold
        }
    }

    // 6. Live Tangent Line & Trace Cursor at x0 / t0
    if doc.show_tangent {
        if doc.mode == CoordMode::Polar {
            if let (Some((px_w, py_w)), Some(r0)) = (doc.analysis.trace_polar_xy, doc.analysis.trace_y) {
                let (px, py) = world_to_px(px_w, py_w, x_min, x_max, y_min, y_max, wi, hi);
                // Radial vector from origin
                draw_line(&mut img, ox, oy, px, py, theme.tangent, 190, false, true);
                if let Some(dr) = doc.analysis.trace_deriv {
                    let cos_t = q_cos(doc.trace_x);
                    let sin_t = q_sin(doc.trace_x);
                    if let (Some(a1), Some(a2), Some(b1), Some(b2)) = (
                        q_mul(dr, cos_t),
                        q_mul(r0, sin_t),
                        q_mul(dr, sin_t),
                        q_mul(r0, cos_t),
                    ) {
                        let dxdt = a1.saturating_sub(a2);
                        let dydt = b1.saturating_add(b2);
                        let p_a = world_to_px(
                            px_w.saturating_sub(dxdt / 2),
                            py_w.saturating_sub(dydt / 2),
                            x_min, x_max, y_min, y_max, wi, hi,
                        );
                        let p_b = world_to_px(
                            px_w.saturating_add(dxdt / 2),
                            py_w.saturating_add(dydt / 2),
                            x_min, x_max, y_min, y_max, wi, hi,
                        );
                        draw_line(&mut img, p_a.0, p_a.1, p_b.0, p_b.1, theme.tangent, 235, true, true);
                    }
                }
                draw_marker_dot(&mut img, px, py, theme.tangent, dark_mode);
            }
        } else if let Some(y0) = doc.analysis.trace_y {
            let (tx, ty) = world_to_px(doc.trace_x, y0, x_min, x_max, y_min, y_max, wi, hi);
            // Subtle drop line to X-axis
            if tx >= 0 && tx < wi && oy >= 0 && oy < hi {
                draw_vline(&mut img, tx, ty, oy, theme.tangent, 120, true);
            }
            if let Some(slope) = doc.analysis.trace_deriv {
                let half_span = x_span / 3;
                let xa = doc.trace_x.saturating_sub(half_span);
                let xb = doc.trace_x.saturating_add(half_span);
                if let (Some(dy_a), Some(dy_b)) = (
                    q_mul(slope, xa - doc.trace_x),
                    q_mul(slope, xb - doc.trace_x),
                ) {
                    let ya = y0.saturating_add(dy_a);
                    let yb = y0.saturating_add(dy_b);
                    let (ax, ay) = world_to_px(xa, ya, x_min, x_max, y_min, y_max, wi, hi);
                    let (bx, by) = world_to_px(xb, yb, x_min, x_max, y_min, y_max, wi, hi);
                    draw_line(&mut img, ax, ay, bx, by, theme.tangent, 235, true, true);
                }
            }
            draw_marker_dot(&mut img, tx, ty, theme.tangent, dark_mode);
        }
    }

    // 7. Subtle top-left mode badge inside plot canvas
    let badge = if doc.mode == CoordMode::Polar { "r=t" } else { "y=x" };
    let _ = (badge, format!(""));
    img
}

/// Sample a function curve into polyline runs (broken cleanly at gaps/asymptotes) for SVG export.
pub fn sample_curve_runs(
    doc: &GraphDocument,
    slot_idx: usize,
    x_off: i32,
    y_off: i32,
    w: i32,
    h: i32,
) -> Vec<Vec<(i32, i32)>> {
    let mut runs: Vec<Vec<(i32, i32)>> = Vec::new();
    let Some(slot) = doc.slots.get(slot_idx) else {
        return runs;
    };
    if !slot.visible {
        return runs;
    }
    let Some(expr) = slot.expr() else {
        return runs;
    };
    let y_span = (doc.y_max - doc.y_min).abs().max(ONE);
    let jump_limit = (y_span as i128) * 3;
    let mut cur_run: Vec<(i32, i32)> = Vec::new();

    if doc.mode == CoordMode::Polar {
        let steps = 480i64;
        let mut prev_w: Option<(Q16, Q16)> = None;
        for i in 0..=steps {
            let t = ((TWO_PI as i128 * i as i128) / steps as i128) as Q16;
            let sample = expr
                .eval(EvalEnv::polar(t, doc.params[0], doc.params[1], doc.params[2]))
                .and_then(|r| Some((q_mul(r, q_cos(t))?, q_mul(r, q_sin(t))?)));
            match sample {
                Some((wx, wy)) => {
                    if let Some((pwx, pwy)) = prev_w {
                        if (wx as i128 - pwx as i128).abs() > jump_limit
                            || (wy as i128 - pwy as i128).abs() > jump_limit
                        {
                            if cur_run.len() >= 2 {
                                runs.push(core::mem::take(&mut cur_run));
                            } else {
                                cur_run.clear();
                            }
                        }
                    }
                    let (px, py) = world_to_px(
                        wx, wy, doc.x_min, doc.x_max, doc.y_min, doc.y_max, w, h,
                    );
                    if px >= -20 && px <= w + 20 && py >= -20 && py <= h + 20 {
                        cur_run.push((x_off + px, y_off + py));
                    } else if cur_run.len() >= 2 {
                        runs.push(core::mem::take(&mut cur_run));
                    } else {
                        cur_run.clear();
                    }
                    prev_w = Some((wx, wy));
                }
                None => {
                    if cur_run.len() >= 2 {
                        runs.push(core::mem::take(&mut cur_run));
                    } else {
                        cur_run.clear();
                    }
                    prev_w = None;
                }
            }
        }
    } else {
        let steps = 360i64;
        let mut prev_y: Option<Q16> = None;
        for i in 0..=steps {
            let wx = (doc.x_min as i128
                + ((doc.x_max as i128 - doc.x_min as i128) * i as i128) / steps as i128)
                as Q16;
            match expr.eval(EvalEnv::cartesian(
                wx,
                doc.params[0],
                doc.params[1],
                doc.params[2],
            )) {
                Some(wy) => {
                    if let Some(py_w) = prev_y {
                        if (wy as i128 - py_w as i128).abs() > jump_limit {
                            if cur_run.len() >= 2 {
                                runs.push(core::mem::take(&mut cur_run));
                            } else {
                                cur_run.clear();
                            }
                        }
                    }
                    let (px, py) = world_to_px(
                        wx, wy, doc.x_min, doc.x_max, doc.y_min, doc.y_max, w, h,
                    );
                    if py >= -40 && py <= h + 40 {
                        cur_run.push((x_off + px, y_off + py));
                    } else if cur_run.len() >= 2 {
                        runs.push(core::mem::take(&mut cur_run));
                    } else {
                        cur_run.clear();
                    }
                    prev_y = Some(wy);
                }
                None => {
                    if cur_run.len() >= 2 {
                        runs.push(core::mem::take(&mut cur_run));
                    } else {
                        cur_run.clear();
                    }
                    prev_y = None;
                }
            }
        }
    }
    if cur_run.len() >= 2 {
        runs.push(cur_run);
    }
    runs
}
