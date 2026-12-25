//! Real industry interop exports & imports for MindStudio Pro (`no_std + alloc`, zero-float):
//!
//! - **OPML 2.0 XML** (`map.opml`) — full export AND iterative import (XMind, MindNode, OmniOutliner).
//! - **Mermaid Mindmap** (`map.mmd`) — clean indented `mindmap` syntax (GitHub / Notion / mdok).
//! - **SVG 1.1** (`map.svg`) — vector cubic Beziers, orthogonal/fishbone lines, rounded nodes, badges.
//! - **Raster PNG** (`map.png`) — pure-integer software rasterizer via `studio_io::encode_png`.
//! - **Landscape PDF 1.4** (`map.pdf`) — Landscape A4 (`842x595pt`) vector PDF via `studio_io::PdfDoc`.
//! - **Lossless `.mind.json`** (`map.mind.json`) — full custom stack-safe JSON serializer & parser.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use gui_core::Font8x16;
use studio_io::{
    encode_png, parse_xml, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage, XmlElem, XmlWriter,
};

use crate::layout::{compute_layout, eval_cubic_bezier_i32, EdgeKind, MapLayout};
use crate::model::{
    sanitize_single_line, truncate_utf8, LayoutMode, MindMap, MindNode, Priority, ThemeId,
    MAX_LABEL_LEN, MAX_NODES_LIMIT, MAX_NOTE_LEN,
};

// ============================================================================
// 1. OPML 2.0 XML Export & Import (Iterative — 64 KiB bare-metal stack safe)
// ============================================================================

/// Export mindmap as standards-compliant OPML 2.0 XML (`<opml version="2.0">`).
pub fn export_opml(map: &MindMap) -> String {
    let mut w = XmlWriter::with_decl();
    w.open("opml", &[("version", "2.0")]);
    w.raw("\n  ");
    w.open("head", &[]);
    w.raw("\n    ");
    w.elem_text("title", &[], &map.title);
    w.raw("\n    ");
    w.elem_text("ownerName", &[], "MindStudio Pro (FreeModOS)");
    w.raw("\n    ");
    w.elem_text("expansionState", &[], map.layout.as_str());
    w.raw("\n  ");
    w.close("head");
    w.raw("\n  ");
    w.open("body", &[]);
    w.raw("\n");

    // Iterative DFS emitter using explicit open/close stack events
    enum Event {
        Open(u32, usize),
        Close(usize),
    }
    let mut stack = vec![Event::Open(map.root_id, 2)];
    while let Some(ev) = stack.pop() {
        match ev {
            Event::Close(indent) => {
                for _ in 0..indent {
                    w.raw("  ");
                }
                w.close("outline");
                w.raw("\n");
            }
            Event::Open(id, indent) => {
                let Some(node) = map.node(id) else { continue };
                for _ in 0..indent {
                    w.raw("  ");
                }
                let prog_str = format!("{}", node.progress);
                let color_str = format!("{}", node.color_idx);
                let mut attrs: Vec<(&str, &str)> = Vec::with_capacity(6);
                attrs.push(("text", &node.label));
                if !node.note.is_empty() {
                    attrs.push(("_note", &node.note));
                }
                if node.priority != Priority::None {
                    attrs.push(("priority", node.priority.as_str()));
                }
                if node.progress > 0 {
                    attrs.push(("progress", &prog_str));
                }
                attrs.push(("color", &color_str));
                if node.collapsed {
                    attrs.push(("collapsed", "true"));
                }

                if node.children.is_empty() {
                    w.empty("outline", &attrs);
                    w.raw("\n");
                } else {
                    w.open("outline", &attrs);
                    w.raw("\n");
                    stack.push(Event::Close(indent));
                    for &ch in node.children.iter().rev() {
                        stack.push(Event::Open(ch, indent + 1));
                    }
                }
            }
        }
    }

    w.raw("  ");
    w.close("body");
    w.raw("\n");
    w.close("opml");
    w.raw("\n");
    w.finish()
}

