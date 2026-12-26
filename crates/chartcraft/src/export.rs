//! ChartCraft — Real industry format exporters & `.chart.json` lossless project codec:
//! 1. Clean Vector SVG 1.1 (`render_svg`)
//! 2. High-Res 2x PNG (`render_png` via pure-integer rasterizer + `studio_io::encode_png`)
//! 3. A4 Architecture PDF 1.4 (`render_pdf` via `studio_io::PdfDoc`)
//! 4. Mermaid `.mmd` (delegated to `crate::mermaid`)
//! 5. `.chart.json` project save/load (zero-dependency `no_std` JSON serializer & parser)

use alloc::{format, string::String, vec::Vec};
use gui_core::EMBEDDED_FONT_8X16;
use studio_io::{encode_png, escape_xml, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage};

use crate::mermaid::serialize_mermaid;
use crate::model::{
    accent_spec, arrowhead_triangle, compute_edge_route, DiagramEdge, DiagramMode, DiagramNode,
    LayoutDir, NodeShape, CANVAS_WORLD_H, CANVAS_WORLD_W,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectData {
    pub mode: DiagramMode,
    pub title: String,
    pub layout_dir: LayoutDir,
    pub orthogonal: bool,
    pub snap_to_grid: bool,
    pub show_grid: bool,
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
}

fn has_reverse_edge(edges: &[DiagramEdge], e: &DiagramEdge) -> (bool, i32) {
    let rev = edges
        .iter()
        .any(|o| o.id != e.id && o.from == e.to && o.to == e.from);
    if !rev {
        (false, 0)
    } else if e.from < e.to {
        (true, -1)
    } else {
        (true, 1)
    }
}

// ============================================================================
// 1. Clean Vector SVG 1.1 Exporter
// ============================================================================

pub fn render_svg(
    title: &str,
    mode: DiagramMode,
    dir: LayoutDir,
    orthogonal: bool,
    show_grid: bool,
    nodes: &[DiagramNode],
    edges: &[DiagramEdge],
) -> String {
    let mut svg = String::with_capacity(4096);
    svg.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"960\" height=\"516\" viewBox=\"0 0 {} {}\">\n",
        CANVAS_WORLD_W, CANVAS_WORLD_H
    ));
    svg.push_str("  <defs>\n");
    svg.push_str(
        "    <pattern id=\"dotgrid\" width=\"16\" height=\"16\" patternUnits=\"userSpaceOnUse\">\n\
         \x20     <circle cx=\"2\" cy=\"2\" r=\"1\" fill=\"#2A3B52\"/>\n\
         \x20   </pattern>\n",
    );
    svg.push_str(
        "    <marker id=\"arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\">\n\
         \x20     <path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"#94A3B8\"/>\n\
         \x20   </marker>\n",
    );
    svg.push_str("  </defs>\n");

    // Dark-glass background & subtle dot grid
    svg.push_str(&format!(
        "  <rect width=\"{}\" height=\"{}\" fill=\"#0F1724\"/>\n",
        CANVAS_WORLD_W, CANVAS_WORLD_H
    ));
    if show_grid {
        svg.push_str(&format!(
            "  <rect width=\"{}\" height=\"{}\" fill=\"url(#dotgrid)\"/>\n",
            CANVAS_WORLD_W, CANVAS_WORLD_H
        ));
    }

    // Header badge
    svg.push_str(&format!(
        "  <text x=\"16\" y=\"21\" fill=\"#CBD5E1\" font-family=\"sans-serif\" font-size=\"12\" font-weight=\"bold\">{} ({} {})</text>\n",
        escape_xml(title),
        mode.full_name(),
        dir.code()
    ));

    // Edges layer
    svg.push_str("  <g id=\"edges\">\n");
    for e in edges {
        let Some(from) = nodes.iter().find(|n| n.id == e.from) else {
            continue;
        };
        let Some(to) = nodes.iter().find(|n| n.id == e.to) else {
            continue;
        };
        let (has_rev, rev_sign) = has_reverse_edge(edges, e);
        let route = compute_edge_route(from, to, orthogonal, has_rev, rev_sign);
        if route.points.len() >= 2 {
            let mut pts_str = String::new();
            for (idx, (px, py)) in route.points.iter().enumerate() {
                if idx > 0 {
                    pts_str.push(' ');
                }
                pts_str.push_str(&format!("{px},{py}"));
            }
            let dash = if e.dashed {
                " stroke-dasharray=\"5,4\""
            } else {
                ""
            };
            svg.push_str(&format!(
                "    <polyline points=\"{}\" fill=\"none\" stroke=\"#94A3B8\" stroke-width=\"2\"{} marker-end=\"url(#arrow)\"/>\n",
                pts_str, dash
            ));
            let lbl = e.label.trim();
            if !lbl.is_empty() {
                let (lx, ly) = route.label_pos;
                let pw = ((lbl.chars().count() as i32) * 6 + 12).clamp(28, 110);
                svg.push_str(&format!(
                    "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"16\" rx=\"4\" fill=\"#162234\" stroke=\"#475569\" stroke-width=\"1\"/>\n",
                    lx - pw / 2,
                    ly - 8,
                    pw
                ));
                svg.push_str(&format!(
                    "    <text x=\"{}\" y=\"{}\" fill=\"#E2E8F0\" font-family=\"sans-serif\" font-size=\"10\" text-anchor=\"middle\">{}</text>\n",
                    lx,
                    ly + 3,
                    escape_xml(lbl)
                ));
            }
        }
    }
    svg.push_str("  </g>\n");

    // Nodes layer
    svg.push_str("  <g id=\"nodes\">\n");
    for n in nodes {
        let acc = accent_spec(n.color_idx);
        let (cx, cy) = n.center();
        match n.shape {
            NodeShape::Rect => {
                svg.push_str(&format!(
                    "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"4\" ry=\"4\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"/>\n",
                    n.x, n.y, n.w, n.h, acc.fill_hex, acc.hex
                ));
            }
            NodeShape::Rounded => {
                svg.push_str(&format!(
                    "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"12\" ry=\"12\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"/>\n",
                    n.x, n.y, n.w, n.h, acc.fill_hex, acc.hex
                ));
            }
            NodeShape::Stadium => {
                let r = n.h / 2;
                svg.push_str(&format!(
                    "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"/>\n",
                    n.x, n.y, n.w, n.h, r, r, acc.fill_hex, acc.hex
                ));
            }
            NodeShape::Diamond => {
                svg.push_str(&format!(
                    "    <polygon points=\"{},{} {},{} {},{} {},{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"/>\n",
                    cx,
                    n.y,
                    n.x + n.w,
                    cy,
                    cx,
                    n.y + n.h,
                    n.x,
                    cy,
                    acc.fill_hex,
                    acc.hex
                ));
            }
            NodeShape::Cylinder => {
                let rx = n.w / 2;
                let ry = 8;
                let top_cy = n.y + ry;
                let bot_cy = n.y + n.h - ry;
                let right = n.x + n.w;
                svg.push_str(&format!(
                    "    <path d=\"M {} {} L {} {} A {} {} 0 0 0 {} {} L {} {} Z\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"/>\n",
                    n.x, top_cy, n.x, bot_cy, rx, ry, right, bot_cy, right, top_cy, acc.fill_hex, acc.hex
                ));
                svg.push_str(&format!(
                    "    <ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"/>\n",
                    cx, top_cy, rx, ry, acc.cap_hex, acc.hex
                ));
            }
        }
        let text_y = if n.shape == NodeShape::Cylinder {
            cy + 6
        } else {
            cy + 4
        };
        svg.push_str(&format!(
            "    <text x=\"{}\" y=\"{}\" fill=\"#F8FAFC\" font-family=\"sans-serif\" font-size=\"11\" font-weight=\"bold\" text-anchor=\"middle\">{}</text>\n",
            cx,
            text_y,
            escape_xml(&n.label)
        ));
    }
    svg.push_str("  </g>\n");
    svg.push_str("</svg>\n");
    svg
}

