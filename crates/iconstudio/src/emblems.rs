//! Crisp integer-only raster primitives and 10-icon Emblem Stamp Library for IconStudio Pro.
//! Zero floats (`#![deny(clippy::float_arithmetic)]` compliant) and heap-safe.

use alloc::vec::Vec;

use crate::model::{
    rgba_from_rgb, shade_rgb, tint_rgb, Canvas64, EmblemKind, CANVAS_SIZE,
};

/// Stamp a square brush block of size `brush_px` (`1`, `2`, or `4`) centered at `(cx, cy)`.
pub fn plot_brush_block(canvas: &mut Canvas64, cx: i32, cy: i32, brush_px: u32, rgba: u32) {
    let sz = brush_px.clamp(1, 4) as i32;
    let start = -(sz / 2);
    for dy in start..(start + sz) {
        for dx in start..(start + sz) {
            canvas.set(cx + dx, cy + dy, rgba);
        }
    }
}

/// Stamp a brush block with optional X/Y symmetry across the 64x64 canvas.
pub fn plot_brush_sym(
    canvas: &mut Canvas64,
    x: i32,
    y: i32,
    brush_px: u32,
    rgba: u32,
    sym_x: bool,
    sym_y: bool,
) {
    let max_i = (CANVAS_SIZE as i32) - 1;
    let mx = max_i - x;
    let my = max_i - y;
    plot_brush_block(canvas, x, y, brush_px, rgba);
    if sym_x {
        plot_brush_block(canvas, mx, y, brush_px, rgba);
    }
    if sym_y {
        plot_brush_block(canvas, x, my, brush_px, rgba);
    }
    if sym_x && sym_y {
        plot_brush_block(canvas, mx, my, brush_px, rgba);
    }
}

/// Bresenham integer line drawing with brush thickness and optional X/Y symmetry.
pub fn draw_line_sym(
    canvas: &mut Canvas64,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    brush_px: u32,
    rgba: u32,
    sym_x: bool,
    sym_y: bool,
) {
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..256 {
        plot_brush_sym(canvas, cx, cy, brush_px, rgba, sym_x, sym_y);
        if cx == x1 && cy == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            err += dx;
            cy += sy;
        }
    }
}

/// Integer rectangle drawing (outline or filled) with optional X/Y symmetry.
pub fn draw_rect_sym(
    canvas: &mut Canvas64,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    brush_px: u32,
    rgba: u32,
    filled: bool,
    sym_x: bool,
    sym_y: bool,
) {
    let min_x = x0.min(x1);
    let max_x = x0.max(x1);
    let min_y = y0.min(y1);
    let max_y = y0.max(y1);
    if filled {
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                plot_brush_sym(canvas, x, y, 1, rgba, sym_x, sym_y);
            }
        }
    } else {
        draw_line_sym(canvas, min_x, min_y, max_x, min_y, brush_px, rgba, sym_x, sym_y);
        draw_line_sym(canvas, max_x, min_y, max_x, max_y, brush_px, rgba, sym_x, sym_y);
        draw_line_sym(canvas, max_x, max_y, min_x, max_y, brush_px, rgba, sym_x, sym_y);
        draw_line_sym(canvas, min_x, max_y, min_x, min_y, brush_px, rgba, sym_x, sym_y);
    }
}