/// Import an OPML 2.0 XML document into a `MindMap` iteratively.
pub fn import_opml(xml_text: &str) -> Result<MindMap, String> {
    let root_xml = parse_xml(xml_text)?;
    if !root_xml.local().eq_ignore_ascii_case("opml") {
        return Err(String::from("OPML root element must be <opml>"));
    }

    let head_title = root_xml
        .child("head")
        .and_then(|h| h.child("title"))
        .map(|t| sanitize_single_line(&t.text_content(), MAX_LABEL_LEN))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("Imported Mindmap"));

    let layout = root_xml
        .child("head")
        .and_then(|h| h.child("expansionState"))
        .map(|e| LayoutMode::from_str(e.text_content().trim()))
        .unwrap_or(LayoutMode::Radial);

    let body = root_xml
        .child("body")
        .ok_or_else(|| String::from("OPML missing <body> element"))?;
    let top_outlines: Vec<&XmlElem> = body.children_named("outline").collect();
    if top_outlines.is_empty() {
        return Err(String::from("OPML <body> contains no <outline> nodes"));
    }

    let mut map = MindMap {
        title: head_title.clone(),
        layout,
        theme: ThemeId::MidnightNeon,
        root_id: 1,
        next_id: 2,
        nodes: Vec::new(),
    };

    let parse_outline_attrs = |el: &XmlElem, fallback_color: u8| -> (String, String, Priority, u8, u8, bool) {
        let raw_lbl = el
            .attr("text")
            .or_else(|| el.attr("title"))
            .unwrap_or("Topic");
        let label = sanitize_single_line(raw_lbl, MAX_LABEL_LEN);
        let label = if label.is_empty() {
            String::from("Topic")
        } else {
            label
        };
        let note = el
            .attr("_note")
            .or_else(|| el.attr("note"))
            .map(|s| truncate_utf8(s, MAX_NOTE_LEN))
            .unwrap_or_default();
        let priority = el.attr("priority").map(Priority::from_str).unwrap_or(Priority::None);
        let progress = el
            .attr("progress")
            .and_then(|s| s.trim().parse::<u8>().ok())
            .unwrap_or(0)
            .min(100);
        let color_idx = el
            .attr("color")
            .and_then(|s| s.trim().parse::<u8>().ok())
            .map(|c| c % 6)
            .unwrap_or(fallback_color % 6);
        let collapsed = el
            .attr("collapsed")
            .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
            .unwrap_or(false);
        (label, note, priority, progress, color_idx, collapsed)
    };

    let mut stack: Vec<(u32, &XmlElem, u8)> = Vec::new();
    if top_outlines.len() == 1 {
        let first = top_outlines[0];
        let (label, note, priority, progress, color_idx, collapsed) = parse_outline_attrs(first, 0);
        map.nodes.push(MindNode {
            id: 1,
            parent_id: None,
            label: label.clone(),
            note,
            color_idx,
            priority,
            progress,
            collapsed,
            children: Vec::new(),
        });
        if map.title == "Imported Mindmap" {
            map.title = label;
        }
        let kids: Vec<&XmlElem> = first.children_named("outline").collect();
        for (i, ch) in kids.into_iter().enumerate().rev() {
            stack.push((1, ch, (i % 6) as u8));
        }
    } else {
        map.nodes.push(MindNode {
            id: 1,
            parent_id: None,
            label: head_title,
            note: String::new(),
            color_idx: 0,
            priority: Priority::None,
            progress: 0,
            collapsed: false,
            children: Vec::new(),
        });
        for (i, ch) in top_outlines.into_iter().enumerate().rev() {
            stack.push((1, ch, (i % 6) as u8));
        }
    }

    while let Some((parent_id, elem, default_col)) = stack.pop() {
        if map.nodes.len() >= MAX_NODES_LIMIT {
            break;
        }
        let (label, note, priority, progress, color_idx, collapsed) =
            parse_outline_attrs(elem, default_col);
        let nid = map.insert_node(parent_id, &label, &note, color_idx, priority, progress);
        if let Some(n) = map.node_mut(nid) {
            n.collapsed = collapsed;
        }
        let kids: Vec<&XmlElem> = elem.children_named("outline").collect();
        for ch in kids.into_iter().rev() {
            stack.push((nid, ch, color_idx));
        }
    }

    Ok(map)
}

// ============================================================================
// 2. Mermaid Mindmap Export (`map.mmd`)
// ============================================================================

fn sanitize_mermaid_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' => out.push(' '),
            '\n' | '\r' | '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    String::from(out.trim())
}

/// Export clean Mermaid `mindmap` indented syntax ready for GitHub, Notion, and mdok.
pub fn export_mermaid(map: &MindMap) -> String {
    let mut out = String::with_capacity(512);
    out.push_str("%% Exported by MindStudio Pro (FreeModOS)\n");
    out.push_str(&format!(
        "%% Layout: {} | Nodes: {}\n",
        map.layout.display_name(),
        map.node_count()
    ));
    out.push_str("mindmap\n");

    for (id, depth) in map.all_preorder() {
        let Some(node) = map.node(id) else { continue };
        let indent_spaces = (depth as usize + 1) * 2;
        for _ in 0..indent_spaces {
            out.push(' ');
        }
        let clean = sanitize_mermaid_text(&node.label);
        let safe = if clean.is_empty() {
            String::from("Topic")
        } else {
            clean
        };
        if depth == 0 {
            out.push_str(&format!("root(({safe}))\n"));
        } else {
            let mut suffix = String::new();
            if node.priority != Priority::None {
                suffix.push_str(&format!(" {}", node.priority.as_str()));
            }
            if node.progress == 100 {
                suffix.push_str(" Done");
            } else if node.progress > 0 {
                suffix.push_str(&format!(" {}%", node.progress));
            }
            if depth == 1 {
                out.push_str(&format!("({safe}{suffix})\n"));
            } else {
                out.push_str(&format!("{safe}{suffix}\n"));
            }
        }
    }
    out
}

// ============================================================================
// 3. SVG 1.1 Vector Export (`map.svg`)
// ============================================================================

fn hex_xrgb(c: u32) -> String {
    format!("#{:06X}", c & 0x00FF_FFFF)
}