// ============================================================================
// 2. High-Res 2x PNG Rasterizer (Pure Integer + Embedded 8x16 Bitmap Font)
// ============================================================================

#[inline]
fn xrgb_to_rgba(rgb: u32) -> u32 {
    RgbaImage::pack(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        255,
    )
}

fn img_put(img: &mut RgbaImage, x: i32, y: i32, px: u32) {
    if x >= 0 && y >= 0 && (x as u32) < img.width && (y as u32) < img.height {
        img.set(x as u32, y as u32, px);
    }
}

fn img_fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, px: u32) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let stride = img.width as usize;
    for yy in y0..y1 {
        let row = (yy as usize) * stride;
        for xx in x0..x1 {
            img.pixels[row + (xx as usize)] = px;
        }
    }
}

fn img_fill_rounded_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, r: i32, px: u32) {
    let r = r.max(0).min(w / 2).min(h / 2);
    for yy in y..(y + h) {
        let dy = (y + r - yy).max(yy - (y + h - r - 1));
        let inset = if dy > 0 {
            let r2 = (r as i64) * (r as i64);
            let dy2 = (dy as i64) * (dy as i64);
            r - (r2 - dy2).max(0).isqrt() as i32
        } else {
            0
        };
        img_fill_rect(img, x + inset, yy, w - inset * 2, 1, px);
    }
}

fn img_stroke_rounded_rect(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    t: i32,
    px: u32,
) {
    let r = r.max(0).min(w / 2).min(h / 2);
    let t = t.max(1);
    for yy in y..(y + h) {
        let dy = (y + r - yy).max(yy - (y + h - r - 1));
        let outer_inset = if dy > 0 {
            let r2 = (r as i64) * (r as i64);
            let dy2 = (dy as i64) * (dy as i64);
            r - (r2 - dy2).max(0).isqrt() as i32
        } else {
            0
        };
        let ox0 = x + outer_inset;
        let ox1 = x + w - outer_inset;
        if yy < y + t || yy >= y + h - t {
            img_fill_rect(img, ox0, yy, ox1 - ox0, 1, px);
        } else {
            let ir = (r - t).max(0);
            let idy = (y + t + ir - yy).max(yy - (y + h - t - ir - 1));
            let inner_inset = if idy > 0 {
                let r2 = (ir as i64) * (ir as i64);
                let dy2 = (idy as i64) * (idy as i64);
                ir - (r2 - dy2).max(0).isqrt() as i32
            } else {
                0
            };
            let ix0 = x + t + inner_inset;
            let ix1 = x + w - t - inner_inset;
            if ix0 >= ix1 {
                img_fill_rect(img, ox0, yy, ox1 - ox0, 1, px);
            } else {
                img_fill_rect(img, ox0, yy, ix0 - ox0, 1, px);
                img_fill_rect(img, ix1, yy, ox1 - ix1, 1, px);
            }
        }
    }
}

