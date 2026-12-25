//! Zero-float dark-glass `uitk` studio renderer for PhotoStudio Pro.
//!
//! Renders the 2-row studio toolbar + filter strip, left tool/brush/color palette,
//! dark checkerboard multi-layer canvas with live marquee & RGB histogram overlay,
//! right Layers / Adjust & Files inspector sidebar, and status bar.

#![cfg(target_os = "none")]

use alloc::format;
use alloc::string::String;

use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::RgbaImage;
use uitk::{fonts, fonts::Weight, theme, widgets, GuiClient, ShmWindow};

use crate::canvas::{unpack_argb, FilterKind};
use crate::engine::{
    AdjField, AppState, FocusArea, Hit, InspectorTab, Layout, FILES_VISIBLE, LAYERS_VISIBLE,
    SWATCH_COLORS,
};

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
        (pal.inset, Color::rgb(40, 52, 70), Color::rgb(92, 108, 130))
    } else if primary {
        (
            if hovered { Color::rgb(38, 104, 178) } else { pal.accent_bg },
            pal.accent,
            Color::rgb(245, 250, 255),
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

fn draw_checkerboard(surf: &mut SurfaceMut<'_>, rect: Rect) {
    let c0 = Color::rgb(24, 30, 42);
    let c1 = Color::rgb(34, 42, 58);
    let cell = 10;
    let mut y = rect.top;
    let mut row = 0;
    while y < rect.bottom {
        let mut x = rect.left;
        let mut col = 0;
        while x < rect.right {
            let r = Rect::new(x, y, (x + cell).min(rect.right), (y + cell).min(rect.bottom));
            surf.fill_rect(r, if (row + col) & 1 == 0 { c0 } else { c1 });
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}

fn blit_composite(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect, clip: Rect) {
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
            let (r, g, b, a) = unpack_argb(img.pixels[srow + sx]);
            if a == 255 {
                surf.put_rgb(x, y, Color::rgb(r, g, b));
            } else if a > 0 {
                surf.blend_pixel(x, y, Color::rgb(r, g, b), a);
            }
        }
    }
}

fn draw_dashed_rect(surf: &mut SurfaceMut<'_>, rect: Rect, clip: Rect, c0: Color, c1: Color) {
    let r = rect.intersect(clip);
    if r.is_empty() {
        return;
    }
    for x in r.left..r.right {
        let col = if ((x - rect.left) / 4) & 1 == 0 { c0 } else { c1 };
        if rect.top >= clip.top && rect.top < clip.bottom {
            surf.put_rgb(x, rect.top, col);
        }
        if rect.bottom - 1 >= clip.top && rect.bottom - 1 < clip.bottom {
            surf.put_rgb(x, rect.bottom - 1, col);
        }
    }
    for y in r.top..r.bottom {
        let col = if ((y - rect.top) / 4) & 1 == 0 { c0 } else { c1 };
        if rect.left >= clip.left && rect.left < clip.right {
            surf.put_rgb(rect.left, y, col);
        }
        if rect.right - 1 >= clip.left && rect.right - 1 < clip.right {
            surf.put_rgb(rect.right - 1, y, col);
        }
    }
}

fn draw_histogram_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    rect: Rect,
) {
    surf.fill_rounded_rect_alpha(rect, 5, Color::rgb(10, 14, 24), 215);
    surf.draw_rounded_outline(rect, 5, Color::rgb(62, 84, 118));

    let chart_h = 26;
    let base_y = rect.bottom - 4;
    let x0 = rect.left + 8;
    let max_b = state.histogram.max_bin.max(1) as i32;
    for i in 0..32 {
        let bx = x0 + (i as i32) * 3;
        let hr = ((state.histogram.r_bins[i] as i32 * chart_h) / max_b).min(chart_h);
        let hg = ((state.histogram.g_bins[i] as i32 * chart_h) / max_b).min(chart_h);
        let hb = ((state.histogram.b_bins[i] as i32 * chart_h) / max_b).min(chart_h);
        if hr > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, base_y - hr, bx + 2, base_y),
                Color::rgb(248, 113, 113),
                170,
            );
        }
        if hg > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, base_y - hg, bx + 2, base_y),
                Color::rgb(52, 211, 153),
                170,
            );
        }
        if hb > 0 {
            surf.fill_rect_alpha(
                Rect::new(bx, base_y - hb, bx + 2, base_y),
                Color::rgb(56, 189, 248),
                170,
            );
        }
    }
    let lbl = format!(
        "RGB {}/{}/{}",
        state.histogram.mean_r, state.histogram.mean_g, state.histogram.mean_b
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        10,
        rect.left + 6,
        rect.top + 1,
        &lbl,
        Color::rgb(176, 196, 222),
        rect,
    );
}

