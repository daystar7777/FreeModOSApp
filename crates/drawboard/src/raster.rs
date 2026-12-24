//! Pure-integer (`no_std`, zero-float) vector rasterizer for DrawBoard.
//! Renders grid, rounded rectangles, ellipses, diamonds, lines, arrowheads,
//! Excalidraw-style hand-drawn sketch strokes, selection handles, and toolbar vector icons.

use gui_core::{Color, Rect, SurfaceMut};

use crate::engine::{
    fill_color, stroke_color, Document, DragOp, Element, ShapeKind, StrokeStyle, Tool, GRID_STEP,
};
use crate::layout::CANVAS_RECT;

#[inline]
fn put_clipped(surf: &mut SurfaceMut<'_>, x: i32, y: i32, color: Color, clip: Rect) {
    if clip.contains_point(x, y) {
        surf.put_rgb(x, y, color);
    }
}

#[inline]
fn blend_clipped(surf: &mut SurfaceMut<'_>, x: i32, y: i32, color: Color, alpha: u8, clip: Rect) {
    if clip.contains_point(x, y) {
        surf.blend_pixel(x, y, color, alpha);
    }
}

/// Small integer hash returning `-amp..=amp` for deterministic Excalidraw sketch wobble.
#[inline]
fn jitter(seed: u32, salt: u32, amp: i32) -> i32 {
    if amp <= 0 {
        return 0;
    }
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    let span = (amp * 2 + 1) as u32;
    (h % span) as i32 - amp
}

fn brush(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, thickness: i32, color: Color, alpha: u8, clip: Rect) {
    if thickness <= 1 {
        blend_clipped(surf, cx, cy, color, alpha, clip);
        return;
    }
    if thickness == 2 {
        for dy in 0..=1 {
            for dx in 0..=1 {
                blend_clipped(surf, cx + dx, cy + dy, color, alpha, clip);
            }
        }
        return;
    }
    // thickness >= 3: crisp 3x3 cross/round kernel
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx * dx + dy * dy <= 2 {
                blend_clipped(surf, cx + dx, cy + dy, color, alpha, clip);
            }
        }
    }
}

pub fn draw_line(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    thickness: i32,
    dashed: bool,
    alpha: u8,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut step = 0i32;

    loop {
        if !dashed || (step % 13) < 8 {
            brush(surf, x0, y0, thickness, color, alpha, clip);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if x0 == x1 {
                break;
            }
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            if y0 == y1 {
                break;
            }
            err += dx;
            y0 += sy;
        }
        step += 1;
        if step > 4000 {
            break;
        }
    }
}

fn draw_sketch_line(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    thickness: i32,
    seed: u32,
    clip: Rect,
) {
    // Primary slightly hand-jittered stroke + subtle secondary double-pass like Excalidraw
    let j0x = jitter(seed, 1, 1);
    let j0y = jitter(seed, 2, 1);
    let j1x = jitter(seed, 3, 1);
    let j1y = jitter(seed, 4, 1);
    let mx = (x0 + x1) / 2 + jitter(seed, 5, 1);
    let my = (y0 + y1) / 2 + jitter(seed, 6, 1);
    draw_line(surf, x0 + j0x, y0 + j0y, mx, my, color, thickness, false, 255, clip);
    draw_line(surf, mx, my, x1 + j1x, y1 + j1y, color, thickness, false, 255, clip);

    let k0x = jitter(seed, 7, 2);
    let k0y = jitter(seed, 8, 2);
    let k1x = jitter(seed, 9, 2);
    let k1y = jitter(seed, 10, 2);
    draw_line(surf, x0 + k0x, y0 + k0y, x1 + k1x, y1 + k1y, color, 1, false, 115, clip);
}