/// Integer ellipse drawing (outline or filled) bounded by `(x0, y0)..=(x1, y1)`.
pub fn draw_ellipse_sym(
    canvas: &mut Canvas64,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    brush_px: u32,
    rgba: u32,
    filled: bool,
    sym_x: bool,
    sym_y: bool,
) {
    let min_x = x0.min(x1);
    let max_x = x0.max(x1);
    let min_y = y0.min(y1);
    let max_y = y0.max(y1);
    let w = (max_x - min_x).max(1) as i64;
    let h = (max_y - min_y).max(1) as i64;
    // Center in half-pixel coordinates (2*x + 1)
    let cx2 = (min_x + max_x) as i64;
    let cy2 = (min_y + max_y) as i64;
    let rx2 = w; // 2 * rx
    let ry2 = h; // 2 * ry
    let rx_sq = (rx2 * rx2).max(1);
    let ry_sq = (ry2 * ry2).max(1);
    let rhs = rx_sq * ry_sq;

    let thick = (brush_px.clamp(1, 4) as i64) * 2;
    let inner_rx2 = (rx2 - thick).max(0);
    let inner_ry2 = (ry2 - thick).max(0);
    let irx_sq = inner_rx2 * inner_rx2;
    let iry_sq = inner_ry2 * inner_ry2;
    let irhs = irx_sq * iry_sq;

    for y in min_y..=max_y {
        let dy = (y as i64) * 2 - cy2;
        let dy_sq = dy * dy;
        for x in min_x..=max_x {
            let dx = (x as i64) * 2 - cx2;
            let dx_sq = dx * dx;
            let inside_outer = dx_sq * ry_sq + dy_sq * rx_sq <= rhs;
            if !inside_outer {
                continue;
            }
            if filled || inner_rx2 == 0 || inner_ry2 == 0 {
                plot_brush_sym(canvas, x, y, 1, rgba, sym_x, sym_y);
            } else {
                let inside_inner = dx_sq * iry_sq + dy_sq * irx_sq < irhs;
                if !inside_inner {
                    plot_brush_sym(canvas, x, y, 1, rgba, sym_x, sym_y);
                }
            }
        }
    }
}

/// Iterative heap-queue BFS flood fill (stack-safe on 64 KiB bare-metal stack).
pub fn flood_fill_single(canvas: &mut Canvas64, start_x: i32, start_y: i32, fill_rgba: u32) -> bool {
    let lim = CANVAS_SIZE as i32;
    if !(0..lim).contains(&start_x) || !(0..lim).contains(&start_y) {
        return false;
    }
    let target = canvas.get(start_x, start_y);
    if target == fill_rgba {
        return false;
    }
    let mut queue: Vec<(i32, i32)> = Vec::with_capacity(256);
    queue.push((start_x, start_y));
    canvas.set(start_x, start_y, fill_rgba);

    let mut head = 0usize;
    while head < queue.len() {
        let (x, y) = queue[head];
        head += 1;
        let neighbors = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
        for (nx, ny) in neighbors {
            if (0..lim).contains(&nx) && (0..lim).contains(&ny) && canvas.get(nx, ny) == target {
                canvas.set(nx, ny, fill_rgba);
                queue.push((nx, ny));
            }
        }
    }
    true
}

/// Flood fill with optional X/Y symmetry.
pub fn flood_fill_sym(
    canvas: &mut Canvas64,
    x: i32,
    y: i32,
    fill_rgba: u32,
    sym_x: bool,
    sym_y: bool,
) -> bool {
    let max_i = (CANVAS_SIZE as i32) - 1;
    let mut changed = flood_fill_single(canvas, x, y, fill_rgba);
    if sym_x {
        changed |= flood_fill_single(canvas, max_i - x, y, fill_rgba);
    }
    if sym_y {
        changed |= flood_fill_single(canvas, x, max_i - y, fill_rgba);
    }
    if sym_x && sym_y {
        changed |= flood_fill_single(canvas, max_i - x, max_i - y, fill_rgba);
    }
    changed
}

// ============================================================================
// Integer Geometry Helpers for Crisp Emblem Stamps
// ============================================================================

fn fill_circle(canvas: &mut Canvas64, cx: i32, cy: i32, r: i32, rgba: u32) {
    let r2 = r * r;
    for y in (cy - r)..=(cy + r) {
        let dy = y - cy;
        for x in (cx - r)..=(cx + r) {
            let dx = x - cx;
            if dx * dx + dy * dy <= r2 {
                canvas.set(x, y, rgba);
            }
        }
    }
}

fn fill_ellipse_exact(canvas: &mut Canvas64, cx: i32, cy: i32, rx: i32, ry: i32, rgba: u32) {
    let rx2 = (rx as i64) * (rx as i64);
    let ry2 = (ry as i64) * (ry as i64);
    let rhs = rx2 * ry2;
    for y in (cy - ry)..=(cy + ry) {
        let dy = (y - cy) as i64;
        for x in (cx - rx)..=(cx + rx) {
            let dx = (x - cx) as i64;
            if dx * dx * ry2 + dy * dy * rx2 <= rhs {
                canvas.set(x, y, rgba);
            }
        }
    }
}

