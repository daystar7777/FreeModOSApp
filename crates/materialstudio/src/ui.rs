//! Dark-glass `uitk` studio renderer for MaterialStudio Pro.
//!
//! Renders the 2-row toolbar & preset bar, left Generator/Filter palette, interactive
//! draggable Node Graph canvas with colored pins & cubic Bezier wires, bottom Selected Node
//! Parameter Inspector, right 3D lit PBR Sphere + seamless 2D channel map preview, and status bar.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::RgbaImage;
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::engine::{AppState, FocusArea, Hit, Layout};
use crate::graph::{NodeCategory, NodeKind, ParamField, PinType, NODE_W};

struct Palette {
    panel: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    accent_bg: Color,
    selection: Color,
    emerald: Color,
    amber: Color,
    violet: Color,
}

fn palette() -> Palette {
    Palette {
        panel: theme::WIN_SURFACE,
        raised: theme::BTN_BG,
        inset: theme::INPUT_BG,
        line: theme::BTN_BORDER,
        text: theme::TEXT_PRIMARY,
        muted: theme::TEXT_MUTED,
        accent: theme::ACCENT,
        accent_bg: Color::rgb(26, 78, 138),
        selection: theme::SELECTION_BG,
        emerald: theme::SUCCESS,
        amber: theme::AMBER,
        violet: theme::VIOLET,
    }
}

fn pin_color(pt: PinType, pal: &Palette) -> Color {
    match pt {
        PinType::Scalar => pal.amber,
        PinType::Color => pal.emerald,
        PinType::Normal => pal.violet,
    }
}