fn img_draw_line_thick(
    img: &mut RgbaImage,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    thick: i32,
    dashed: bool,
    px: u32,
) {
    let mut cx = x0;
    let mut cy = y0;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let half = thick / 2;
    let mut step = 0i32;

    loop {
        if !dashed || (step % 18) < 10 {
            img_fill_rect(img, cx - half, cy - half, thick, thick, px);
        }
        if cx == x1 && cy == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            cx += sx;
        }
        if e2 <= dx {
            err += dx;
            cy += sy;
        }
        step += 1;
        if step > 4096 {
            break;
        }
    }
}

fn img_fill_triangle(img: &mut RgbaImage, pts: [(i32, i32); 3], px: u32) {
    let min_x = pts[0].0.min(pts[1].0).min(pts[2].0).max(0);
    let max_x = pts[0].0.max(pts[1].0).max(pts[2].0).min(img.width as i32 - 1);
    let min_y = pts[0].1.min(pts[1].1).min(pts[2].1).max(0);
    let max_y = pts[0].1.max(pts[1].1).max(pts[2].1).min(img.height as i32 - 1);

    let edge = |ax: i32, ay: i32, bx: i32, by: i32, cx: i32, cy: i32| -> i64 {
        (cx - ax) as i64 * (by - ay) as i64 - (cy - ay) as i64 * (bx - ax) as i64
    };
    let area = edge(pts[0].0, pts[0].1, pts[1].0, pts[1].1, pts[2].0, pts[2].1);
    if area == 0 {
        return;
    }
    let sign = if area > 0 { 1 } else { -1 };
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let w0 = edge(pts[1].0, pts[1].1, pts[2].0, pts[2].1, x, y) * sign;
            let w1 = edge(pts[2].0, pts[2].1, pts[0].0, pts[0].1, x, y) * sign;
            let w2 = edge(pts[0].0, pts[0].1, pts[1].0, pts[1].1, x, y) * sign;
            if w0 >= 0 && w1 >= 0 && w2 >= 0 {
                img_put(img, x, y, px);
            }
        }
    }
}

fn img_fill_diamond(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, px: u32) {
    let cx = x + w / 2;
    let cy = y + h / 2;
    let hw = (w / 2).max(1) as i64;
    let hh = (h / 2).max(1) as i64;
    for yy in y..(y + h) {
        let dy = (yy - cy).abs() as i64;
        if dy <= hh {
            let span = (((hh - dy) * hw) / hh) as i32;
            img_fill_rect(img, cx - span, yy, span * 2 + 1, 1, px);
        }
    }
}

fn img_fill_ellipse(img: &mut RgbaImage, cx: i32, cy: i32, rx: i32, ry: i32, px: u32) {
    let rx64 = rx.max(1) as i64;
    let ry64 = ry.max(1) as i64;
    let rx2 = rx64 * rx64;
    let ry2 = ry64 * ry64;
    for dy in -ry..=ry {
        let d64 = dy as i64;
        let rem = (ry2 - d64 * d64).max(0);
        let dx = ((rem * rx2) / ry2).isqrt() as i32;
        img_fill_rect(img, cx - dx, cy + dy, dx * 2 + 1, 1, px);
    }
}

fn img_stroke_ellipse(
    img: &mut RgbaImage,
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    thick: i32,
    bottom_only: bool,
    px: u32,
) {
    let rx64 = rx.max(1) as i64;
    let ry64 = ry.max(1) as i64;
    let rx2 = rx64 * rx64;
    let ry2 = ry64 * ry64;
    let y_start = if bottom_only { 0 } else { -ry };
    for dy in y_start..=ry {
        let d64 = dy as i64;
        let rem = (ry2 - d64 * d64).max(0);
        let dx = ((rem * rx2) / ry2).isqrt() as i32;
        img_fill_rect(img, cx - dx - thick / 2, cy + dy - thick / 2, thick, thick, px);
        img_fill_rect(img, cx + dx - thick / 2, cy + dy - thick / 2, thick, thick, px);
    }
    // Fill horizontal cap pixels near top/bottom poles
    for dx in -rx..=rx {
        let d64 = dx as i64;
        let rem = (rx2 - d64 * d64).max(0);
        let dy = ((rem * ry2) / rx2).isqrt() as i32;
        if !bottom_only {
            img_fill_rect(img, cx + dx - thick / 2, cy - dy - thick / 2, thick, thick, px);
        }
        img_fill_rect(img, cx + dx - thick / 2, cy + dy - thick / 2, thick, thick, px);
    }
}