fn fill_rounded_rect(
    canvas: &mut Canvas64,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    r: i32,
    rgba: u32,
) {
    let rad = r.min((x1 - x0) / 2).min((y1 - y0) / 2).max(0);
    let r2 = rad * rad;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let cx = if x < x0 + rad {
                x0 + rad
            } else if x > x1 - rad {
                x1 - rad
            } else {
                x
            };
            let cy = if y < y0 + rad {
                y0 + rad
            } else if y > y1 - rad {
                y1 - rad
            } else {
                y
            };
            let dx = x - cx;
            let dy = y - cy;
            if dx * dx + dy * dy <= r2 {
                canvas.set(x, y, rgba);
            }
        }
    }
}

fn stroke_thick_line(canvas: &mut Canvas64, x0: i32, y0: i32, x1: i32, y1: i32, r: i32, rgba: u32) {
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..256 {
        fill_circle(canvas, cx, cy, r, rgba);
        if cx == x1 && cy == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            err += dx;
            cy += sy;
        }
    }
}

/// Pure-integer scanline polygon rasterizer (even-odd fill rule).
pub fn fill_polygon(canvas: &mut Canvas64, pts: &[(i32, i32)], rgba: u32) {
    if pts.len() < 3 {
        return;
    }
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    for &(_, y) in pts {
        if y < min_y {
            min_y = y;
        }
        if y > max_y {
            max_y = y;
        }
    }
    min_y = min_y.max(0);
    max_y = max_y.min(CANVAS_SIZE as i32 - 1);

    let mut xs: Vec<i32> = Vec::with_capacity(16);
    for y in min_y..=max_y {
        xs.clear();
        let n = pts.len();
        // Sample at scanline center `y2 = 2*y + 1` to avoid vertex tie artifacts.
        let y2 = y * 2 + 1;
        for i in 0..n {
            let (x0, py0) = pts[i];
            let (x1, py1) = pts[(i + 1) % n];
            let ay = py0 * 2;
            let by = py1 * 2;
            if (ay <= y2 && by > y2) || (by <= y2 && ay > y2) {
                let num = ((x1 - x0) as i64) * ((y2 - ay) as i64);
                let den = (by - ay) as i64;
                let ix = x0 + (num / den) as i32;
                xs.push(ix);
            }
        }
        xs.sort_unstable();
        let mut idx = 0;
        while idx + 1 < xs.len() {
            let x_start = xs[idx].max(0);
            let x_end = xs[idx + 1].min(CANVAS_SIZE as i32 - 1);
            for x in x_start..=x_end {
                canvas.set(x, y, rgba);
            }
            idx += 2;
        }
    }
}

// ============================================================================
// 10 Crisp Geometric Emblem Stamps
// ============================================================================