/// Export vector SVG 1.1 diagram with smooth curves, rounded cards, and branch colors.
pub fn export_svg(map: &MindMap) -> String {
    let layout = compute_layout(map);
    let pal = map.theme.palette();
    let pad = 44i32;
    let ox = layout.bounds.left - pad;
    let oy = layout.bounds.top - pad - 24;
    let w = (layout.bounds.width() + pad * 2).max(480);
    let h = (layout.bounds.height() + pad * 2 + 36).max(320);

    let mut wxml = XmlWriter::with_decl();
    let ws = format!("{w}");
    let hs = format!("{h}");
    let vb = format!("0 0 {w} {h}");
    wxml.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("version", "1.1"),
            ("width", &ws),
            ("height", &hs),
            ("viewBox", &vb),
        ],
    );
    wxml.raw("\n  ");
    wxml.elem_text("title", &[], &map.title);
    wxml.raw("\n  ");

    // Canvas backdrop
    let bg_hex = hex_xrgb(pal.canvas_bg);
    wxml.empty(
        "rect",
        &[
            ("x", "0"),
            ("y", "0"),
            ("width", &ws),
            ("height", &hs),
            ("fill", &bg_hex),
        ],
    );
    wxml.raw("\n  ");

    // Subtle title header inside SVG
    let hdr_txt = format!(
        "{} — {} ({} nodes)",
        map.title,
        map.layout.display_name(),
        map.node_count()
    );
    let muted_hex = hex_xrgb(pal.muted);
    wxml.elem_text(
        "text",
        &[
            ("x", "20"),
            ("y", "26"),
            ("fill", &muted_hex),
            ("font-family", "sans-serif"),
            ("font-size", "13"),
            ("font-weight", "600"),
        ],
        &hdr_txt,
    );
    wxml.raw("\n");

    // Connectors
    wxml.raw("  ");
    wxml.open("g", &[("id", "edges"), ("fill", "none"), ("stroke-linecap", "round")]);
    wxml.raw("\n");
    for edge in &layout.edges {
        let col = hex_xrgb(pal.branch_xrgb(edge.color_idx));
        match edge.kind {
            EdgeKind::CubicBezier {
                x0,
                y0,
                cx1,
                cy1,
                cx2,
                cy2,
                x3,
                y3,
            } => {
                let d = format!(
                    "M {} {} C {} {}, {} {}, {} {}",
                    x0 - ox,
                    y0 - oy,
                    cx1 - ox,
                    cy1 - oy,
                    cx2 - ox,
                    cy2 - oy,
                    x3 - ox,
                    y3 - oy
                );
                wxml.raw("    ");
                wxml.empty(
                    "path",
                    &[("d", &d), ("stroke", &col), ("stroke-width", "2.5")],
                );
                wxml.raw("\n");
            }
            EdgeKind::OrthoDown {
                x0,
                y0,
                mid_y,
                x1,
                y1,
            } => {
                let d = format!(
                    "M {} {} L {} {} L {} {} L {} {}",
                    x0 - ox,
                    y0 - oy,
                    x0 - ox,
                    mid_y - oy,
                    x1 - ox,
                    mid_y - oy,
                    x1 - ox,
                    y1 - oy
                );
                wxml.raw("    ");
                wxml.empty(
                    "path",
                    &[("d", &d), ("stroke", &col), ("stroke-width", "2.2")],
                );
                wxml.raw("\n");
            }
            EdgeKind::Line {
                x0,
                y0,
                x1,
                y1,
                thick,
            } => {
                let sw = format!("{thick}");
                let sx0 = format!("{}", x0 - ox);
                let sy0 = format!("{}", y0 - oy);
                let sx1 = format!("{}", x1 - ox);
                let sy1 = format!("{}", y1 - oy);
                wxml.raw("    ");
                wxml.empty(
                    "line",
                    &[
                        ("x1", &sx0),
                        ("y1", &sy0),
                        ("x2", &sx1),
                        ("y2", &sy1),
                        ("stroke", &col),
                        ("stroke-width", &sw),
                    ],
                );
                wxml.raw("\n");
            }
        }
    }
    wxml.raw("  ");
    wxml.close("g");
    wxml.raw("\n  ");

    // Nodes
    wxml.open("g", &[("id", "nodes")]);
    wxml.raw("\n");
    for ng in &layout.nodes {
        let Some(node) = map.node(ng.id) else { continue };
        let nx = ng.rect.left - ox;
        let ny = ng.rect.top - oy;
        let nw = ng.rect.width();
        let nh = ng.rect.height();
        let branch_col = hex_xrgb(pal.branch_xrgb(ng.color_idx));
        let fill_hex = if ng.depth == 0 {
            hex_xrgb(pal.root_bg)
        } else {
            hex_xrgb(pal.node_bg)
        };
        let fg_hex = if ng.depth == 0 && pal.is_light {
            String::from("#FFFFFF")
        } else {
            hex_xrgb(pal.text)
        };
        let rx_s = if ng.depth == 0 { "12" } else { "8" };
        let sw_s = if ng.depth == 0 { "3" } else { "2" };
        let sx = format!("{nx}");
        let sy = format!("{ny}");
        let snw = format!("{nw}");
        let snh = format!("{nh}");

        wxml.raw("    ");
        wxml.empty(
            "rect",
            &[
                ("x", &sx),
                ("y", &sy),
                ("width", &snw),
                ("height", &snh),
                ("rx", rx_s),
                ("ry", rx_s),
                ("fill", &fill_hex),
                ("stroke", &branch_col),
                ("stroke-width", sw_s),
            ],
        );
        wxml.raw("\n");

        // Progress mini-bar inside bottom of node
        if node.progress > 0 {
            let bar_w = ((nw - 16) * node.progress as i32) / 100;
            if bar_w > 0 {
                let bx = format!("{}", nx + 8);
                let by = format!("{}", ny + nh - 5);
                let bw = format!("{bar_w}");
                wxml.raw("    ");
                wxml.empty(
                    "rect",
                    &[
                        ("x", &bx),
                        ("y", &by),
                        ("width", &bw),
                        ("height", "3"),
                        ("rx", "1"),
                        ("fill", &branch_col),
                    ],
                );
                wxml.raw("\n");
            }
        }

        // Priority pill badge
        let mut text_x = nx + 10;
        if node.priority != Priority::None {
            let phex = hex_xrgb(node.priority.badge_xrgb());
            let px = format!("{}", nx + 8);
            let py = format!("{}", ny + (nh - 16) / 2);
            wxml.raw("    ");
            wxml.empty(
                "rect",
                &[
                    ("x", &px),
                    ("y", &py),
                    ("width", "22"),
                    ("height", "15"),
                    ("rx", "4"),
                    ("fill", &phex),
                ],
            );
            wxml.raw("\n    ");
            let ptx = format!("{}", nx + 12);
            let pty = format!("{}", ny + (nh - 16) / 2 + 11);
            wxml.elem_text(
                "text",
                &[
                    ("x", &ptx),
                    ("y", &pty),
                    ("fill", "#FFFFFF"),
                    ("font-family", "sans-serif"),
                    ("font-size", "10"),
                    ("font-weight", "700"),
                ],
                node.priority.as_str(),
            );
            wxml.raw("\n");
            text_x = nx + 35;
        }

        let tx = format!("{text_x}");
        let ty = format!("{}", ny + nh / 2 + 4);
        let fsize = if ng.depth == 0 { "14" } else { "12" };
        let fweight = if ng.depth <= 1 { "700" } else { "500" };
        wxml.raw("    ");
        wxml.elem_text(
            "text",
            &[
                ("x", &tx),
                ("y", &ty),
                ("fill", &fg_hex),
                ("font-family", "sans-serif"),
                ("font-size", fsize),
                ("font-weight", fweight),
            ],
            &node.label,
        );
        wxml.raw("\n");
    }
    wxml.raw("  ");
    wxml.close("g");
    wxml.raw("\n");
    wxml.close("svg");
    wxml.raw("\n");
    wxml.finish()
}