fn rounded_span(rect: Rect, r: i32, y: i32, clip: Rect) -> (i32, i32) {
    if y < rect.top || y >= rect.bottom {
        return (0, 0);
    }
    let dy = (rect.top + r - y).max(y - (rect.bottom - r - 1));
    let inset = if dy > 0 {
        let rad2 = i64::from(r) * i64::from(r) - i64::from(dy) * i64::from(dy);
        r - rad2.max(0).isqrt() as i32
    } else {
        0
    };
    ((rect.left + inset).max(clip.left), (rect.right - inset).min(clip.right))
}

pub fn fill_rounded_rect_clipped(
    surf: &mut SurfaceMut<'_>,
    rect: Rect,
    radius: i32,
    color: Color,
    alpha: u8,
    clip: Rect,
) {
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() || alpha == 0 {
        return;
    }
    let r = radius.max(0).min(rect.width() / 2).min(rect.height() / 2);
    for y in vis.top..vis.bottom {
        let (x0, x1) = rounded_span(rect, r, y, vis);
        if x0 < x1 {
            surf.fill_rect_alpha(Rect::new(x0, y, x1, y + 1), color, alpha);
        }
    }
}

pub fn draw_rounded_rect_outline_clipped(
    surf: &mut SurfaceMut<'_>,
    rect: Rect,
    radius: i32,
    color: Color,
    thickness: i32,
    dashed: bool,
    alpha: u8,
    clip: Rect,
) {
    if rect.is_empty() {
        return;
    }
    if dashed {
        let r = radius.min(6).min(rect.width() / 4).min(rect.height() / 4);
        draw_line(surf, rect.left + r, rect.top, rect.right - 1 - r, rect.top, color, thickness, true, alpha, clip);
        draw_line(surf, rect.right - 1, rect.top + r, rect.right - 1, rect.bottom - 1 - r, color, thickness, true, alpha, clip);
        draw_line(surf, rect.right - 1 - r, rect.bottom - 1, rect.left + r, rect.bottom - 1, color, thickness, true, alpha, clip);
        draw_line(surf, rect.left, rect.bottom - 1 - r, rect.left, rect.top + r, color, thickness, true, alpha, clip);
        return;
    }
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() {
        return;
    }
    let t = thickness.clamp(1, 4);
    let r = radius.max(0).min(rect.width() / 2).min(rect.height() / 2);
    let inner = Rect::new(rect.left + t, rect.top + t, rect.right - t, rect.bottom - t);
    let ir = (r - t).max(0);
    for y in vis.top..vis.bottom {
        let (x0, x1) = rounded_span(rect, r, y, vis);
        if x0 >= x1 {
            continue;
        }
        if y < inner.top || y >= inner.bottom || inner.is_empty() {
            surf.fill_rect_alpha(Rect::new(x0, y, x1, y + 1), color, alpha);
        } else {
            let (i0, i1) = rounded_span(inner, ir, y, vis);
            if i0 >= i1 {
                surf.fill_rect_alpha(Rect::new(x0, y, x1, y + 1), color, alpha);
            } else {
                if x0 < i0 {
                    surf.fill_rect_alpha(Rect::new(x0, y, i0, y + 1), color, alpha);
                }
                if i1 < x1 {
                    surf.fill_rect_alpha(Rect::new(i1, y, x1, y + 1), color, alpha);
                }
            }
        }
    }
}

pub fn fill_ellipse_clipped(
    surf: &mut SurfaceMut<'_>,
    rect: Rect,
    color: Color,
    alpha: u8,
    clip: Rect,
) {
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() || rect.width() < 2 || rect.height() < 2 {
        return;
    }
    let rx = (rect.width() / 2).max(1) as i64;
    let ry = (rect.height() / 2).max(1) as i64;
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    let rx2 = rx * rx;
    let ry2 = ry * ry;

    for y in vis.top..vis.bottom {
        let dy = (y - cy) as i64;
        let rem = ry2 - dy * dy;
        if rem < 0 {
            continue;
        }
        let dx = ((rx2 * rem) / ry2).max(0).isqrt() as i32;
        let x0 = (cx - dx).max(vis.left);
        let x1 = (cx + dx + 1).min(vis.right);
        if x0 < x1 {
            surf.fill_rect_alpha(Rect::new(x0, y, x1, y + 1), color, alpha);
        }
    }
}