fn img_draw_ascii_8x16(img: &mut RgbaImage, x: i32, y: i32, text: &str, fg: u32, max_w: i32) {
    let mut pen = x;
    let limit = x + max_w;
    for ch in text.chars() {
        if pen + 8 > limit {
            break;
        }
        let code = ch as u32;
        let glyph_idx = if (0x20..=0x7E).contains(&code) {
            (code - 0x20) as usize
        } else {
            (b'?' - 0x20) as usize
        };
        let off = glyph_idx * 16;
        if off + 16 <= EMBEDDED_FONT_8X16.len() {
            for row in 0..16 {
                let bits = EMBEDDED_FONT_8X16[off + row];
                for col in 0..8 {
                    if (bits & (0x80 >> col)) != 0 {
                        img_put(img, pen + col, y + row as i32, fg);
                    }
                }
            }
        }
        pen += 8;
    }
}

/// Render the diagram to a crisp 2x high-resolution PNG (`1280 x 688`).
pub fn render_png(
    title: &str,
    mode: DiagramMode,
    dir: LayoutDir,
    orthogonal: bool,
    show_grid: bool,
    nodes: &[DiagramNode],
    edges: &[DiagramEdge],
) -> Result<(u32, u32, Vec<u8>), String> {
    let scale = 2i32;
    let w = (CANVAS_WORLD_W * scale) as u32;
    let h = (CANVAS_WORLD_H * scale) as u32;
    let bg = xrgb_to_rgba(0x0F1724);
    let mut img = RgbaImage::new(w, h, bg).ok_or_else(|| String::from("PNG alloc failed"))?;

    // Dot grid
    if show_grid {
        let dot = xrgb_to_rgba(0x283A52);
        let step = 16 * scale;
        let mut gy = step;
        while gy < h as i32 {
            let mut gx = step;
            while gx < w as i32 {
                img_fill_rect(&mut img, gx, gy, 2, 2, dot);
                gx += step;
            }
            gy += step;
        }
    }

    // Header
    let header = format!("{}  [{} {}]", title, mode.full_name(), dir.code());
    img_draw_ascii_8x16(&mut img, 24, 14, &header, xrgb_to_rgba(0xCBD5E1), w as i32 - 48);

    // Edges
    let edge_col = xrgb_to_rgba(0x94A3B8);
    let pill_bg = xrgb_to_rgba(0x162234);
    let pill_border = xrgb_to_rgba(0x475569);
    let text_col = xrgb_to_rgba(0xF8FAFC);

    for e in edges {
        let Some(from) = nodes.iter().find(|n| n.id == e.from) else {
            continue;
        };
        let Some(to) = nodes.iter().find(|n| n.id == e.to) else {
            continue;
        };
        let (has_rev, rev_sign) = has_reverse_edge(edges, e);
        let route = compute_edge_route(from, to, orthogonal, has_rev, rev_sign);
        if route.points.len() >= 2 {
            for seg in route.points.windows(2) {
                img_draw_line_thick(
                    &mut img,
                    seg[0].0 * scale,
                    seg[0].1 * scale,
                    seg[1].0 * scale,
                    seg[1].1 * scale,
                    3,
                    e.dashed,
                    edge_col,
                );
            }
            let p_prev = route.points[route.points.len() - 2];
            let p_tip = route.points[route.points.len() - 1];
            let tri = arrowhead_triangle(
                p_prev.0 * scale,
                p_prev.1 * scale,
                p_tip.0 * scale,
                p_tip.1 * scale,
                16,
                9,
            );
            img_fill_triangle(&mut img, tri, edge_col);

            let lbl = e.label.trim();
            if !lbl.is_empty() {
                let lx = route.label_pos.0 * scale;
                let ly = route.label_pos.1 * scale;
                let tw = (lbl.chars().count() as i32 * 8).min(160);
                let pw = tw + 16;
                let ph = 24;
                img_fill_rounded_rect(&mut img, lx - pw / 2, ly - ph / 2, pw, ph, 6, pill_bg);
                img_stroke_rounded_rect(&mut img, lx - pw / 2, ly - ph / 2, pw, ph, 6, 2, pill_border);
                img_draw_ascii_8x16(&mut img, lx - tw / 2, ly - 8, lbl, text_col, tw + 4);
            }
        }
    }

    // Nodes
    let shadow_col = xrgb_to_rgba(0x070C14);
    for n in nodes {
        let acc = accent_spec(n.color_idx);
        let fill = xrgb_to_rgba(acc.fill);
        let cap = xrgb_to_rgba(acc.cap_fill);
        let stroke = xrgb_to_rgba(acc.stroke);
        let nx = n.x * scale;
        let ny = n.y * scale;
        let nw = n.w * scale;
        let nh = n.h * scale;
        let cx = nx + nw / 2;
        let cy = ny + nh / 2;

        match n.shape {
            NodeShape::Rect => {
                img_fill_rounded_rect(&mut img, nx + 4, ny + 6, nw, nh, 8, shadow_col);
                img_fill_rounded_rect(&mut img, nx, ny, nw, nh, 8, fill);
                img_stroke_rounded_rect(&mut img, nx, ny, nw, nh, 8, 3, stroke);
            }
            NodeShape::Rounded => {
                img_fill_rounded_rect(&mut img, nx + 4, ny + 6, nw, nh, 24, shadow_col);
                img_fill_rounded_rect(&mut img, nx, ny, nw, nh, 24, fill);
                img_stroke_rounded_rect(&mut img, nx, ny, nw, nh, 24, 3, stroke);
            }
            NodeShape::Stadium => {
                let r = nh / 2;
                img_fill_rounded_rect(&mut img, nx + 4, ny + 6, nw, nh, r, shadow_col);
                img_fill_rounded_rect(&mut img, nx, ny, nw, nh, r, fill);
                img_stroke_rounded_rect(&mut img, nx, ny, nw, nh, r, 3, stroke);
            }
            NodeShape::Diamond => {
                img_fill_diamond(&mut img, nx + 4, ny + 6, nw, nh, shadow_col);
                img_fill_diamond(&mut img, nx, ny, nw, nh, fill);
                img_draw_line_thick(&mut img, cx, ny, nx + nw, cy, 3, false, stroke);
                img_draw_line_thick(&mut img, nx + nw, cy, cx, ny + nh, 3, false, stroke);
                img_draw_line_thick(&mut img, cx, ny + nh, nx, cy, 3, false, stroke);
                img_draw_line_thick(&mut img, nx, cy, cx, ny, 3, false, stroke);
            }
            NodeShape::Cylinder => {
                let rx = nw / 2;
                let ry = 16;
                let top_cy = ny + ry;
                let bot_cy = ny + nh - ry;
                img_fill_ellipse(&mut img, cx, bot_cy, rx, ry, fill);
                img_fill_rect(&mut img, nx, top_cy, nw, bot_cy - top_cy, fill);
                img_fill_ellipse(&mut img, cx, top_cy, rx, ry, cap);
                img_draw_line_thick(&mut img, nx, top_cy, nx, bot_cy, 3, false, stroke);
                img_draw_line_thick(&mut img, nx + nw - 1, top_cy, nx + nw - 1, bot_cy, 3, false, stroke);
                img_stroke_ellipse(&mut img, cx, bot_cy, rx, ry, 3, true, stroke);
                img_stroke_ellipse(&mut img, cx, top_cy, rx, ry, 3, false, stroke);
            }
        }

        let max_text_w = if n.shape == NodeShape::Diamond {
            (nw * 2) / 3
        } else {
            nw - 20
        };
        let char_count = n.label.chars().count() as i32;
        let tw = (char_count * 8).min(max_text_w);
        let text_y = if n.shape == NodeShape::Cylinder {
            cy + 2
        } else {
            cy - 8
        };
        img_draw_ascii_8x16(&mut img, cx - tw / 2, text_y, &n.label, text_col, max_text_w);
    }

    Ok((w, h, encode_png(&img)))
}