// ============================================================================
// 4. Pure-Integer Raster PNG Export (`map.png`)
// ============================================================================

#[inline]
fn pack_xrgb(c: u32) -> u32 {
    RgbaImage::pack(
        ((c >> 16) & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        (c & 0xFF) as u8,
        255,
    )
}

fn rgba_fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, col: u32) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for py in y0..y1 {
        for px in x0..x1 {
            img.set(px as u32, py as u32, col);
        }
    }
}

fn rgba_fill_rounded_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, rad: i32, col: u32) {
    let r = rad.min(w / 2).min(h / 2).max(0);
    let r2 = r * r;
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    for py in y0..y1 {
        for px in x0..x1 {
            let lx = px - x;
            let ly = py - y;
            let inside = if lx < r && ly < r {
                let dx = r - 1 - lx;
                let dy = r - 1 - ly;
                dx * dx + dy * dy <= r2
            } else if lx >= w - r && ly < r {
                let dx = lx - (w - r);
                let dy = r - 1 - ly;
                dx * dx + dy * dy <= r2
            } else if lx < r && ly >= h - r {
                let dx = r - 1 - lx;
                let dy = ly - (h - r);
                dx * dx + dy * dy <= r2
            } else if lx >= w - r && ly >= h - r {
                let dx = lx - (w - r);
                let dy = ly - (h - r);
                dx * dx + dy * dy <= r2
            } else {
                true
            };
            if inside {
                img.set(px as u32, py as u32, col);
            }
        }
    }
}

fn rgba_stroke_rect_border(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    thick: i32,
    col: u32,
) {
    let t = thick.max(1);
    rgba_fill_rect(img, x, y, w, t, col);
    rgba_fill_rect(img, x, y + h - t, w, t, col);
    rgba_fill_rect(img, x, y, t, h, col);
    rgba_fill_rect(img, x + w - t, y, t, h, col);
}

fn rgba_dot(img: &mut RgbaImage, cx: i32, cy: i32, rad: i32, col: u32) {
    let r = rad.max(0);
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r + r {
                let px = cx + dx;
                let py = cy + dy;
                if px >= 0 && py >= 0 && px < img.width as i32 && py < img.height as i32 {
                    img.set(px as u32, py as u32, col);
                }
            }
        }
    }
}