pub fn draw_ellipse_outline_clipped(
    surf: &mut SurfaceMut<'_>,
    rect: Rect,
    color: Color,
    thickness: i32,
    dashed: bool,
    alpha: u8,
    clip: Rect,
) {
    if rect.width() < 4 || rect.height() < 4 {
        return;
    }
    if dashed {
        // Sample 48 points along the ellipse perimeter using fixed-point circle table (12 per quadrant)
        const COS12: [i32; 13] = [256, 254, 247, 236, 222, 203, 181, 156, 128, 98, 66, 33, 0];
        let rx = rect.width() / 2;
        let ry = rect.height() / 2;
        let cx = rect.left + rx;
        let cy = rect.top + ry;
        let mut pts = [(0i32, 0i32); 48];
        for i in 0..12 {
            let c = COS12[i];
            let s = COS12[12 - i];
            pts[i] = (cx + (rx * c) / 256, cy + (ry * s) / 256);
            pts[12 + i] = (cx - (rx * s) / 256, cy + (ry * c) / 256);
            pts[24 + i] = (cx - (rx * c) / 256, cy - (ry * s) / 256);
            pts[36 + i] = (cx + (rx * s) / 256, cy - (ry * c) / 256);
        }
        for i in 0..48 {
            if i % 2 == 0 {
                let (x0, y0) = pts[i];
                let (x1, y1) = pts[(i + 1) % 48];
                draw_line(surf, x0, y0, x1, y1, color, thickness, false, alpha, clip);
            }
        }
        return;
    }

    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() {
        return;
    }
    let rx = (rect.width() / 2).max(1) as i64;
    let ry = (rect.height() / 2).max(1) as i64;
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    let t = thickness.clamp(1, 4) as i64;
    let irx = (rx - t).max(0);
    let iry = (ry - t).max(0);
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let irx2 = irx * irx;
    let iry2 = iry * iry;

    for y in vis.top..vis.bottom {
        let dy = (y - cy) as i64;
        let rem = ry2 - dy * dy;
        if rem < 0 {
            continue;
        }
        let odx = ((rx2 * rem) / ry2).max(0).isqrt() as i32;
        let ox0 = (cx - odx).max(vis.left);
        let ox1 = (cx + odx + 1).min(vis.right);
        if ox0 >= ox1 {
            continue;
        }
        let irem = if iry > 0 { iry2 - dy * dy } else { -1 };
        if irem <= 0 || irx == 0 {
            surf.fill_rect_alpha(Rect::new(ox0, y, ox1, y + 1), color, alpha);
        } else {
            let idx = ((irx2 * irem) / iry2).max(0).isqrt() as i32;
            let ix0 = (cx - idx).max(vis.left);
            let ix1 = (cx + idx + 1).min(vis.right);
            if ox0 < ix0 {
                surf.fill_rect_alpha(Rect::new(ox0, y, ix0, y + 1), color, alpha);
            }
            if ix1 < ox1 {
                surf.fill_rect_alpha(Rect::new(ix1, y, ox1, y + 1), color, alpha);
            }
        }
    }
}

pub fn fill_diamond_clipped(
    surf: &mut SurfaceMut<'_>,
    rect: Rect,
    color: Color,
    alpha: u8,
    clip: Rect,
) {
    let vis = rect.intersect(clip).intersect(surf.bounds());
    if vis.is_empty() || rect.width() < 2 || rect.height() < 2 {
        return;
    }
    let rx = (rect.width() / 2).max(1);
    let ry = (rect.height() / 2).max(1);
    let cx = rect.left + rx;
    let cy = rect.top + ry;

    for y in vis.top..vis.bottom {
        let dy = (y - cy).abs();
        if dy > ry {
            continue;
        }
        let dx = (rx * (ry - dy)) / ry;
        let x0 = (cx - dx).max(vis.left);
        let x1 = (cx + dx + 1).min(vis.right);
        if x0 < x1 {
            surf.fill_rect_alpha(Rect::new(x0, y, x1, y + 1), color, alpha);
        }
    }
}