/// Stamp a crisp geometric emblem onto `canvas` using `primary_rgb` plus automatic
/// specular highlight and depth shading.
pub fn stamp_emblem(canvas: &mut Canvas64, kind: EmblemKind, primary_rgb: u32) {
    let main = rgba_from_rgb(primary_rgb, 255);
    let hi = rgba_from_rgb(tint_rgb(primary_rgb, 130), 255);
    let sh = rgba_from_rgb(shade_rgb(primary_rgb, 110), 255);
    let deep = rgba_from_rgb(shade_rgb(primary_rgb, 180), 255);

    match kind {
        EmblemKind::Rocket => {
            // Subtle orbital trail ring behind rocket
            let ring = rgba_from_rgb(tint_rgb(primary_rgb, 160), 110);
            for x in 12..=52 {
                let dx = x - 32;
                let y = 37 + (dx * dx) / 72;
                if (10..56).contains(&y) {
                    canvas.blend(x, y, ring);
                    canvas.blend(x, y + 1, ring);
                }
            }
            // Twin side fins
            let fin_col = rgba_from_rgb(0xF43F5E, 255);
            let fin_hi = rgba_from_rgb(0xFB7185, 255);
            fill_polygon(canvas, &[(23, 35), (14, 46), (22, 46), (25, 41)], fin_col);
            fill_polygon(canvas, &[(41, 35), (50, 46), (42, 46), (39, 41)], fin_col);
            fill_polygon(canvas, &[(23, 35), (16, 44), (21, 41)], fin_hi);
            // Exhaust flame plume
            fill_polygon(canvas, &[(27, 45), (32, 56), (37, 45)], rgba_from_rgb(0xF97316, 255));
            fill_polygon(canvas, &[(29, 45), (32, 52), (35, 45)], rgba_from_rgb(0xFDE047, 255));
            // Rocket body (sleek teardrop fuselage)
            fill_polygon(
                canvas,
                &[
                    (32, 10),
                    (38, 17),
                    (41, 27),
                    (41, 41),
                    (37, 46),
                    (27, 46),
                    (23, 41),
                    (23, 27),
                    (26, 17),
                ],
                main,
            );
            // Right-side shading for 3D depth
            fill_polygon(
                canvas,
                &[(34, 12), (38, 17), (41, 27), (41, 41), (37, 46), (34, 46)],
                sh,
            );
            // Left-side specular gloss strip
            fill_polygon(
                canvas,
                &[(30, 14), (27, 20), (26, 36), (28, 36), (29, 21)],
                hi,
            );
            // Nose cone cap
            fill_polygon(canvas, &[(32, 10), (36, 16), (28, 16)], fin_col);
            // Circular cockpit porthole
            fill_circle(canvas, 32, 27, 6, deep);
            fill_circle(canvas, 32, 27, 4, rgba_from_rgb(0x38BDF8, 255));
            fill_circle(canvas, 30, 25, 1, rgba_from_rgb(0xFFFFFF, 255));
            // Nozzle rim
            fill_rounded_rect(canvas, 27, 43, 37, 46, 1, deep);
        }
        EmblemKind::Code => {
            // Left chevron `<`
            stroke_thick_line(canvas, 22, 20, 12, 32, 2, main);
            stroke_thick_line(canvas, 12, 32, 22, 44, 2, main);
            stroke_thick_line(canvas, 22, 20, 13, 31, 1, hi);
            // Center slash `/`
            stroke_thick_line(canvas, 36, 16, 28, 48, 2, hi);
            // Right chevron `>`
            stroke_thick_line(canvas, 42, 20, 52, 32, 2, main);
            stroke_thick_line(canvas, 52, 32, 42, 44, 2, sh);
        }
        EmblemKind::Gear => {
            // 8 teeth at cardinal & 45-deg diagonal positions
            let teeth = [
                (32, 13),
                (32, 51),
                (13, 32),
                (51, 32),
                (19, 19),
                (45, 19),
                (19, 45),
                (45, 45),
            ];
            for (tx, ty) in teeth {
                fill_circle(canvas, tx, ty, 5, main);
            }
            fill_circle(canvas, 32, 32, 17, main);
            // Subtle bottom-right rim bevel
            for y in 16..=49 {
                for x in 16..=49 {
                    let dx = x - 32;
                    let dy = y - 32;
                    let d2 = dx * dx + dy * dy;
                    if (225..=289).contains(&d2) && (dx + dy) > 4 {
                        canvas.set(x, y, sh);
                    } else if (225..=289).contains(&d2) && (dx + dy) < -6 {
                        canvas.set(x, y, hi);
                    }
                }
            }
            // Inner mechanical ring and cutout
            fill_circle(canvas, 32, 32, 10, deep);
            fill_circle(canvas, 32, 32, 7, 0);
        }
        EmblemKind::Folder => {
            // Back tab
            fill_rounded_rect(canvas, 12, 16, 30, 26, 3, sh);
            // Back body
            fill_rounded_rect(canvas, 12, 20, 52, 46, 4, sh);
            // Front flap (brighter main color)
            fill_rounded_rect(canvas, 12, 25, 52, 48, 4, main);
            // Top crease highlight
            fill_rounded_rect(canvas, 14, 26, 50, 28, 1, hi);
            // Subtle label stripe
            fill_rounded_rect(canvas, 18, 38, 36, 41, 1, deep);
        }
        EmblemKind::Star => {
            let star_pts = [
                (32, 10),
                (38, 24),
                (53, 25),
                (41, 35),
                (45, 50),
                (32, 42),
                (19, 50),
                (23, 35),
                (11, 25),
                (26, 24),
            ];
            fill_polygon(canvas, &star_pts, main);
            // Upper-left faceted highlight
            fill_polygon(canvas, &[(32, 10), (32, 32), (11, 25), (26, 24)], hi);
            // Lower-right faceted shade
            fill_polygon(canvas, &[(32, 32), (53, 25), (41, 35), (45, 50), (32, 42)], sh);
        }
        EmblemKind::MusicNote => {
            // Double angled beam at top
            fill_polygon(canvas, &[(26, 15), (49, 11), (49, 17), (26, 21)], main);
            fill_polygon(canvas, &[(26, 22), (49, 18), (49, 22), (26, 26)], hi);
            // Vertical stems
            fill_rounded_rect(canvas, 25, 16, 29, 44, 1, main);
            fill_rounded_rect(canvas, 45, 12, 49, 40, 1, main);
            // Tilted oval noteheads
            fill_ellipse_exact(canvas, 22, 45, 7, 5, main);
            fill_ellipse_exact(canvas, 42, 41, 7, 5, main);
            // Specular highlights on noteheads
            fill_circle(canvas, 20, 43, 2, hi);
            fill_circle(canvas, 40, 39, 2, hi);
        }
        EmblemKind::Bolt => {
            let bolt = [
                (36, 9),
                (18, 34),
                (31, 34),
                (26, 55),
                (46, 28),
                (33, 28),
            ];
            fill_polygon(canvas, &bolt, main);
            // Crisp electric core highlight
            let core = [(34, 15), (23, 32), (32, 32), (29, 46), (39, 30), (31, 30)];
            fill_polygon(canvas, &core, hi);
        }
        EmblemKind::Shield => {
            // Outer shield silhouette
            let shield = [
                (32, 10),
                (50, 17),
                (49, 34),
                (42, 46),
                (32, 54),
                (22, 46),
                (15, 34),
                (14, 17),
            ];
            fill_polygon(canvas, &shield, main);
            // Right half shading for heraldic split
            let right_half = [(32, 10), (50, 17), (49, 34), (42, 46), (32, 54)];
            fill_polygon(canvas, &right_half, sh);
            // Inner bright checkmark
            stroke_thick_line(canvas, 23, 33, 30, 40, 2, hi);
            stroke_thick_line(canvas, 30, 40, 42, 24, 2, hi);
        }
        EmblemKind::Heart => {
            fill_circle(canvas, 23, 25, 11, main);
            fill_circle(canvas, 41, 25, 11, main);
            fill_polygon(canvas, &[(12, 27), (52, 27), (32, 52)], main);
            // Right-side depth shade
            fill_polygon(canvas, &[(32, 26), (52, 27), (32, 52)], sh);
            // Glossy top-left highlight
            fill_ellipse_exact(canvas, 20, 21, 4, 3, hi);
        }
        EmblemKind::ChatBubble => {
            // Rounded speech body
            fill_rounded_rect(canvas, 11, 14, 53, 44, 10, main);
            // Speech tail (bottom-left)
            fill_polygon(canvas, &[(18, 41), (13, 52), (28, 43)], main);
            // Top gloss highlight
            fill_rounded_rect(canvas, 18, 16, 46, 19, 1, hi);
            // Three clean typing dots inside
            fill_circle(canvas, 23, 29, 3, deep);
            fill_circle(canvas, 32, 29, 3, deep);
            fill_circle(canvas, 41, 29, 3, deep);
        }
    }
}

/// Populate the preloaded showcase master icon (`Rocket` emblem with bright white hull + crisp highlights).
pub fn populate_showcase_canvas(canvas: &mut Canvas64) {
    canvas.clear();
    stamp_emblem(canvas, EmblemKind::Rocket, 0xF8FAFC);
}