fn rgba_line(img: &mut RgbaImage, mut x0: i32, mut y0: i32, x1: i32, y1: i32, rad: i32, col: u32) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..4096 {
        rgba_dot(img, x0, y0, rad, col);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn rgba_draw_text_8x16(
    img: &mut RgbaImage,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    max_x: i32,
    text: &str,
    col: u32,
) {
    let mut pen_x = x;
    for ch in text.chars() {
        if pen_x + 8 > max_x {
            break;
        }
        let b = if (ch as u32) < 128 { ch as u8 } else { b'?' };
        let glyph = font.glyph(b);
        for (row, &bits) in glyph.iter().enumerate() {
            let py = y + row as i32;
            if py < 0 || py >= img.height as i32 {
                continue;
            }
            for col_i in 0..8 {
                if (bits & (0x80 >> col_i)) != 0 {
                    let px = pen_x + col_i;
                    if px >= 0 && px < img.width as i32 {
                        img.set(px as u32, py as u32, col);
                    }
                }
            }
        }
        pen_x += 8;
    }
}

/// Render the full mindmap to an `RgbaImage` (`960 x 640`) using pure integer rasterization.
pub fn render_map_rgba(map: &MindMap) -> RgbaImage {
    let layout = compute_layout(map);
    let pal = map.theme.palette();
    let img_w: u32 = 960;
    let img_h: u32 = 640;
    let mut img = RgbaImage::new(img_w, img_h, pack_xrgb(pal.canvas_bg))
        .unwrap_or_else(|| RgbaImage {
            width: 1,
            height: 1,
            pixels: vec![pack_xrgb(pal.canvas_bg)],
        });

    // Dot grid
    let dot_c = pack_xrgb(pal.grid_dot);
    let mut gy = 48i32;
    while gy < img_h as i32 - 16 {
        let mut gx = 20i32;
        while gx < img_w as i32 - 16 {
            img.set(gx as u32, gy as u32, dot_c);
            gx += 24;
        }
        gy += 24;
    }

    // Header bar
    let font = Font8x16::embedded();
    rgba_fill_rect(&mut img, 0, 0, img_w as i32, 34, pack_xrgb(pal.chrome_bg));
    rgba_fill_rect(&mut img, 0, 33, img_w as i32, 1, pack_xrgb(pal.border));
    let hdr = format!(
        "MindStudio Pro  |  {}  |  {}  ({} nodes)",
        map.title,
        map.layout.display_name(),
        map.node_count()
    );
    rgba_draw_text_8x16(&mut img, &font, 14, 9, img_w as i32 - 14, &hdr, pack_xrgb(pal.text));

    // Integer fit transform from world bounds to image viewport
    let vp_l = 24i32;
    let vp_t = 48i32;
    let vp_w = img_w as i32 - 48;
    let vp_h = img_h as i32 - 68;
    let bw = layout.bounds.width().max(1);
    let bh = layout.bounds.height().max(1);
    let scale_num = ((vp_w * 100) / bw).min((vp_h * 100) / bh).clamp(35, 130);
    let wcx = (layout.bounds.left + layout.bounds.right) / 2;
    let wcy = (layout.bounds.top + layout.bounds.bottom) / 2;
    let scx = vp_l + vp_w / 2;
    let scy = vp_t + vp_h / 2;
    let tx = |wx: i32| -> i32 { scx + ((wx - wcx) * scale_num) / 100 };
    let ty = |wy: i32| -> i32 { scy + ((wy - wcy) * scale_num) / 100 };

    // Edges
    for edge in &layout.edges {
        let ecol = pack_xrgb(pal.branch_xrgb(edge.color_idx));
        match edge.kind {
            EdgeKind::CubicBezier {
                x0,
                y0,
                cx1,
                cy1,
                cx2,
                cy2,
                x3,
                y3,
            } => {
                let steps = 20;
                let mut prev = (tx(x0), ty(y0));
                for s in 1..=steps {
                    let (bx, by) = eval_cubic_bezier_i32(x0, y0, cx1, cy1, cx2, cy2, x3, y3, s, steps);
                    let cur = (tx(bx), ty(by));
                    rgba_line(&mut img, prev.0, prev.1, cur.0, cur.1, 1, ecol);
                    prev = cur;
                }
            }
            EdgeKind::OrthoDown {
                x0,
                y0,
                mid_y,
                x1,
                y1,
            } => {
                let (sx0, sy0) = (tx(x0), ty(y0));
                let smy = ty(mid_y);
                let (sx1, sy1) = (tx(x1), ty(y1));
                rgba_line(&mut img, sx0, sy0, sx0, smy, 1, ecol);
                rgba_line(&mut img, sx0, smy, sx1, smy, 1, ecol);
                rgba_line(&mut img, sx1, smy, sx1, sy1, 1, ecol);
            }
            EdgeKind::Line {
                x0,
                y0,
                x1,
                y1,
                thick,
            } => {
                let rad = ((thick as i32) / 2).clamp(1, 2);
                rgba_line(&mut img, tx(x0), ty(y0), tx(x1), ty(y1), rad, ecol);
            }
        }
    }

    // Nodes
    for ng in &layout.nodes {
        let Some(node) = map.node(ng.id) else { continue };
        let l = tx(ng.rect.left);
        let t = ty(ng.rect.top);
        let r = tx(ng.rect.right);
        let b = ty(ng.rect.bottom);
        let nw = (r - l).max(24);
        let nh = (b - t).max(20);
        let bcol = pack_xrgb(pal.branch_xrgb(ng.color_idx));
        let fill = if ng.depth == 0 {
            pack_xrgb(pal.root_bg)
        } else {
            pack_xrgb(pal.node_bg)
        };
        let text_col = if ng.depth == 0 && pal.is_light {
            pack_xrgb(0xFFFFFF)
        } else {
            pack_xrgb(pal.text)
        };

        rgba_fill_rounded_rect(&mut img, l, t, nw, nh, 6, fill);
        rgba_stroke_rect_border(&mut img, l, t, nw, nh, if ng.depth == 0 { 2 } else { 1 }, bcol);
        // Left accent stripe
        rgba_fill_rect(&mut img, l + 1, t + 3, 4, (nh - 6).max(1), bcol);

        if node.progress > 0 && nh >= 20 {
            let pw = ((nw - 12) * node.progress as i32) / 100;
            if pw > 0 {
                rgba_fill_rect(&mut img, l + 6, t + nh - 4, pw, 2, bcol);
            }
        }

        let text_y = t + ((nh - 16) / 2).max(1);
        rgba_draw_text_8x16(&mut img, &font, l + 9, text_y, l + nw - 6, &node.label, text_col);
    }

    img
}

pub fn export_png(map: &MindMap) -> Vec<u8> {
    let img = render_map_rgba(map);
    encode_png(&img)
}

// ============================================================================
// 5. Landscape A4 PDF 1.4 Vector Export (`map.pdf`)
// ============================================================================

/// Export a crisp vector Landscape A4 (`842 x 595 pt`) PDF 1.4 diagram.
pub fn export_pdf(map: &MindMap) -> Vec<u8> {
    let layout: MapLayout = compute_layout(map);
    let pal = map.theme.palette();

    let mut doc = PdfDoc::new(&map.title);
    let mut page = PdfPage::new(842, 595); // Landscape A4

    // Page background
    page.fill_rect(0, 0, 842, 595, PdfColor::from_xrgb(pal.canvas_bg));

    // Top header banner
    page.fill_rect(0, 0, 842, 44, PdfColor::from_xrgb(pal.chrome_bg));
    page.draw_line(0, 44, 842, 44, PdfColor::from_xrgb(pal.accent), 12);
    page.draw_text(
        24,
        28,
        15,
        PdfFont::HelveticaBold,
        PdfColor::from_xrgb(pal.text),
        &format!("MindStudio Pro — {}", map.title),
    );
    page.draw_text(
        520,
        28,
        10,
        PdfFont::Helvetica,
        PdfColor::from_xrgb(pal.muted),
        &format!(
            "Layout: {} | Theme: {} | {} nodes | Avg {}%",
            map.layout.display_name(),
            map.theme.display_name(),
            map.node_count(),
            map.average_progress()
        ),
    );

    // Map world bounds into landscape canvas box (28..814, 58..558)
    let vp_l = 28i32;
    let vp_t = 58i32;
    let vp_w = 786i32;
    let vp_h = 496i32;
    let bw = layout.bounds.width().max(1);
    let bh = layout.bounds.height().max(1);
    let scale = ((vp_w * 100) / bw).min((vp_h * 100) / bh).clamp(25, 110);
    let wcx = (layout.bounds.left + layout.bounds.right) / 2;
    let wcy = (layout.bounds.top + layout.bounds.bottom) / 2;
    let pcx = vp_l + vp_w / 2;
    let pcy = vp_t + vp_h / 2;
    let px = |wx: i32| -> i32 { pcx + ((wx - wcx) * scale) / 100 };
    let py = |wy: i32| -> i32 { pcy + ((wy - wcy) * scale) / 100 };

    // Vector edges
    for edge in &layout.edges {
        let c = PdfColor::from_xrgb(pal.branch_xrgb(edge.color_idx));
        match edge.kind {
            EdgeKind::CubicBezier {
                x0,
                y0,
                cx1,
                cy1,
                cx2,
                cy2,
                x3,
                y3,
            } => {
                page.draw_bezier(
                    px(x0),
                    py(y0),
                    px(cx1),
                    py(cy1),
                    px(cx2),
                    py(cy2),
                    px(x3),
                    py(y3),
                    c,
                    18,
                );
            }
            EdgeKind::OrthoDown {
                x0,
                y0,
                mid_y,
                x1,
                y1,
            } => {
                let (ax, ay) = (px(x0), py(y0));
                let my = py(mid_y);
                let (bx, by) = (px(x1), py(y1));
                page.draw_line(ax, ay, ax, my, c, 15);
                page.draw_line(ax, my, bx, my, c, 15);
                page.draw_line(bx, my, bx, by, c, 15);
            }
            EdgeKind::Line {
                x0,
                y0,
                x1,
                y1,
                thick,
            } => {
                page.draw_line(px(x0), py(y0), px(x1), py(y1), c, (thick as i32) * 8);
            }
        }
    }

    // Vector node boxes + labels
    for ng in &layout.nodes {
        let Some(node) = map.node(ng.id) else { continue };
        let l = px(ng.rect.left);
        let t = py(ng.rect.top);
        let r = px(ng.rect.right);
        let b = py(ng.rect.bottom);
        let w = (r - l).max(20);
        let h = (b - t).max(14);
        let bcol = PdfColor::from_xrgb(pal.branch_xrgb(ng.color_idx));
        let fill = if ng.depth == 0 {
            PdfColor::from_xrgb(pal.root_bg)
        } else {
            PdfColor::from_xrgb(pal.node_bg)
        };
        let fg = if ng.depth == 0 && pal.is_light {
            PdfColor::rgb(255, 255, 255)
        } else {
            PdfColor::from_xrgb(pal.text)
        };

        page.fill_rect(l, t, w, h, fill);
        page.stroke_rect(l, t, w, h, bcol, if ng.depth == 0 { 22 } else { 14 });
        page.fill_rect(l, t, 4, h, bcol);

        if node.progress > 0 {
            let pw = ((w - 8) * node.progress as i32) / 100;
            if pw > 0 {
                page.fill_rect(l + 5, t + h - 3, pw, 2, bcol);
            }
        }

        let font = if ng.depth <= 1 {
            PdfFont::HelveticaBold
        } else {
            PdfFont::Helvetica
        };
        let fsize = if ng.depth == 0 { 10 } else { 8 };
        let badge = if node.priority != Priority::None {
            format!("[{}] {}", node.priority.as_str(), node.label)
        } else {
            node.label.clone()
        };
        page.draw_text(l + 7, t + h / 2 + 3, fsize, font, fg, &badge);
    }

    // Footer
    page.draw_line(24, 566, 818, 566, PdfColor::from_xrgb(pal.border), 6);
    page.draw_text(
        24,
        582,
        8,
        PdfFont::Helvetica,
        PdfColor::from_xrgb(pal.muted),
        "Generated natively on FreeModOS with MindStudio Pro (100% MIT pure-integer PDF 1.4)",
    );

    doc.add_page(page);
    doc.finish()
}

// ============================================================================
// 6. Lossless `.mind.json` Serializer & Parser (Zero-Float, Stack-Safe)
// ============================================================================

fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serialize full lossless `.mind.json` project document.
pub fn serialize_mind_json(map: &MindMap, selected_id: u32, pan_x: i32, pan_y: i32, zoom_pct: i32) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"format\": \"mindstudio-v1\",\n");
    out.push_str("  \"title\": ");
    write_json_str(&mut out, &map.title);
    out.push_str(",\n");
    out.push_str("  \"layout\": ");
    write_json_str(&mut out, map.layout.as_str());
    out.push_str(",\n");
    out.push_str("  \"theme\": ");
    write_json_str(&mut out, map.theme.as_str());
    out.push_str(",\n");
    out.push_str(&format!("  \"root_id\": {},\n", map.root_id));
    out.push_str(&format!("  \"next_id\": {},\n", map.next_id));
    out.push_str(&format!("  \"selected_id\": {},\n", selected_id));
    out.push_str(&format!("  \"pan_x\": {},\n", pan_x));
    out.push_str(&format!("  \"pan_y\": {},\n", pan_y));
    out.push_str(&format!("  \"zoom_pct\": {},\n", zoom_pct));
    out.push_str("  \"nodes\": [\n");
    for (idx, n) in map.nodes.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", n.id));
        match n.parent_id {
            Some(pid) => out.push_str(&format!("      \"parent_id\": {},\n", pid)),
            None => out.push_str("      \"parent_id\": null,\n"),
        }
        out.push_str("      \"label\": ");
        write_json_str(&mut out, &n.label);
        out.push_str(",\n");
        out.push_str("      \"note\": ");
        write_json_str(&mut out, &n.note);
        out.push_str(",\n");
        out.push_str(&format!("      \"color_idx\": {},\n", n.color_idx));
        out.push_str("      \"priority\": ");
        write_json_str(&mut out, n.priority.as_str());
        out.push_str(",\n");
        out.push_str(&format!("      \"progress\": {},\n", n.progress));
        out.push_str(&format!(
            "      \"collapsed\": {},\n",
            if n.collapsed { "true" } else { "false" }
        ));
        out.push_str("      \"children\": [");
        for (ci, &cid) in n.children.iter().enumerate() {
            if ci > 0 {
                out.push_str(", ");
            }
            out.push_str(&format!("{cid}"));
        }
        out.push_str("]\n    }");
        if idx + 1 < map.nodes.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