pub fn draw_arrowhead(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    thickness: i32,
    clip: Rect,
) {
    let dx = (x1 - x0) as i64;
    let dy = (y1 - y0) as i64;
    let len = (dx * dx + dy * dy).max(1).isqrt();
    if len < 4 {
        return;
    }
    let ux = (dx * 256) / len;
    let uy = (dy * 256) / len;
    let px = -uy;
    let py = ux;
    let head_len = 11 + (thickness as i64);
    let half_w = 5 + (thickness as i64);
    let bx = x1 - ((ux * head_len) / 256) as i32;
    let by = y1 - ((uy * head_len) / 256) as i32;
    let w1x = bx + ((px * half_w) / 256) as i32;
    let w1y = by + ((py * half_w) / 256) as i32;
    let w2x = bx - ((px * half_w) / 256) as i32;
    let w2y = by - ((py * half_w) / 256) as i32;

    draw_line(surf, x1, y1, w1x, w1y, color, thickness.max(2), false, 255, clip);
    draw_line(surf, x1, y1, w2x, w2y, color, thickness.max(2), false, 255, clip);
    draw_line(surf, w1x, w1y, w2x, w2y, color, 1, false, 200, clip);
    // Mid-spine fill for a solid crisp arrow tip
    let midx = (w1x + w2x) / 2;
    let midy = (w1y + w2y) / 2;
    draw_line(surf, x1, y1, midx, midy, color, thickness.max(2), false, 255, clip);
}

pub fn draw_element_geometry(surf: &mut SurfaceMut<'_>, doc: &Document, el: &Element, clip: Rect) {
    let stroke = stroke_color(el.stroke_idx, doc.canvas_theme);
    let fill = fill_color(el.fill_idx, doc.canvas_theme);
    let sw = el.stroke_width.clamp(1, 3) as i32;
    let dashed = el.style == StrokeStyle::Dashed;
    let sketch = el.style == StrokeStyle::Sketch;

    match el.kind {
        ShapeKind::Rect => {
            let r = doc.world_rect_to_screen(el.world_bounds());
            let rad = ((10 * doc.zoom_pct) / 100).clamp(4, 16);
            if let Some(fc) = fill {
                fill_rounded_rect_clipped(surf, r, rad, fc, 230, clip);
            }
            if sketch {
                draw_rounded_rect_outline_clipped(surf, r, rad, stroke, sw, false, 255, clip);
                let ghost = Rect::new(
                    r.left + jitter(el.id, 1, 2),
                    r.top + jitter(el.id, 2, 2),
                    r.right + jitter(el.id, 3, 2),
                    r.bottom + jitter(el.id, 4, 2),
                );
                draw_rounded_rect_outline_clipped(surf, ghost, (rad - 1).max(2), stroke, 1, false, 110, clip);
            } else {
                draw_rounded_rect_outline_clipped(surf, r, rad, stroke, sw, dashed, 255, clip);
            }
        }
        ShapeKind::Ellipse => {
            let r = doc.world_rect_to_screen(el.world_bounds());
            if let Some(fc) = fill {
                fill_ellipse_clipped(surf, r, fc, 230, clip);
            }
            if sketch {
                draw_ellipse_outline_clipped(surf, r, stroke, sw, false, 255, clip);
                let ghost = Rect::new(
                    r.left + jitter(el.id, 11, 2),
                    r.top + jitter(el.id, 12, 2),
                    r.right + jitter(el.id, 13, 2),
                    r.bottom + jitter(el.id, 14, 2),
                );
                draw_ellipse_outline_clipped(surf, ghost, stroke, 1, false, 115, clip);
            } else {
                draw_ellipse_outline_clipped(surf, r, stroke, sw, dashed, 255, clip);
            }
        }
        ShapeKind::Diamond => {
            let r = doc.world_rect_to_screen(el.world_bounds());
            if let Some(fc) = fill {
                fill_diamond_clipped(surf, r, fc, 230, clip);
            }
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            let verts = [(cx, r.top), (r.right - 1, cy), (cx, r.bottom - 1), (r.left, cy)];
            for i in 0..4 {
                let (ax, ay) = verts[i];
                let (bx, by) = verts[(i + 1) % 4];
                if sketch {
                    draw_sketch_line(surf, ax, ay, bx, by, stroke, sw, el.id * 17 + i as u32, clip);
                } else {
                    draw_line(surf, ax, ay, bx, by, stroke, sw, dashed, 255, clip);
                }
            }
        }
        ShapeKind::Line | ShapeKind::Arrow => {
            let (x0, y0) = doc.world_to_screen(el.x, el.y);
            let (x1, y1) = doc.world_to_screen(el.x + el.w, el.y + el.h);
            if sketch {
                draw_sketch_line(surf, x0, y0, x1, y1, stroke, sw, el.id * 29, clip);
            } else {
                draw_line(surf, x0, y0, x1, y1, stroke, sw, dashed, 255, clip);
            }
            if el.kind == ShapeKind::Arrow {
                draw_arrowhead(surf, x0, y0, x1, y1, stroke, sw, clip);
            }
        }
        ShapeKind::Text => {
            // Text shapes render their label in the font pass; optional subtle anchor when selected.
        }
    }
}