fn category_header_color(cat: NodeCategory) -> (Color, Color) {
    match cat {
        NodeCategory::Generator => (Color::rgb(18, 66, 56), Color::rgb(52, 211, 153)),
        NodeCategory::Filter => (Color::rgb(24, 54, 92), Color::rgb(56, 189, 248)),
        NodeCategory::Output => (Color::rgb(62, 34, 96), Color::rgb(192, 132, 252)),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars || max_chars < 3 {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars().take(max_chars - 2) {
        out.push(ch);
    }
    out.push_str("..");
    out
}

fn truncate_to_width(s: &str, weight: Weight, px: u16, max_w: i32, max_chars: usize) -> String {
    if s.chars().count() <= max_chars && fonts::text_width(weight, px, s) <= max_w {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars().take(max_chars.saturating_sub(2)) {
        out.push(ch);
        let mut probe = out.clone();
        probe.push_str("..");
        if fonts::text_width(weight, px, &probe) > max_w {
            out.pop();
            break;
        }
    }
    out.push_str("..");
    out
}

fn draw_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    primary: bool,
    enabled: bool,
    pal: &Palette,
) {
    let (bg, border, fg) = if !enabled {
        (pal.inset, Color::rgb(38, 48, 66), Color::rgb(92, 108, 130))
    } else if primary {
        (
            if hovered { Color::rgb(38, 108, 186) } else { pal.accent_bg },
            pal.accent,
            Color::rgb(246, 250, 255),
        )
    } else if active {
        (pal.selection, pal.accent, pal.text)
    } else if hovered {
        (Color::rgb(44, 60, 86), pal.accent, pal.text)
    } else {
        (pal.raised, pal.line, pal.text)
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);
    let tw = fonts::text_width(Weight::Bold, 11, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, label, fg, rect);
}

fn blit_image(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect, clip: Rect) {
    let area = dst.intersect(clip).intersect(surf.bounds());
    if area.is_empty() || dst.width() <= 0 || dst.height() <= 0 || img.width == 0 || img.height == 0 {
        return;
    }
    let dw = dst.width() as usize;
    let dh = dst.height() as usize;
    let sw = img.width as usize;
    let sh = img.height as usize;

    for y in area.top..area.bottom {
        let sy = (((y - dst.top) as usize) * sh / dh).min(sh - 1);
        let srow = sy * sw;
        for x in area.left..area.right {
            let sx = (((x - dst.left) as usize) * sw / dw).min(sw - 1);
            let (r, g, b, _) = RgbaImage::unpack(img.pixels[srow + sx]);
            surf.put_rgb(x, y, Color::rgb(r, g, b));
        }
    }
}

/// Crisp integer thick line segment rasterizer clipped to `clip`.
fn draw_thick_line(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    loop {
        if x0 >= clip.left && x0 + 1 < clip.right && y0 >= clip.top && y0 + 1 < clip.bottom {
            surf.put_rgb(x0, y0, color);
            surf.put_rgb(x0 + 1, y0, color);
            surf.put_rgb(x0, y0 + 1, color);
        } else if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, color);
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
    }
}

/// Smooth horizontal-tangent cubic Bezier wire between two pins (pure integer fixed-point).
fn draw_bezier_wire(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    let span = ((x1 - x0).abs() / 2).clamp(24, 84) as i64;
    let p0x = x0 as i64;
    let p0y = y0 as i64;
    let p1x = p0x + span;
    let p1y = p0y;
    let p2x = (x1 as i64) - span;
    let p2y = y1 as i64;
    let p3x = x1 as i64;
    let p3y = y1 as i64;

    const STEPS: i64 = 20;
    const DENOM: i64 = STEPS * STEPS * STEPS; // 8000
    let mut lx = x0;
    let mut ly = y0;
    for s in 1..=STEPS {
        let u = STEPS - s;
        let b0 = u * u * u;
        let b1 = 3 * u * u * s;
        let b2 = 3 * u * s * s;
        let b3 = s * s * s;
        let bx = ((b0 * p0x + b1 * p1x + b2 * p2x + b3 * p3x + DENOM / 2) / DENOM) as i32;
        let by = ((b0 * p0y + b1 * p1y + b2 * p2y + b3 * p3y + DENOM / 2) / DENOM) as i32;
        draw_thick_line(surf, lx, ly, bx, by, color, clip);
        lx = bx;
        ly = by;
    }
}

fn node_subtitle(kind: NodeKind, p: &crate::graph::NodeParams) -> String {
    match kind {
        NodeKind::PerlinFbm | NodeKind::WoodGrain | NodeKind::MarbleVeins => {
            format!("sc:{} oct:{} s:{}", p.scale, p.octaves, p.seed)
        }
        NodeKind::Voronoi | NodeKind::CheckerTiles | NodeKind::Gradient => {
            format!("{} sc:{}", truncate_chars(kind.mode_label(p.mode), 7), p.scale)
        }
        NodeKind::BrickWall => format!("sc:{} gap:{}", p.scale, p.roughness),
        NodeKind::Blend => format!("{} {}%", kind.mode_label(p.mode), p.contrast),
        NodeKind::Levels => format!("c:{} mid:{}", p.contrast, p.roughness),
        NodeKind::BoxBlur => format!("radius: {}", p.scale.clamp(1, 6)),
        NodeKind::Invert => format!("bias: {}", p.roughness),
        NodeKind::ColorRamp => format!("#{:06X}", p.color_b),
        NodeKind::HeightToNormal => format!("str: {}.{}", p.normal_strength / 10, p.normal_strength % 10),
        NodeKind::PbrOutput => format!("R:{}% M:{}%", p.roughness, p.metallic),
    }
}

fn param_short_label(field: ParamField) -> &'static str {
    match field {
        ParamField::Scale => "Scale",
        ParamField::Octaves => "Octaves",
        ParamField::Seed => "Seed",
        ParamField::Contrast => "Contrast",
        ParamField::Roughness => "Roughness",
        ParamField::Metallic => "Metallic",
        ParamField::NormalStrength => "NormalStr",
    }
}