/// Decoded project state returned by `parse_mind_json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedMindProject {
    pub map: MindMap,
    pub selected_id: u32,
    pub pan_x: i32,
    pub pan_y: i32,
    pub zoom_pct: i32,
}

struct JsonCursor<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(src: &'a str) -> Self {
        let s = src.strip_prefix('\u{FEFF}').unwrap_or(src);
        Self {
            src: s,
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&ch) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("JSON expected '{}' at byte {}", ch as char, self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .ok_or_else(|| String::from("JSON unterminated escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err(String::from("JSON short \\u escape"));
                        }
                        let hex = &self.src[self.pos..self.pos + 4];
                        self.pos += 4;
                        if let Ok(cp) = u32::from_str_radix(hex, 16) {
                            if let Some(c) = char::from_u32(cp) {
                                out.push(c);
                            }
                        }
                    }
                    other => out.push(other as char),
                }
            } else {
                let ch = self.src[self.pos..].chars().next().unwrap_or(' ');
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("JSON unterminated string"))
    }

    fn parse_i64(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(format!("JSON expected integer at byte {}", self.pos));
        }
        self.src[start..self.pos]
            .parse::<i64>()
            .map_err(|_| String::from("JSON invalid integer"))
    }

    fn parse_bool(&mut self) -> Result<bool, String> {
        self.skip_ws();
        if self.src[self.pos..].starts_with("true") {
            self.pos += 4;
            Ok(true)
        } else if self.src[self.pos..].starts_with("false") {
            self.pos += 5;
            Ok(false)
        } else {
            Err(format!("JSON expected bool at byte {}", self.pos))
        }
    }

    fn parse_opt_u32(&mut self) -> Result<Option<u32>, String> {
        self.skip_ws();
        if self.src[self.pos..].starts_with("null") {
            self.pos += 4;
            Ok(None)
        } else {
            let v = self.parse_i64()?;
            Ok(Some(v.max(0) as u32))
        }
    }

    fn skip_value(&mut self) -> Result<(), String> {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Some(b'"') => {
                    let _ = self.parse_string()?;
                }
                Some(b'{') | Some(b'[') => {
                    self.pos += 1;
                    depth += 1;
                    continue;
                }
                Some(b'}') | Some(b']') => {
                    if depth == 0 {
                        return Ok(());
                    }
                    self.pos += 1;
                    depth -= 1;
                }
                Some(b',') | Some(b':') if depth > 0 => {
                    self.pos += 1;
                    continue;
                }
                Some(_) => {
                    while self.pos < self.bytes.len()
                        && !matches!(
                            self.bytes[self.pos],
                            b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'
                        )
                    {
                        self.pos += 1;
                    }
                }
                None => return Err(String::from("JSON unexpected EOF")),
            }
            if depth == 0 {
                return Ok(());
            }
        }
    }

    fn parse_u32_array(&mut self) -> Result<Vec<u32>, String> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            let v = self.parse_i64()?;
            out.push(v.max(0) as u32);
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(String::from("JSON expected ',' or ']' in children array")),
            }
        }
        Ok(out)
    }

    fn parse_node_obj(&mut self) -> Result<MindNode, String> {
        self.expect(b'{')?;
        let mut node = MindNode {
            id: 0,
            parent_id: None,
            label: String::new(),
            note: String::new(),
            color_idx: 0,
            priority: Priority::None,
            progress: 0,
            collapsed: false,
            children: Vec::new(),
        };
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(node);
        }
        loop {
            let key = self.parse_string()?;
            self.expect(b':')?;
            match key.as_str() {
                "id" => node.id = self.parse_i64()?.max(0) as u32,
                "parent_id" => node.parent_id = self.parse_opt_u32()?,
                "label" => node.label = sanitize_single_line(&self.parse_string()?, MAX_LABEL_LEN),
                "note" => node.note = truncate_utf8(&self.parse_string()?, MAX_NOTE_LEN),
                "color_idx" => node.color_idx = (self.parse_i64()?.clamp(0, 255) as u8) % 6,
                "priority" => node.priority = Priority::from_str(&self.parse_string()?),
                "progress" => node.progress = self.parse_i64()?.clamp(0, 100) as u8,
                "collapsed" => node.collapsed = self.parse_bool()?,
                "children" => node.children = self.parse_u32_array()?,
                _ => self.skip_value()?,
            }
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(String::from("JSON expected ',' or '}' in node object")),
            }
        }
        Ok(node)
    }
}