/// Paints the canvas background, dot grid, all vector geometry, creation ghost, and selection handles.
pub fn paint_canvas_geometry(surf: &mut SurfaceMut<'_>, doc: &Document) {
    let clip = CANVAS_RECT.intersect(surf.bounds());
    surf.fill_rect(clip, doc.canvas_theme.bg());

    if doc.show_grid {
        let step = ((GRID_STEP * doc.zoom_pct) / 100).max(10);
        let major_step = step * 5;
        let minor = doc.canvas_theme.grid_minor();
        let major = doc.canvas_theme.grid_major();

        let ox = CANVAS_RECT.left + doc.pan_x;
        let oy = CANVAS_RECT.top + doc.pan_y;

        let mut gx = ox + ((clip.left - ox).div_euclid(step)) * step;
        while gx < clip.right {
            let is_major_x = (gx - ox).rem_euclid(major_step) == 0;
            let mut gy = oy + ((clip.top - oy).div_euclid(step)) * step;
            while gy < clip.bottom {
                let is_major_y = (gy - oy).rem_euclid(major_step) == 0;
                if is_major_x && is_major_y {
                    put_clipped(surf, gx, gy, major, clip);
                    put_clipped(surf, gx - 1, gy, major, clip);
                    put_clipped(surf, gx + 1, gy, major, clip);
                    put_clipped(surf, gx, gy - 1, major, clip);
                    put_clipped(surf, gx, gy + 1, major, clip);
                } else {
                    put_clipped(surf, gx, gy, minor, clip);
                }
                gy += step;
            }
            gx += step;
        }
    }

    for el in &doc.elements {
        draw_element_geometry(surf, doc, el, clip);
    }

    // Live creation rubberband preview
    if let Some(DragOp::Creating {
        kind,
        start_wx,
        start_wy,
        cur_wx,
        cur_wy,
    }) = doc.drag
    {
        let preview = if kind.is_linear() {
            Element {
                id: 999,
                kind,
                x: start_wx,
                y: start_wy,
                w: cur_wx - start_wx,
                h: cur_wy - start_wy,
                stroke_idx: doc.active_stroke,
                fill_idx: 0,
                stroke_width: doc.active_width,
                style: doc.active_style,
                label: alloc::string::String::new(),
            }
        } else {
            Element {
                id: 999,
                kind,
                x: start_wx.min(cur_wx),
                y: start_wy.min(cur_wy),
                w: (cur_wx - start_wx).abs().max(16),
                h: (cur_wy - start_wy).abs().max(16),
                stroke_idx: doc.active_stroke,
                fill_idx: doc.active_fill,
                stroke_width: doc.active_width,
                style: doc.active_style,
                label: alloc::string::String::new(),
            }
        };
        draw_element_geometry(surf, doc, &preview, clip);
    }

    // Selection overlay & resize handles
    if let Some(el) = doc.selected_element() {
        let sel_col = Color::rgb(56, 189, 248);
        let handle_fill = Color::rgb(248, 250, 252);
        if !el.kind.is_linear() {
            let r = doc.world_rect_to_screen(el.world_bounds());
            let box_r = Rect::new(r.left - 4, r.top - 4, r.right + 4, r.bottom + 4);
            draw_rounded_rect_outline_clipped(surf, box_r, 2, sel_col, 1, true, 220, clip);
        }
        for (_, hx, hy) in doc.selection_handles() {
            let hr = Rect::from_xywh(hx - 4, hy - 4, 8, 8).intersect(clip);
            if !hr.is_empty() {
                surf.fill_rect(hr, handle_fill);
                surf.draw_rect_outline(hr, sel_col, 1);
            }
        }
    }
}