fn filter_short_label(kind: FilterKind) -> &'static str {
    match kind {
        FilterKind::GaussianBlur3 => "Blur",
        FilterKind::GaussianBlur5 => "Blur5",
        FilterKind::Sharpen => "Sharpen",
        FilterKind::Emboss => "Emboss",
        FilterKind::EdgeDetect => "Edges",
        FilterKind::AutoLevels => "AutoLvl",
        FilterKind::Grayscale => "Gray",
        FilterKind::Sepia => "Sepia",
        FilterKind::Invert => "Invert",
        FilterKind::FlipH => "FlipH",
        FilterKind::FlipV => "FlipV",
        FilterKind::Rotate90Cw => "Rot90",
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
    let zoom = state.effective_zoom_pct(l.canvas);

    let mut surf = client.surface_mut(win);
    widgets::draw_window_frame(&mut surf, font, "PhotoStudio Pro", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Main Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_new, "New", false, hovered == Some(Hit::NewDoc), false, true, &pal);
    draw_button(&mut surf, font, l.btn_open, "Open", false, hovered == Some(Hit::OpenHome), false, true, &pal);
    draw_button(&mut surf, font, l.btn_save_psd, "Save PSD", false, hovered == Some(Hit::SavePsd), true, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_png, "Exp PNG", false, hovered == Some(Hit::ExportPng), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_pdf, "Exp PDF", false, hovered == Some(Hit::ExportPdf), false, true, &pal);

    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, state.doc.undo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, state.doc.redo_len() > 0, &pal);

    draw_button(&mut surf, font, l.btn_zoom_out, "Zoom-", false, hovered == Some(Hit::ZoomOut), false, zoom > 25, &pal);
    draw_button(&mut surf, font, l.btn_zoom_fit, "Fit", state.zoom_fit, hovered == Some(Hit::ZoomFit), false, true, &pal);
    draw_button(&mut surf, font, l.btn_zoom_in, "Zoom+", false, hovered == Some(Hit::ZoomIn), false, zoom < 400, &pal);

    draw_button(&mut surf, font, l.btn_crop, "Crop", false, hovered == Some(Hit::CropSel), false, state.doc.selection.is_some(), &pal);
    draw_button(&mut surf, font, l.btn_clear_sel, "ClrSel", false, hovered == Some(Hit::ClearSel), false, state.doc.selection.is_some(), &pal);

    surf.fill_rounded_rect(l.info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_pill, 4, pal.line);
    let info = format!("{}x{} | {}% | {}L", state.doc.width, state.doc.height, zoom, state.doc.layers.len());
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
    // Row 2: Filter Quick Strip
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.filter_bar, 6, pal.panel);
    surf.draw_rounded_outline(l.filter_bar, 6, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 78, "Filters:", pal.muted, l.filter_bar);
    for &(kind, rect) in &l.filter_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            filter_short_label(kind),
            false,
            hovered == Some(Hit::Filter(kind)),
            false,
            true,
            &pal,
        );
    }
    draw_button(&mut surf, font, l.btn_flatten, "Flatten", false, hovered == Some(Hit::Flatten), false, state.doc.layers.len() > 1, &pal);
    draw_button(&mut surf, font, l.btn_demo, "Demo", false, hovered == Some(Hit::ResetDemo), false, true, &pal);

    // ------------------------------------------------------------------------
    // Left Tool Palette
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.tool_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.tool_panel, 6, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 108, "TOOLS", pal.accent, l.tool_panel);

    for &(tool, rect) in &l.tool_btns {
        draw_button(
            &mut surf,
            font,
            rect,
            tool.short_label(),
            state.tool == tool,
            hovered == Some(Hit::Tool(tool)),
            false,
            true,
            &pal,
        );
    }
    draw_button(
        &mut surf,
        font,
        l.btn_shape_fill,
        if state.shape_filled { "Filled" } else { "Outln" },
        state.shape_filled,
        hovered == Some(Hit::ShapeFillToggle),
        false,
        true,
        &pal,
    );

    // Brush size & hardness
    let bsz_lbl = format!("Size: {}px", state.brush_size);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 281, &bsz_lbl, pal.text, l.tool_panel);
    draw_button(&mut surf, font, l.btn_brush_minus, "-", false, hovered == Some(Hit::BrushMinus), false, state.brush_size > 1, &pal);
    draw_button(&mut surf, font, l.btn_brush_plus, "+", false, hovered == Some(Hit::BrushPlus), false, state.brush_size < 32, &pal);
    // Live brush radius preview dot
    let dot_r = (state.brush_size as i32 / 2).clamp(2, 10);
    let (fr, fg, fb, _) = unpack_argb(state.fg_color);
    surf.fill_circle(106, 311, dot_r, Color::rgb(fr, fg, fb), l.tool_panel);

    draw_button(
        &mut surf,
        font,
        l.btn_hardness,
        if state.brush_hard { "Tip: Hard" } else { "Tip: Soft" },
        state.brush_hard,
        hovered == Some(Hit::HardnessToggle),
        false,
        true,
        &pal,
    );

    // FG / BG color wells + Swap
    let (br, bg, bb, _) = unpack_argb(state.bg_color);
    let bg_well = Rect::from_xywh(34, 372, 24, 22);
    let fg_well = Rect::from_xywh(16, 360, 26, 24);
    surf.fill_rounded_rect(bg_well, 3, Color::rgb(br, bg, bb));
    surf.draw_rounded_outline(bg_well, 3, pal.line);
    surf.fill_rounded_rect(fg_well, 3, Color::rgb(fr, fg, fb));
    surf.draw_rounded_outline(fg_well, 3, Color::rgb(255, 255, 255));
    draw_button(&mut surf, font, l.btn_swap_colors, "Swap X", false, hovered == Some(Hit::SwapColors), false, true, &pal);

    // 12 Swatches
    for (i, &sw_rect) in l.swatches.iter().enumerate() {
        let (r, g, b, _) = unpack_argb(SWATCH_COLORS[i]);
        surf.fill_rounded_rect(sw_rect, 4, Color::rgb(r, g, b));
        let is_sel = SWATCH_COLORS[i] == state.fg_color || hovered == Some(Hit::Swatch(i));
        surf.draw_rounded_outline(
            sw_rect,
            4,
            if is_sel { Color::rgb(255, 255, 255) } else { Color::rgb(46, 58, 80) },
        );
    }

    let hex_str = format!("#{:02X}{:02X}{:02X}", fr, fg, fb);
    let fg_pill = Rect::from_xywh(14, 524, 105, 24);
    surf.fill_rounded_rect(fg_pill, 4, pal.inset);
    surf.draw_rounded_outline(fg_pill, 4, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 28, 528, &hex_str, pal.text, fg_pill);

    // ------------------------------------------------------------------------
    // Center Canvas Viewport
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.canvas, 6, Color::rgb(12, 16, 26));
    let img_rect = state.image_display_rect(l.canvas);
    let vis_img = img_rect.intersect(l.canvas);
    if !vis_img.is_empty() {
        draw_checkerboard(&mut surf, vis_img);
        blit_composite(&mut surf, &state.composite, img_rect, l.canvas);
        surf.draw_rect_outline(vis_img, Color::rgb(82, 104, 142), 1);
    }

    // Active marquee selection overlay
    if let Some(sel) = state.doc.selection {
        let sx0 = img_rect.left + (sel.x as i32 * img_rect.width()) / state.doc.width.max(1) as i32;
        let sy0 = img_rect.top + (sel.y as i32 * img_rect.height()) / state.doc.height.max(1) as i32;
        let sx1 = img_rect.left + ((sel.x + sel.w) as i32 * img_rect.width()) / state.doc.width.max(1) as i32;
        let sy1 = img_rect.top + ((sel.y + sel.h) as i32 * img_rect.height()) / state.doc.height.max(1) as i32;
        draw_dashed_rect(
            &mut surf,
            Rect::new(sx0, sy0, sx1, sy1),
            l.canvas,
            Color::rgb(255, 255, 255),
            Color::rgb(20, 28, 44),
        );
    }

    // Live rubber-band shape / marquee preview during drag
    if let Some((_tool, cx0, cy0, cx1, cy1)) = state.shape_preview {
        let map_x = |cx: i32| img_rect.left + (cx * img_rect.width()) / state.doc.width.max(1) as i32;
        let map_y = |cy: i32| img_rect.top + (cy * img_rect.height()) / state.doc.height.max(1) as i32;
        let rx0 = map_x(cx0.min(cx1));
        let ry0 = map_y(cy0.min(cy1));
        let rx1 = map_x(cx0.max(cx1) + 1);
        let ry1 = map_y(cy0.max(cy1) + 1);
        draw_dashed_rect(&mut surf, Rect::new(rx0, ry0, rx1, ry1), l.canvas, pal.accent, Color::rgb(15, 23, 42));
    }

    // Top-left floating active layer badge
    {
        let active = state.doc.active();
        let mask_tag = if state.doc.editing_mask { " [MASK EDIT]" } else { "" };
        let badge = format!(
            "Layer: {} ({} {}%){}",
            truncate_chars(&active.name, 18),
            active.blend_mode.short_label(),
            active.opacity,
            mask_tag
        );
        let bw = fonts::text_width(Weight::Bold, 11, &badge);
        let pill = Rect::from_xywh(l.canvas.left + 8, l.canvas.top + 8, (bw + 16).min(360), 22);
        surf.fill_rounded_rect_alpha(pill, 4, Color::rgb(10, 14, 24), 210);
        surf.draw_rounded_outline(
            pill,
            4,
            if state.doc.editing_mask { pal.amber } else { Color::rgb(64, 88, 124) },
        );
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            11,
            pill.left + 8,
            pill.top + 3,
            &badge,
            if state.doc.editing_mask { pal.amber } else { pal.text },
            pill,
        );
    }

    // Bottom-left RGB histogram pill
    draw_histogram_pill(&mut surf, font, state, l.hist_pill);

    // Bottom-right cursor pixel coordinate & RGB readout
    if let Some((cx, cy, px)) = state.cursor_canvas {
        let (r, g, b, _) = unpack_argb(px);
        let txt = format!("({},{}) #{:02X}{:02X}{:02X}", cx, cy, r, g, b);
        let tw = fonts::text_width(Weight::Bold, 11, &txt);
        let pill = Rect::from_xywh(l.canvas.right - tw - 22, l.canvas.bottom - 28, tw + 14, 20);
        surf.fill_rounded_rect_alpha(pill, 4, Color::rgb(10, 14, 24), 210);
        surf.draw_rounded_outline(pill, 4, Color::rgb(62, 84, 118));
        fonts::draw_text(&mut surf, font, Weight::Bold, 11, pill.left + 7, pill.top + 2, &txt, pal.text, pill);
    }

    surf.draw_rounded_outline(
        l.canvas,
        6,
        if state.focus == FocusArea::Canvas { pal.accent } else { pal.line },
    );

    // ------------------------------------------------------------------------
    // Right Inspector Sidebar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.sidebar, 6, pal.panel);
    surf.draw_rounded_outline(l.sidebar, 6, pal.line);

    draw_button(
        &mut surf,
        font,
        l.tab_layers,
        "Layers",
        state.inspector_tab == InspectorTab::Layers,
        hovered == Some(Hit::TabLayers),
        false,
        true,
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.tab_adjust,
        "Adjust & Files",
        state.inspector_tab == InspectorTab::AdjustFiles,
        hovered == Some(Hit::TabAdjustFiles),
        false,
        true,
        &pal,
    );

    match state.inspector_tab {
        InspectorTab::Layers => draw_layers_tab(&mut surf, font, state, l, hovered, &pal),
        InspectorTab::AdjustFiles => draw_adjust_files_tab(&mut surf, font, state, l, hovered, &pal),
    }

    // Persistent Filename bar at bottom of sidebar
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 660, 539, "File:", pal.muted, l.sidebar);
    surf.fill_rounded_rect(l.filename_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.filename_box,
        4,
        if state.focus == FocusArea::Filename { pal.accent } else { pal.line },
    );
    let disp_fn = if state.focus == FocusArea::Filename {
        format!("{}|", truncate_chars(&state.filename, 20))
    } else {
        truncate_chars(&state.filename, 22)
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        12,
        l.filename_box.left + 6,
        l.filename_box.top + 5,
        &disp_fn,
        pal.text,
        l.filename_box,
    );

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "B/E/G/I/U/O/L/M/V  [/]:Size  X:Swap  ^Z/^Y  ^S:PSD  ^E:PNG";
    let hw = fonts::text_width(Weight::Regular, 11, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hw - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let st_line = format!(
        "[{}] {}  (Undo:{})",
        state.tool.short_label(),
        state.status,
        state.doc.undo_len()
    );
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.right - hw - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}