// ============================================================================
// 3. A4 Architecture PDF 1.4 Exporter (`studio_io::PdfDoc`)
// ============================================================================

pub fn render_pdf(
    title: &str,
    mode: DiagramMode,
    dir: LayoutDir,
    orthogonal: bool,
    nodes: &[DiagramNode],
    edges: &[DiagramEdge],
) -> Vec<u8> {
    let mut doc = PdfDoc::new(title);
    doc.author = String::from("ChartCraft for FreeModOS");
    let mut page = PdfPage::a4(); // 595 x 842 pt

    // Header banner
    page.fill_rect(36, 32, 523, 52, PdfColor::from_xrgb(0x132033));
    page.stroke_rect(36, 32, 523, 52, PdfColor::from_xrgb(0x22D3EE), 12);
    page.draw_text(
        50,
        56,
        16,
        PdfFont::HelveticaBold,
        PdfColor::rgb(248, 250, 252),
        title,
    );
    let sub = format!(
        "ChartCraft Architecture Sheet  |  Mode: {} ({})  |  {} Nodes, {} Edges  |  Routing: {}",
        mode.full_name(),
        dir.code(),
        nodes.len(),
        edges.len(),
        if orthogonal { "Orthogonal" } else { "Direct" }
    );
    page.draw_text(
        50,
        74,
        9,
        PdfFont::Helvetica,
        PdfColor::from_xrgb(0x94A3B8),
        &sub,
    );

    // Vector Diagram Canvas (`x=36..559`, `y=96..386`, `523 x 290` pt)
    let box_x = 36i32;
    let box_y = 96i32;
    let box_w = 523i32;
    let box_h = 290i32;
    page.fill_rect(box_x, box_y, box_w, box_h, PdfColor::from_xrgb(0x0F1724));
    page.stroke_rect(box_x, box_y, box_w, box_h, PdfColor::from_xrgb(0x334155), 10);

    let map_x = |x: i32| -> i32 { box_x + 8 + (x * (box_w - 16)) / CANVAS_WORLD_W };
    let map_y = |y: i32| -> i32 { box_y + 8 + (y * (box_h - 16)) / CANVAS_WORLD_H };
    let map_w = |w: i32| -> i32 { ((w * (box_w - 16)) / CANVAS_WORLD_W).max(24) };
    let map_h = |h: i32| -> i32 { ((h * (box_h - 16)) / CANVAS_WORLD_H).max(18) };

    // Vector edges + arrowheads
    let edge_pdf = PdfColor::from_xrgb(0x94A3B8);
    for e in edges {
        let Some(from) = nodes.iter().find(|n| n.id == e.from) else {
            continue;
        };
        let Some(to) = nodes.iter().find(|n| n.id == e.to) else {
            continue;
        };
        let (has_rev, rev_sign) = has_reverse_edge(edges, e);
        let route = compute_edge_route(from, to, orthogonal, has_rev, rev_sign);
        if route.points.len() >= 2 {
            for seg in route.points.windows(2) {
                page.draw_line(
                    map_x(seg[0].0),
                    map_y(seg[0].1),
                    map_x(seg[1].0),
                    map_y(seg[1].1),
                    edge_pdf,
                    12,
                );
            }
            let p0 = route.points[route.points.len() - 2];
            let p1 = route.points[route.points.len() - 1];
            let tri = arrowhead_triangle(map_x(p0.0), map_y(p0.1), map_x(p1.0), map_y(p1.1), 7, 4);
            page.draw_line(tri[0].0, tri[0].1, tri[1].0, tri[1].1, edge_pdf, 12);
            page.draw_line(tri[0].0, tri[0].1, tri[2].0, tri[2].1, edge_pdf, 12);
            page.draw_line(tri[1].0, tri[1].1, tri[2].0, tri[2].1, edge_pdf, 12);

            let lbl = e.label.trim();
            if !lbl.is_empty() {
                let lx = map_x(route.label_pos.0);
                let ly = map_y(route.label_pos.1);
                let pw = ((lbl.chars().count() as i32) * 4 + 8).clamp(22, 72);
                page.fill_rect(lx - pw / 2, ly - 6, pw, 11, PdfColor::from_xrgb(0x162234));
                page.draw_text(
                    lx - pw / 2 + 3,
                    ly + 3,
                    7,
                    PdfFont::Helvetica,
                    PdfColor::from_xrgb(0xE2E8F0),
                    lbl,
                );
            }
        }
    }

    // Vector nodes
    for n in nodes {
        let acc = accent_spec(n.color_idx);
        let fill = PdfColor::from_xrgb(acc.fill);
        let stroke = PdfColor::from_xrgb(acc.stroke);
        let nx = map_x(n.x);
        let ny = map_y(n.y);
        let nw = map_w(n.w);
        let nh = map_h(n.h);
        let cx = nx + nw / 2;
        let cy = ny + nh / 2;

        match n.shape {
            NodeShape::Diamond => {
                page.fill_rect(nx + nw / 6, ny + nh / 5, (nw * 2) / 3, (nh * 3) / 5, fill);
                page.draw_line(cx, ny, nx + nw, cy, stroke, 15);
                page.draw_line(nx + nw, cy, cx, ny + nh, stroke, 15);
                page.draw_line(cx, ny + nh, nx, cy, stroke, 15);
                page.draw_line(nx, cy, cx, ny, stroke, 15);
            }
            NodeShape::Cylinder => {
                let ry = 6;
                page.fill_rect(nx, ny + ry, nw, nh - ry * 2, fill);
                page.draw_line(nx, ny + ry, nx, ny + nh - ry, stroke, 14);
                page.draw_line(nx + nw, ny + ry, nx + nw, ny + nh - ry, stroke, 14);
                page.draw_bezier(nx, ny + ry, nx, ny - 2, nx + nw, ny - 2, nx + nw, ny + ry, stroke, 14);
                page.draw_bezier(nx, ny + ry, nx, ny + ry * 2, nx + nw, ny + ry * 2, nx + nw, ny + ry, stroke, 14);
                page.draw_bezier(
                    nx,
                    ny + nh - ry,
                    nx,
                    ny + nh + 2,
                    nx + nw,
                    ny + nh + 2,
                    nx + nw,
                    ny + nh - ry,
                    stroke,
                    14,
                );
            }
            _ => {
                page.fill_rect(nx, ny, nw, nh, fill);
                page.stroke_rect(nx, ny, nw, nh, stroke, 14);
            }
        }
        let lbl_len = (n.label.chars().count() as i32).min(18);
        let tx = (cx - (lbl_len * 4) / 2).max(nx + 4);
        page.draw_text(tx, cy + 3, 8, PdfFont::HelveticaBold, PdfColor::rgb(248, 250, 252), &n.label);
    }

    // Mermaid Source Code Section (`y = 402..630`)
    page.draw_text(
        36,
        412,
        11,
        PdfFont::HelveticaBold,
        PdfColor::from_xrgb(0x1E293B),
        "Mermaid Source (.mmd)",
    );
    page.fill_rect(36, 420, 523, 206, PdfColor::from_xrgb(0x111827));
    page.stroke_rect(36, 420, 523, 206, PdfColor::from_xrgb(0x334155), 8);
    let mmd = serialize_mermaid(mode, dir, nodes, edges);
    for (idx, line) in mmd.lines().take(15).enumerate() {
        let ly = 436 + (idx as i32) * 12;
        page.draw_text(
            48,
            ly,
            8,
            PdfFont::Courier,
            PdfColor::from_xrgb(0xE2E8F0),
            line,
        );
    }

    // Component Inventory Section (`y = 644..800`)
    page.draw_text(
        36,
        648,
        11,
        PdfFont::HelveticaBold,
        PdfColor::from_xrgb(0x1E293B),
        "Node Inventory",
    );
    page.fill_rect(36, 656, 523, 18, PdfColor::from_xrgb(0x1E293B));
    page.draw_text(44, 668, 8, PdfFont::HelveticaBold, PdfColor::rgb(248, 250, 252), "ID");
    page.draw_text(110, 668, 8, PdfFont::HelveticaBold, PdfColor::rgb(248, 250, 252), "Label");
    page.draw_text(290, 668, 8, PdfFont::HelveticaBold, PdfColor::rgb(248, 250, 252), "Shape");
    page.draw_text(410, 668, 8, PdfFont::HelveticaBold, PdfColor::rgb(248, 250, 252), "Accent / Position");

    for (idx, n) in nodes.iter().take(8).enumerate() {
        let ry = 674 + (idx as i32) * 15;
        let bg = if idx % 2 == 0 {
            PdfColor::from_xrgb(0xF8FAFC)
        } else {
            PdfColor::from_xrgb(0xF1F5F9)
        };
        page.fill_rect(36, ry, 523, 15, bg);
        page.draw_text(44, ry + 11, 8, PdfFont::Courier, PdfColor::from_xrgb(0x0F172A), &n.code_id);
        page.draw_text(110, ry + 11, 8, PdfFont::Helvetica, PdfColor::from_xrgb(0x0F172A), &n.label);
        page.draw_text(290, ry + 11, 8, PdfFont::Helvetica, PdfColor::from_xrgb(0x334155), n.shape.full_name());
        let pos_s = format!("{} ({}, {})", accent_spec(n.color_idx).name, n.x, n.y);
        page.draw_text(410, ry + 11, 8, PdfFont::Courier, PdfColor::from_xrgb(0x334155), &pos_s);
    }

    page.draw_text(
        36,
        822,
        8,
        PdfFont::HelveticaOblique,
        PdfColor::from_xrgb(0x64748B),
        "Generated by ChartCraft (MIT) — Native FreeModOS Bidirectional Diagram & Mermaid Studio",
    );

    doc.add_page(page);
    doc.finish()
}