/// Crisp vector icon glyphs for the 7 Excalidraw toolbar buttons.
pub fn draw_tool_icon(surf: &mut SurfaceMut<'_>, rect: Rect, tool: Tool, ink: Color) {
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    let clip = rect;
    match tool {
        Tool::Select => {
            // Pointer arrow icon
            draw_line(surf, cx - 5, cy - 7, cx - 5, cy + 5, ink, 2, false, 255, clip);
            draw_line(surf, cx - 5, cy - 7, cx + 5, cy + 1, ink, 2, false, 255, clip);
            draw_line(surf, cx + 5, cy + 1, cx - 1, cy + 2, ink, 1, false, 255, clip);
            draw_line(surf, cx - 1, cy + 2, cx + 3, cy + 7, ink, 2, false, 255, clip);
            draw_line(surf, cx - 5, cy + 5, cx - 1, cy + 2, ink, 1, false, 255, clip);
        }
        Tool::Rect => {
            let r = Rect::from_xywh(cx - 8, cy - 6, 16, 12);
            draw_rounded_rect_outline_clipped(surf, r, 3, ink, 2, false, 255, clip);
        }
        Tool::Ellipse => {
            let r = Rect::from_xywh(cx - 8, cy - 6, 16, 12);
            draw_ellipse_outline_clipped(surf, r, ink, 2, false, 255, clip);
        }
        Tool::Diamond => {
            draw_line(surf, cx, cy - 7, cx + 8, cy, ink, 2, false, 255, clip);
            draw_line(surf, cx + 8, cy, cx, cy + 7, ink, 2, false, 255, clip);
            draw_line(surf, cx, cy + 7, cx - 8, cy, ink, 2, false, 255, clip);
            draw_line(surf, cx - 8, cy, cx, cy - 7, ink, 2, false, 255, clip);
        }
        Tool::Line => {
            draw_line(surf, cx - 7, cy + 6, cx + 7, cy - 6, ink, 2, false, 255, clip);
        }
        Tool::Arrow => {
            draw_line(surf, cx - 7, cy + 6, cx + 7, cy - 6, ink, 2, false, 255, clip);
            draw_line(surf, cx + 7, cy - 6, cx + 1, cy - 6, ink, 2, false, 255, clip);
            draw_line(surf, cx + 7, cy - 6, cx + 7, cy, ink, 2, false, 255, clip);
        }
        Tool::Text => {
            // Bold 'T' glyph
            surf.fill_rect(Rect::from_xywh(cx - 6, cy - 6, 13, 2), ink);
            surf.fill_rect(Rect::from_xywh(cx - 1, cy - 6, 3, 13), ink);
            surf.fill_rect(Rect::from_xywh(cx - 4, cy + 5, 9, 2), ink);
        }
    }
}