pub fn draw_app(
    client: &mut GuiClient,
    win: &mut ShmWindow,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
) {
    let pal = palette();
    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "MaterialStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Action Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_save, "Save .mgraph", false, hovered == Some(Hit::SaveGraph), false, true, &pal);
    draw_button(&mut surf, font, l.btn_load, "Load .mgraph", false, hovered == Some(Hit::LoadGraph), false, true, &pal);
    draw_button(&mut surf, font, l.btn_export, "Export PBR PNG", false, hovered == Some(Hit::ExportPbrPack), true, true, &pal);
    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, state.history.undo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, state.history.redo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_layout, "Auto Lay", false, hovered == Some(Hit::AutoLayout), false, true, &pal);
    let res_lbl = format!("{}px", state.graph.map_size);
    draw_button(&mut surf, font, l.btn_res, &res_lbl, state.graph.map_size == 256, hovered == Some(Hit::ToggleRes), false, true, &pal);

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 565, 43, "File:", pal.muted, l.toolbar);
    surf.fill_rounded_rect(l.filename_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.filename_box,
        4,
        if state.focus == FocusArea::Filename { pal.accent } else { pal.line },
    );
    let fn_disp = if state.focus == FocusArea::Filename {
        format!("{}|", truncate_chars(&state.filename, 16))
    } else {
        truncate_chars(&state.filename, 18)
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        11,
        l.filename_box.left + 6,
        l.filename_box.top + 4,
        &fn_disp,
        pal.text,
        l.filename_box,
    );

    surf.fill_rounded_rect(l.info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_pill, 4, pal.line);
    let info = format!(
        "{}N {}W | {}px",
        state.graph.nodes.len(),
        state.graph.edges.len(),
        state.graph.map_size
    );
    let iw = fonts::text_width(Weight::Bold, 11, &info);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        l.info_pill.left + ((l.info_pill.width() - iw) / 2).max(4),
        l.info_pill.top + 4,
        &info,
        pal.accent,
        l.info_pill,
    );

    // ------------------------------------------------------------------------
    // Row 2: Material Graph Presets Strip
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.preset_bar, 6, pal.panel);
    surf.draw_rounded_outline(l.preset_bar, 6, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 76, "Presets:", pal.muted, l.preset_bar);

    for &(preset, rect) in &l.preset_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            preset.short_label(),
            state.active_preset == Some(preset),
            hovered == Some(Hit::Preset(preset)),
            false,
            true,
            &pal,
        );
    }
    let can_del = state
        .graph
        .selected()
        .map(|n| n.kind != NodeKind::PbrOutput)
        .unwrap_or(false);
    draw_button(&mut surf, font, l.btn_del_node, "Del Node", false, hovered == Some(Hit::DeleteNode), false, can_del, &pal);
    draw_button(&mut surf, font, l.btn_clear_wires, "Clear Wires", false, hovered == Some(Hit::ClearWires), false, true, &pal);

    // ------------------------------------------------------------------------
    // Left Column: Add Generators & Filters Palette
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.palette_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.palette_panel, 6, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 106, "GENERATORS", pal.emerald, l.palette_panel);
    for &(kind, rect) in &l.gen_btns {
        let lbl = format!("+ {}", kind.short_label());
        draw_button(&mut surf, font, rect, &lbl, false, hovered == Some(Hit::AddGenerator(kind)), false, true, &pal);
    }

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 310, "FILTERS", pal.accent, l.palette_panel);
    for &(kind, rect) in &l.filter_btns {
        let lbl = format!("+ {}", kind.short_label());
        draw_button(&mut surf, font, rect, &lbl, false, hovered == Some(Hit::AddFilter(kind)), false, true, &pal);
    }

    draw_button(&mut surf, font, l.btn_wire_out, "Wire -> PBR", false, hovered == Some(Hit::WireToOutput), false, true, &pal);
    draw_button(&mut surf, font, l.btn_next_node, "Next Node", false, hovered == Some(Hit::SelectNextNode), false, true, &pal);

    // ------------------------------------------------------------------------
    // Center Top: Interactive Visual Node Graph Canvas
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.graph_canvas, 6, Color::rgb(11, 15, 25));

    // Subtle procedural dot grid
    let dot_col = Color::rgb(32, 42, 62);
    let mut gy = l.graph_canvas.top + 16;
    while gy < l.graph_canvas.bottom - 4 {
        let mut gx = l.graph_canvas.left + 16;
        while gx < l.graph_canvas.right - 4 {
            surf.put_rgb(gx, gy, dot_col);
            gx += 20;
        }
        gy += 20;
    }

    // Draw connected Bezier wires
    let ox = l.graph_canvas.left;
    let oy = l.graph_canvas.top;
    for e in &state.graph.edges {
        let (Some(src), Some(dst)) = (
            state.graph.find_node(e.from_node),
            state.graph.find_node(e.to_node),
        ) else {
            continue;
        };
        let (sx, sy) = src.output_pin_pos();
        let (dx, dy) = dst.input_pin_pos(e.to_pin as usize);
        let ptype = src
            .kind
            .output_pin()
            .map(|(_, t)| t)
            .unwrap_or(PinType::Scalar);
        let base_col = pin_color(ptype, &pal);
        let is_sel = e.from_node == state.graph.selected_node || e.to_node == state.graph.selected_node;
        let wire_col = if is_sel {
            Color::rgb(
                base_col.r.saturating_add(36),
                base_col.g.saturating_add(36),
                base_col.b.saturating_add(36),
            )
        } else {
            Color::rgb(base_col.r / 2 + 40, base_col.g / 2 + 40, base_col.b / 2 + 40)
        };
        draw_bezier_wire(&mut surf, ox + sx, oy + sy, ox + dx, oy + dy, wire_col, l.graph_canvas);
    }

    // Active drag-to-wire preview Bezier
    if let (Some(from_id), Some((cx, cy))) = (state.pending_wire_from, state.drag_wire_cursor) {
        if let Some(src) = state.graph.find_node(from_id) {
            let (sx, sy) = src.output_pin_pos();
            draw_bezier_wire(&mut surf, ox + sx, oy + sy, cx, cy, Color::rgb(255, 255, 255), l.graph_canvas);
        }
    }

    // Draw node cards
    for n in &state.graph.nodes {
        let h = n.kind.height();
        let card = Rect::from_xywh(ox + n.x, oy + n.y, NODE_W, h);
        let vis = card.intersect(l.graph_canvas);
        if vis.is_empty() {
            continue;
        }
        let is_sel = n.id == state.graph.selected_node;
        let is_hov = hovered == Some(Hit::NodeBody(n.id));
        let (hdr_bg, hdr_fg) = category_header_color(n.kind.category());

        surf.fill_rounded_rect(card, 5, Color::rgb(20, 27, 42));
        let hdr = Rect::from_xywh(card.left + 1, card.top + 1, NODE_W - 2, 17);
        surf.fill_rounded_rect(hdr, 4, hdr_bg);

        let title = truncate_chars(&n.name, 12);
        fonts::draw_text(&mut surf, font, Weight::Bold, 10, hdr.left + 5, hdr.top + 1, &title, hdr_fg, hdr);

        // Node body content
        if n.kind == NodeKind::PbrOutput {
            let pin_names = ["Alb", "Rgh", "Met", "Nrm", "Hgt"];
            for (pi, &pname) in pin_names.iter().enumerate() {
                let (_, py) = n.input_pin_pos(pi);
                fonts::draw_text(
                    &mut surf,
                    font,
                    Weight::Regular,
                    9,
                    card.left + 9,
                    oy + py - 8,
                    pname,
                    pal.muted,
                    card,
                );
            }
            let r_txt = format!("R:{}%", n.params.roughness);
            let m_txt = format!("M:{}%", n.params.metallic);
            fonts::draw_text(&mut surf, font, Weight::Bold, 10, card.left + 44, card.top + 40, &r_txt, pal.text, card);
            fonts::draw_text(&mut surf, font, Weight::Bold, 10, card.left + 44, card.top + 58, &m_txt, pal.text, card);
        } else {
            let sub = node_subtitle(n.kind, &n.params);
            fonts::draw_text(&mut surf, font, Weight::Regular, 10, card.left + 8, card.top + 24, &sub, pal.text, card);
            if n.kind == NodeKind::ColorRamp {
                // Draw 3 tiny color stops right inside the ColorRamp node card!
                let cols = [n.params.color_a, n.params.color_b, n.params.color_c];
                for (ci, &c) in cols.iter().enumerate() {
                    let sr = Rect::from_xywh(card.left + 8 + (ci as i32) * 28, card.top + 39, 24, 8);
                    surf.fill_rect(sr, Color::from_xrgb_u32(c));
                }
            }
        }

        let border = if is_sel {
            pal.accent
        } else if is_hov {
            Color::rgb(110, 150, 210)
        } else {
            Color::rgb(52, 68, 96)
        };
        surf.draw_rounded_outline(card, 5, border);
        if is_sel {
            let outer = Rect::new(card.left - 1, card.top - 1, card.right + 1, card.bottom + 1);
            surf.draw_rounded_outline(outer, 6, pal.accent);
        }

        // Input pins (left edge)
        for (pi, &(_, pt)) in n.kind.input_pins().iter().enumerate() {
            let (px, py) = n.input_pin_pos(pi);
            let col = pin_color(pt, &pal);
            let is_pin_hov = hovered == Some(Hit::NodeInputPin(n.id, pi as u8));
            surf.fill_circle(ox + px, oy + py, if is_pin_hov { 5 } else { 4 }, col, l.graph_canvas);
        }
        // Output pin (right edge)
        if let Some((_, pt)) = n.kind.output_pin() {
            let (px, py) = n.output_pin_pos();
            let col = pin_color(pt, &pal);
            let is_pin_hov = hovered == Some(Hit::NodeOutputPin(n.id))
                || state.pending_wire_from == Some(n.id);
            surf.fill_circle(ox + px, oy + py, if is_pin_hov { 6 } else { 4 }, col, l.graph_canvas);
        }
    }

    // Floating hint badge in reserved bottom-right margin of graph canvas (zero node overlap!)
    {
        let hint = if state.pending_wire_from.is_some() {
            "Wiring: release on Input Pin"
        } else {
            "Drag nodes | Drag pins to wire"
        };
        let hw = fonts::text_width(Weight::Regular, 10, hint);
        let pill = Rect::from_xywh(
            l.graph_canvas.right - hw - 14,
            l.graph_canvas.bottom - 22,
            hw + 10,
            18,
        );
        surf.fill_rounded_rect_alpha(pill, 4, Color::rgb(12, 18, 30), 210);
        fonts::draw_text(&mut surf, font, Weight::Regular, 10, pill.left + 5, pill.top + 1, hint, pal.muted, pill);
    }

    surf.draw_rounded_outline(
        l.graph_canvas,
        6,
        if state.focus == FocusArea::Graph { pal.accent } else { pal.line },
    );

    // ------------------------------------------------------------------------
    // Center Bottom: Selected Node Parameter Inspector
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.inspector_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.inspector_panel, 6, pal.line);

    if let Some(sel) = state.graph.selected() {
        let hdr_txt = format!("NODE #{}: {} ({})", sel.id, sel.name, sel.kind.label());
        let hdr_fit = truncate_to_width(&hdr_txt, Weight::Bold, 11, l.sel_node_label.width(), 42);
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            11,
            l.sel_node_label.left,
            l.sel_node_label.top + 3,
            &hdr_fit,
            pal.accent,
            l.sel_node_label,
        );
        let mode_lbl = format!("Mode: {}", truncate_chars(sel.kind.mode_label(sel.params.mode), 8));
        draw_button(&mut surf, font, l.btn_mode, &mode_lbl, false, hovered == Some(Hit::CycleMode), false, sel.kind.mode_count() > 1, &pal);
        draw_button(&mut surf, font, l.btn_palette, "Cycle Palette", false, hovered == Some(Hit::CyclePalette), false, true, &pal);

        for &(field, row, minus_r, plus_r) in &l.param_rows {
            surf.fill_rounded_rect(row, 4, pal.inset);
            surf.draw_rounded_outline(row, 4, Color::rgb(42, 54, 76));
            fonts::draw_text(&mut surf, font, Weight::Bold, 11, row.left + 7, row.top + 4, param_short_label(field), pal.muted, row);
            let val_s = format!("{}", sel.params.get(field));
            fonts::draw_text(&mut surf, font, Weight::Bold, 11, row.left + 96, row.top + 4, &val_s, pal.text, row);
            draw_button(&mut surf, font, minus_r, "-", false, hovered == Some(Hit::ParamDec(field)), false, true, &pal);
            draw_button(&mut surf, font, plus_r, "+", false, hovered == Some(Hit::ParamInc(field)), false, true, &pal);
        }
    }

    // 3D Light Yaw control row
    surf.fill_rounded_rect(l.light_row, 4, pal.inset);
    surf.draw_rounded_outline(l.light_row, 4, Color::rgb(42, 54, 76));
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, l.light_row.left + 7, l.light_row.top + 4, "Light Yaw", pal.muted, l.light_row);
    let yaw_s = format!("{} deg", state.light_yaw_deg);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, l.light_row.left + 90, l.light_row.top + 4, &yaw_s, pal.amber, l.light_row);
    draw_button(&mut surf, font, l.btn_light_dec, "-", false, hovered == Some(Hit::LightYawDec), false, true, &pal);
    draw_button(&mut surf, font, l.btn_light_inc, "+", false, hovered == Some(Hit::LightYawInc), false, true, &pal);

    // ------------------------------------------------------------------------
    // Right Column: Live 3D PBR Sphere + Seamless 2D Channel Map Preview
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.preview_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.preview_panel, 6, pal.line);

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 634, 108, "3D PBR SPHERE", pal.accent, l.preview_panel);
    fonts::draw_text(&mut surf, font, Weight::Regular, 10, 772, 109, "Drag to light", pal.muted, l.preview_panel);

    surf.fill_rounded_rect(l.sphere_box, 5, Color::rgb(10, 14, 24));
    blit_image(&mut surf, &state.sphere_preview, l.sphere_rect, l.sphere_box);
    surf.draw_rounded_outline(l.sphere_box, 5, pal.line);

    // 5 PBR Channel Selector Buttons
    for &(ch, rect) in &l.channel_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            ch.short_label(),
            state.preview_channel == ch,
            hovered == Some(Hit::Channel(ch)),
            false,
            true,
            &pal,
        );
    }

    draw_button(
        &mut surf,
        font,
        l.btn_tile_2x2,
        if state.tile_2x2 { "[x] 2x2 Tile Check" } else { "[ ] 2x2 Tile Check" },
        state.tile_2x2,
        hovered == Some(Hit::ToggleTile2x2),
        false,
        true,
        &pal,
    );

    surf.fill_rounded_rect(l.map_info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.map_info_pill, 4, pal.line);
    let m_info = format!("{} {}px", state.preview_channel.short_label(), state.maps.size);
    let mw = fonts::text_width(Weight::Bold, 10, &m_info);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        10,
        l.map_info_pill.left + ((l.map_info_pill.width() - mw) / 2).max(4),
        l.map_info_pill.top + 3,
        &m_info,
        pal.emerald,
        l.map_info_pill,
    );

    surf.fill_rounded_rect(l.map2d_box, 5, Color::rgb(10, 14, 24));
    blit_image(&mut surf, &state.map2d_preview, l.map2d_rect, l.map2d_box);
    surf.draw_rect_outline(l.map2d_rect, Color::rgb(72, 96, 132), 1);
    // Subtle corner seam ticks when 2x2 Tile Check is active so seamless joins are easy to verify
    if state.tile_2x2 {
        let mid_x = l.map2d_rect.left + l.map2d_rect.width() / 2;
        let mid_y = l.map2d_rect.top + l.map2d_rect.height() / 2;
        let tick = pal.accent;
        surf.fill_rect(Rect::from_xywh(mid_x, l.map2d_rect.top, 1, 6), tick);
        surf.fill_rect(Rect::from_xywh(mid_x, l.map2d_rect.bottom - 6, 1, 6), tick);
        surf.fill_rect(Rect::from_xywh(l.map2d_rect.left, mid_y, 6, 1), tick);
        surf.fill_rect(Rect::from_xywh(l.map2d_rect.right - 6, mid_y, 6, 1), tick);
    }
    surf.draw_rounded_outline(l.map2d_box, 5, pal.line);

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "1-6:Presets  T:2x2  Tab:Next  ^Z/^Y  ^S:Save  ^E:PNGs";
    let hw = fonts::text_width(Weight::Regular, 11, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let st_line = format!("{}  (Undo:{})", state.status, state.history.undo_len());
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}