// ============================================================================
// 4. `.chart.json` Lossless Project Serializer & Hand-Written `no_std` Parser
// ============================================================================

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

pub fn serialize_project_json(proj: &ProjectData) -> String {
    let mode_s = match proj.mode {
        DiagramMode::Flowchart => "flowchart",
        DiagramMode::Sequence => "sequence",
        DiagramMode::Erd => "erd",
        DiagramMode::Architecture => "architecture",
    };
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"format\": \"chartcraft-v1\",\n");
    out.push_str(&format!("  \"title\": \"{}\",\n", escape_json(&proj.title)));
    out.push_str(&format!("  \"mode\": \"{}\",\n", mode_s));
    out.push_str(&format!("  \"layout_dir\": \"{}\",\n", proj.layout_dir.code()));
    out.push_str(&format!("  \"orthogonal\": {},\n", proj.orthogonal));
    out.push_str(&format!("  \"snap_to_grid\": {},\n", proj.snap_to_grid));
    out.push_str(&format!("  \"show_grid\": {},\n", proj.show_grid));
    out.push_str("  \"nodes\": [\n");
    for (i, n) in proj.nodes.iter().enumerate() {
        let comma = if i + 1 < proj.nodes.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"id\": {}, \"code_id\": \"{}\", \"label\": \"{}\", \"shape\": \"{}\", \"color\": {}, \"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}}}{}\n",
            n.id,
            escape_json(&n.code_id),
            escape_json(&n.label),
            n.shape.serialize_key(),
            n.color_idx,
            n.x,
            n.y,
            n.w,
            n.h,
            comma
        ));
    }
    out.push_str("  ],\n");
    out.push_str("  \"edges\": [\n");
    for (i, e) in proj.edges.iter().enumerate() {
        let comma = if i + 1 < proj.edges.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"id\": {}, \"from\": {}, \"to\": {}, \"label\": \"{}\", \"dashed\": {}, \"erd_rel\": \"{}\"}}{}\n",
            e.id,
            e.from,
            e.to,
            escape_json(&e.label),
            e.dashed,
            escape_json(&e.erd_rel),
            comma
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

#[derive(Debug, Clone)]
enum JsonVal {
    Str(String),
    Int(i64),
    Bool(bool),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
    Null,
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            JsonVal::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            JsonVal::Int(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\n' | b'\r' | b'\t' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        match self.peek() {
            Some(b'{') => self.parse_obj(depth + 1),
            Some(b'[') => self.parse_arr(depth + 1),
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b't') => self.expect_lit(b"true").map(|()| JsonVal::Bool(true)),
            Some(b'f') => self.expect_lit(b"false").map(|()| JsonVal::Bool(false)),
            Some(b'n') => self.expect_lit(b"null").map(|()| JsonVal::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_int().map(JsonVal::Int),
            _ => Err(String::from("Unexpected JSON token")),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(String::from("Invalid JSON literal"))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(String::from("Expected '\"'"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated escape"));
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    _ => out.push(esc as char),
                }
            } else {
                // Handle UTF-8 multi-byte slices cleanly
                let start = self.pos - 1;
                let width = if b < 0x80 {
                    1
                } else if b & 0xE0 == 0xC0 {
                    2
                } else if b & 0xF0 == 0xE0 {
                    3
                } else {
                    4
                };
                let end = (start + width).min(self.bytes.len());
                if let Ok(s) = core::str::from_utf8(&self.bytes[start..end]) {
                    out.push_str(s);
                }
                self.pos = end;
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid int UTF-8"))?;
        s.parse::<i64>().map_err(|_| String::from("Invalid integer"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(String::from("Expected ',' or ']'")),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(entries));
        }
        loop {
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(String::from("Expected ':'"));
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            entries.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(entries));
                }
                _ => return Err(String::from("Expected ',' or '}'")),
            }
        }
    }
}