/// Parse lossless `.mind.json` project back into `LoadedMindProject`.
pub fn parse_mind_json(text: &str) -> Result<LoadedMindProject, String> {
    let mut cur = JsonCursor::new(text);
    cur.expect(b'{')?;

    let mut title = String::from("MindStudio Map");
    let mut layout = LayoutMode::Radial;
    let mut theme = ThemeId::MidnightNeon;
    let mut root_id = 1u32;
    let mut next_id = 2u32;
    let mut selected_id = 1u32;
    let mut pan_x = 0i32;
    let mut pan_y = 0i32;
    let mut zoom_pct = 100i32;
    let mut nodes: Vec<MindNode> = Vec::new();

    if cur.peek() != Some(b'}') {
        loop {
            let key = cur.parse_string()?;
            cur.expect(b':')?;
            match key.as_str() {
                "title" => title = sanitize_single_line(&cur.parse_string()?, MAX_LABEL_LEN),
                "layout" => layout = LayoutMode::from_str(&cur.parse_string()?),
                "theme" => theme = ThemeId::from_str(&cur.parse_string()?),
                "root_id" => root_id = cur.parse_i64()?.max(1) as u32,
                "next_id" => next_id = cur.parse_i64()?.max(2) as u32,
                "selected_id" => selected_id = cur.parse_i64()?.max(1) as u32,
                "pan_x" => pan_x = cur.parse_i64()?.clamp(-10_000, 10_000) as i32,
                "pan_y" => pan_y = cur.parse_i64()?.clamp(-10_000, 10_000) as i32,
                "zoom_pct" => zoom_pct = cur.parse_i64()?.clamp(40, 200) as i32,
                "nodes" => {
                    cur.expect(b'[')?;
                    if cur.peek() == Some(b']') {
                        cur.pos += 1;
                    } else {
                        loop {
                            let n = cur.parse_node_obj()?;
                            if nodes.len() < MAX_NODES_LIMIT {
                                nodes.push(n);
                            }
                            match cur.peek() {
                                Some(b',') => cur.pos += 1,
                                Some(b']') => {
                                    cur.pos += 1;
                                    break;
                                }
                                _ => return Err(String::from("JSON expected ',' or ']' in nodes")),
                            }
                        }
                    }
                }
                _ => cur.skip_value()?,
            }
            match cur.peek() {
                Some(b',') => cur.pos += 1,
                Some(b'}') => break,
                _ => return Err(String::from("JSON expected ',' or '}' at root")),
            }
        }
    }

    if nodes.is_empty() {
        return Err(String::from(".mind.json contains no nodes"));
    }
    if !nodes.iter().any(|n| n.id == root_id) {
        root_id = nodes[0].id;
    }
    let max_id = nodes.iter().map(|n| n.id).max().unwrap_or(1);
    if next_id <= max_id {
        next_id = max_id.saturating_add(1);
    }
    if !nodes.iter().any(|n| n.id == selected_id) {
        selected_id = root_id;
    }

    Ok(LoadedMindProject {
        map: MindMap {
            title,
            layout,
            theme,
            root_id,
            next_id,
            nodes,
        },
        selected_id,
        pan_x,
        pan_y,
        zoom_pct,
    })
}