fn draw_layers_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    let active = state.doc.active();
    let blend_lbl = format!("Blend: {}", active.blend_mode.label());
    draw_button(surf, font, l.btn_blend, &blend_lbl, false, hovered == Some(Hit::BlendCycle), false, true, pal);

    let op_lbl = format!("Opacity: {}%", active.opacity);
    fonts::draw_text(surf, font, Weight::Bold, 11, 664, 174, &op_lbl, pal.text, l.sidebar);
    draw_button(surf, font, l.btn_opacity_minus, "-10", false, hovered == Some(Hit::OpacityMinus), false, active.opacity > 0, pal);
    draw_button(surf, font, l.btn_opacity_plus, "+10", false, hovered == Some(Hit::OpacityPlus), false, active.opacity < 100, pal);

    let mask_lbl = if active.mask.is_none() {
        "Add Mask"
    } else if state.doc.editing_mask {
        "Mask: ON"
    } else {
        "Edit Mask"
    };
    draw_button(surf, font, l.btn_mask_toggle, mask_lbl, state.doc.editing_mask, hovered == Some(Hit::MaskToggle), false, true, pal);
    draw_button(surf, font, l.btn_mask_clear, "Clr Mask", false, hovered == Some(Hit::MaskClear), false, active.mask.is_some(), pal);
    draw_button(surf, font, l.btn_lock, if active.locked { "Locked" } else { "Lock" }, active.locked, hovered == Some(Hit::LockToggle), false, true, pal);

    // Layer stack list
    surf.fill_rounded_rect(l.layer_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.layer_list_rect, 5, pal.line);

    for slot in 0..LAYERS_VISIBLE {
        let Some(idx) = state.layer_index_for_slot(slot) else {
            break;
        };
        let layer = &state.doc.layers[idx];
        let row = l.layer_rows[slot];
        let eye = l.layer_eyes[slot];
        let is_sel = idx == state.doc.active_layer;
        let is_hov = hovered == Some(Hit::LayerRow(slot));
        let bg = if is_sel {
            pal.selection
        } else if is_hov {
            Color::rgb(32, 44, 66)
        } else {
            Color::rgb(18, 24, 38)
        };
        surf.fill_rounded_rect(row, 4, bg);
        surf.draw_rounded_outline(row, 4, if is_sel { pal.accent } else { Color::rgb(42, 54, 76) });

        // Visibility eye button
        let eye_bg = if layer.visible { Color::rgb(26, 74, 62) } else { Color::rgb(34, 38, 52) };
        let eye_bd = if layer.visible { pal.emerald } else { pal.line };
        surf.fill_rounded_rect(eye, 3, eye_bg);
        surf.draw_rounded_outline(eye, 3, eye_bd);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            eye.left + 6,
            eye.top + 4,
            if layer.visible { "V" } else { "-" },
            if layer.visible { pal.emerald } else { pal.muted },
            eye,
        );

        let name = truncate_chars(&layer.name, 14);
        fonts::draw_text(
            surf,
            font,
            if is_sel { Weight::Bold } else { Weight::Regular },
            11,
            eye.right + 6,
            row.top + 2,
            &name,
            if layer.visible { pal.text } else { pal.muted },
            row,
        );
        let meta = format!(
            "{} {}%{}{}{}",
            layer.blend_mode.short_label(),
            layer.opacity,
            if layer.mask.is_some() { " [M]" } else { "" },
            if layer.locked { " [L]" } else { "" },
            if !layer.adjustments.is_identity() { " [A]" } else { "" }
        );
        fonts::draw_text(surf, font, Weight::Regular, 10, eye.right + 6, row.top + 17, &meta, pal.muted, row);
    }

    let n = state.doc.layers.len();
    draw_button(surf, font, l.btn_layer_add, "+ Add", false, hovered == Some(Hit::LayerAdd), false, n < 16, pal);
    draw_button(surf, font, l.btn_layer_dup, "Dup", false, hovered == Some(Hit::LayerDup), false, n < 16, pal);
    draw_button(surf, font, l.btn_layer_merge, "Merge", false, hovered == Some(Hit::LayerMerge), false, state.doc.active_layer > 0, pal);
    draw_button(surf, font, l.btn_layer_up, "Up", false, hovered == Some(Hit::LayerUp), false, state.doc.active_layer + 1 < n, pal);
    draw_button(surf, font, l.btn_layer_down, "Down", false, hovered == Some(Hit::LayerDown), false, state.doc.active_layer > 0, pal);
    draw_button(surf, font, l.btn_layer_del, "Del", false, hovered == Some(Hit::LayerDel), false, n > 1, pal);
}