pub fn parse_project_json(input: &str) -> Result<ProjectData, String> {
    let mut parser = JsonParser::new(input);
    let root = parser.parse_val(0)?;
    let fmt = root
        .get("format")
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    if fmt != "chartcraft-v1" {
        return Err(String::from("Unsupported project format (expected chartcraft-v1)"));
    }

    let title = String::from(
        root.get("title")
            .and_then(JsonVal::as_str)
            .unwrap_or("Untitled Diagram"),
    );
    let mode = match root.get("mode").and_then(JsonVal::as_str).unwrap_or("flowchart") {
        "sequence" => DiagramMode::Sequence,
        "erd" => DiagramMode::Erd,
        "architecture" => DiagramMode::Architecture,
        _ => DiagramMode::Flowchart,
    };
    let layout_dir = match root.get("layout_dir").and_then(JsonVal::as_str).unwrap_or("LR") {
        "TD" => LayoutDir::Td,
        _ => LayoutDir::Lr,
    };
    let orthogonal = root.get("orthogonal").and_then(JsonVal::as_bool).unwrap_or(true);
    let snap_to_grid = root.get("snap_to_grid").and_then(JsonVal::as_bool).unwrap_or(true);
    let show_grid = root.get("show_grid").and_then(JsonVal::as_bool).unwrap_or(true);

    let mut nodes = Vec::new();
    if let Some(arr) = root.get("nodes").and_then(JsonVal::as_arr) {
        for item in arr {
            let id = item.get("id").and_then(JsonVal::as_i64).unwrap_or(0) as u32;
            if id == 0 {
                continue;
            }
            let code_id = String::from(
                item.get("code_id")
                    .and_then(JsonVal::as_str)
                    .unwrap_or("N"),
            );
            let label = String::from(
                item.get("label")
                    .and_then(JsonVal::as_str)
                    .unwrap_or("Node"),
            );
            let shape = NodeShape::parse_key(
                item.get("shape")
                    .and_then(JsonVal::as_str)
                    .unwrap_or("rect"),
            );
            let color_idx = (item.get("color").and_then(JsonVal::as_i64).unwrap_or(0).max(0)
                as usize)
                % 6;
            let x = item.get("x").and_then(JsonVal::as_i64).unwrap_or(24) as i32;
            let y = item.get("y").and_then(JsonVal::as_i64).unwrap_or(40) as i32;
            let w = (item.get("w").and_then(JsonVal::as_i64).unwrap_or(112) as i32).clamp(64, 200);
            let h = (item.get("h").and_then(JsonVal::as_i64).unwrap_or(44) as i32).clamp(32, 96);
            nodes.push(DiagramNode {
                id,
                code_id,
                label,
                shape,
                color_idx,
                x,
                y,
                w,
                h,
            });
        }
    }

    let mut edges = Vec::new();
    if let Some(arr) = root.get("edges").and_then(JsonVal::as_arr) {
        for item in arr {
            let id = item.get("id").and_then(JsonVal::as_i64).unwrap_or(0) as u32;
            let from = item.get("from").and_then(JsonVal::as_i64).unwrap_or(0) as u32;
            let to = item.get("to").and_then(JsonVal::as_i64).unwrap_or(0) as u32;
            if id == 0 || from == 0 || to == 0 {
                continue;
            }
            let label = String::from(
                item.get("label")
                    .and_then(JsonVal::as_str)
                    .unwrap_or(""),
            );
            let dashed = item.get("dashed").and_then(JsonVal::as_bool).unwrap_or(false);
            let erd_rel = String::from(
                item.get("erd_rel")
                    .and_then(JsonVal::as_str)
                    .unwrap_or(""),
            );
            edges.push(DiagramEdge {
                id,
                from,
                to,
                label,
                dashed,
                erd_rel,
            });
        }
    }

    Ok(ProjectData {
        mode,
        title,
        layout_dir,
        orthogonal,
        snap_to_grid,
        show_grid,
        nodes,
        edges,
    })
}