fn draw_adjust_files_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &AppState,
    l: &Layout,
    hovered: Option<Hit>,
    pal: &Palette,
) {
    let adj = state.doc.active().adjustments;
    fonts::draw_text(surf, font, Weight::Bold, 11, 662, 143, "ADJUSTMENTS", pal.accent, l.sidebar);
    draw_button(surf, font, l.btn_adj_reset, "Reset", false, hovered == Some(Hit::AdjReset), false, !adj.is_identity(), pal);

    for &(field, row, minus_r, plus_r) in &l.adj_rows {
        let (lbl, val) = match field {
            AdjField::Brightness => ("Bright", format!("{:+}", adj.brightness)),
            AdjField::Contrast => ("Contr", format!("{:+}", adj.contrast)),
            AdjField::Saturation => ("Satur", format!("{:+}", adj.saturation)),
            AdjField::Hue => ("Hue", format!("{:+}", adj.hue_shift)),
            AdjField::Gamma => ("Gamma", format!("{}.{:02}", adj.gamma_pct / 100, adj.gamma_pct % 100)),
        };
        surf.fill_rounded_rect(row, 4, pal.inset);
        surf.draw_rounded_outline(row, 4, Color::rgb(42, 54, 76));
        fonts::draw_text(surf, font, Weight::Bold, 11, row.left + 6, row.top + 4, lbl, pal.muted, row);
        fonts::draw_text(surf, font, Weight::Bold, 11, row.left + 66, row.top + 4, &val, pal.text, row);
        draw_button(surf, font, minus_r, "-", false, hovered == Some(Hit::AdjDec(field)), false, true, pal);
        draw_button(surf, font, plus_r, "+", false, hovered == Some(Hit::AdjInc(field)), false, true, pal);
    }

    fonts::draw_text(surf, font, Weight::Bold, 11, 662, 315, "FILES (/home)", pal.accent, l.sidebar);
    draw_button(surf, font, l.btn_refresh_files, "Scan", false, hovered == Some(Hit::RefreshFiles), false, true, pal);
    draw_button(surf, font, l.btn_exp_bmp, "BMP", false, hovered == Some(Hit::ExportBmp), false, true, pal);

    surf.fill_rounded_rect(l.file_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.file_list_rect, 5, pal.line);

    if state.home_files.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            l.file_list_rect.left + 10,
            l.file_list_rect.top + 14,
            "No .psd/.png/.jpg/.bmp in /home",
            pal.muted,
            l.file_list_rect,
        );
    } else {
        for slot in 0..FILES_VISIBLE {
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx) else {
                break;
            };
            let row = l.file_rows[slot];
            let is_hov = hovered == Some(Hit::FileRow(slot));
            surf.fill_rounded_rect(row, 4, if is_hov { pal.selection } else { Color::rgb(18, 24, 38) });
            surf.draw_rounded_outline(row, 4, if is_hov { pal.accent } else { Color::rgb(38, 50, 72) });
            let bcol = match entry.badge {
                "PSD" => pal.accent,
                "PNG" => pal.emerald,
                "JPG" => pal.amber,
                "BMP" => pal.violet,
                _ => pal.muted,
            };
            fonts::draw_text(surf, font, Weight::Bold, 10, row.left + 5, row.top + 4, entry.badge, bcol, row);
            let short = truncate_chars(&entry.name, 20);
            fonts::draw_text(surf, font, Weight::Regular, 11, row.left + 38, row.top + 4, &short, pal.text, row);
        }
    }
}
