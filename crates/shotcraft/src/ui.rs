//! Zero-float dark-glass native FreeModOS `uitk` UI renderer and event loop for ShotCraft.
//!
//! Heap-allocates `AppState` and `Layout` for strict 64 KiB bare-metal stack safety.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use app_semantic::{is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::{NativeFs, RgbaImage};
use uitk::{fonts, fonts::Weight, theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
    KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE,
    POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT,
    VK_RETURN, VK_RIGHT, VK_UP, WS_VISIBLE,
};

use crate::engine::{
    hit_test, layout, AppState, FocusArea, Hit, Layout, ANNS_VISIBLE, FILES_VISIBLE, WIN_H, WIN_W,
    WIN_X, WIN_Y,
};
use crate::model::{
    Backdrop, Tool, ANNOTATION_COLORS, MAX_STROKE, MIN_STROKE, PADDING_OPTIONS, RADIUS_OPTIONS,
};
use crate::semantic::{
    self, build_semantic_tree, handle_semantic_act, merge_semantic_log, NID_ANN_LIST, NID_APP_CTL,
    NID_CANVAS, NID_EXP_PDF, NID_EXP_PNG, NID_FILE_LIST, NID_SAVE_JSON,
};

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

fn log_exit(state: &mut AppState, client: &mut GuiClient, wid: u32, reason: &str) {
    state.sem_log.record(
        now_ms(),
        NID_APP_CTL,
        0,
        LogKind::Lifecycle,
        LogLevel::Info,
        LogActor::Human,
        false,
        true,
        "app.exit",
        "shotcraft",
        reason,
    );
    let _ = state.sem_log.flush_to_os(client, wid);
}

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
    rose: Color,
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
        rose: Color::rgb(244, 63, 94),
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

#[allow(clippy::too_many_arguments)]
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

#[allow(clippy::too_many_arguments)]
fn draw_backdrop_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    bg: Backdrop,
    active: bool,
    hovered: bool,
    pal: &Palette,
) {
    let (fill, border, fg) = if active {
        (pal.selection, pal.accent, pal.text)
    } else if hovered {
        (Color::rgb(44, 60, 86), pal.accent, pal.text)
    } else {
        (pal.raised, pal.line, pal.text)
    };
    surf.fill_rounded_rect(rect, 4, fill);
    surf.draw_rounded_outline(rect, 4, border);

    let label = bg.short_label();
    let tw = fonts::text_width(Weight::Bold, 11, label);
    let ty = rect.top + (rect.height() - FONT_H) / 2;

    if bg != Backdrop::Transparent {
        let swatch = Rect::from_xywh(rect.left + 4, rect.top + 4, 4, rect.height() - 8);
        if active {
            let rim = Rect::from_xywh(swatch.left - 1, swatch.top - 1, swatch.width() + 2, swatch.height() + 2);
            surf.fill_rect(rim, Color::rgb(12, 18, 30));
        }
        surf.fill_rect(swatch, backdrop_swatch_color(bg));
        let label_r = Rect::new(rect.left + 10, rect.top, rect.right - 2, rect.bottom);
        let tx = label_r.left + ((label_r.width() - tw) / 2).max(1);
        fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, label, fg, label_r);
    } else {
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, label, fg, rect);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_checkbox_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
    pal: &Palette,
) {
    let (fill, border, fg) = if checked {
        (pal.selection, pal.accent, pal.text)
    } else if hovered {
        (Color::rgb(44, 60, 86), pal.accent, pal.text)
    } else {
        (pal.raised, pal.line, pal.text)
    };
    surf.fill_rounded_rect(rect, 4, fill);
    surf.draw_rounded_outline(rect, 4, border);

    // Crisp 10x10 checkbox icon on left with checkmark when checked
    let box_r = Rect::from_xywh(rect.left + 6, rect.top + (rect.height() - 10) / 2, 10, 10);
    let box_bg = if checked { Color::rgb(18, 52, 98) } else { pal.inset };
    let box_bd = if checked { Color::rgb(220, 238, 255) } else { pal.muted };
    surf.fill_rounded_rect(box_r, 2, box_bg);
    surf.draw_rounded_outline(box_r, 2, box_bd);
    if checked {
        let chk = Color::rgb(245, 250, 255);
        for &(dx, dy) in &[(2, 5), (3, 6), (4, 7), (5, 6), (6, 5), (7, 4), (8, 3)] {
            surf.put_rgb(box_r.left + dx, box_r.top + dy, chk);
            if dy > 2 {
                surf.put_rgb(box_r.left + dx, box_r.top + dy - 1, chk);
            }
        }
    }

    let label_r = Rect::new(box_r.right + 4, rect.top, rect.right - 4, rect.bottom);
    let tw = fonts::text_width(Weight::Bold, 11, label);
    let tx = label_r.left + ((label_r.width() - tw) / 2).max(1);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 11, tx, ty, label, fg, label_r);
}

fn draw_checkerboard(surf: &mut SurfaceMut<'_>, rect: Rect) {
    let c0 = Color::rgb(20, 26, 38);
    let c1 = Color::rgb(28, 36, 52);
    let cell = 12;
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

fn blit_rgba_image(surf: &mut SurfaceMut<'_>, img: &RgbaImage, dst: Rect, clip: Rect) {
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
            let (r, g, b, a) = RgbaImage::unpack(img.pixels[srow + sx]);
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

fn draw_preview_line(surf: &mut SurfaceMut<'_>, x0: i32, y0: i32, x1: i32, y1: i32, clip: Rect, col: Color) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let px = x0 + ((x1 - x0) * i) / steps;
        let py = y0 + ((y1 - y0) * i) / steps;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let qx = px + dx;
                let qy = py + dy;
                if clip.contains_point(qx, qy) {
                    surf.put_rgb(qx, qy, col);
                }
            }
        }
    }
}

fn backdrop_swatch_color(bg: Backdrop) -> Color {
    match bg {
        Backdrop::OceanDusk => Color::rgb(29, 110, 216),
        Backdrop::SunsetRose => Color::rgb(225, 65, 92),
        Backdrop::AuroraMint => Color::rgb(16, 170, 140),
        Backdrop::CyberViolet => Color::rgb(148, 66, 232),
        Backdrop::SlateStudio => Color::rgb(71, 85, 105),
        Backdrop::Transparent => Color::rgb(52, 62, 78),
    }
}

fn tool_badge_color(tool: Tool, pal: &Palette) -> Color {
    match tool {
        Tool::Arrow => pal.accent,
        Tool::Step => pal.rose,
        Tool::Rect => pal.emerald,
        Tool::Highlight => pal.amber,
        Tool::Text => pal.violet,
        Tool::Mosaic => Color::rgb(250, 204, 21),
        Tool::Redact => Color::rgb(248, 113, 113),
    }
}

fn draw_app(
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
    widgets::draw_window_frame(&mut surf, font, "ShotCraft", win.active, true);

    // ------------------------------------------------------------------------
    // Row 1: Main Toolbar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.toolbar, 6, pal.panel);
    surf.draw_rounded_outline(l.toolbar, 6, pal.line);

    draw_button(&mut surf, font, l.btn_demo, "Demo", false, hovered == Some(Hit::ResetDemo), false, true, &pal);
    draw_button(&mut surf, font, l.btn_scan_top, "Scan", false, hovered == Some(Hit::ScanTop), false, true, &pal);
    draw_button(&mut surf, font, l.btn_save_json, "Save JSON", false, hovered == Some(Hit::SaveJson), false, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_png, "Exp PNG", false, hovered == Some(Hit::ExportPng), true, true, &pal);
    draw_button(&mut surf, font, l.btn_exp_pdf, "Exp PDF", false, hovered == Some(Hit::ExportPdf), false, true, &pal);

    draw_button(&mut surf, font, l.btn_undo, "Undo", false, hovered == Some(Hit::Undo), false, state.doc.undo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_redo, "Redo", false, hovered == Some(Hit::Redo), false, state.doc.redo_len() > 0, &pal);
    draw_button(&mut surf, font, l.btn_del_top, "Del", false, hovered == Some(Hit::DeleteTop), false, state.doc.selected_id.is_some(), &pal);
    draw_button(&mut surf, font, l.btn_clear, "Clear", false, hovered == Some(Hit::ClearAll), false, !state.doc.annotations.is_empty(), &pal);

    draw_button(&mut surf, font, l.btn_zoom_out, "Zoom-", false, hovered == Some(Hit::ZoomOut), false, zoom > 25, &pal);
    draw_button(&mut surf, font, l.btn_zoom_fit, "Fit", state.zoom_fit, hovered == Some(Hit::ZoomFit), false, true, &pal);
    draw_button(&mut surf, font, l.btn_zoom_in, "Zoom+", false, hovered == Some(Hit::ZoomIn), false, zoom < 300, &pal);

    surf.fill_rounded_rect(l.info_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.info_pill, 4, pal.line);
    let info = format!(
        "{}x{} -> {}x{} | {} ann",
        state.doc.capture.width,
        state.doc.capture.height,
        state.composite.width,
        state.composite.height,
        state.doc.annotations.len()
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
    // Row 2: Presentation Mockup Strip
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.mockup_bar, 6, pal.panel);
    surf.draw_rounded_outline(l.mockup_bar, 6, pal.line);
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 14, 76, "BG:", pal.muted, l.mockup_bar);

    for (i, &(bg, rect)) in l.backdrop_btns.iter().enumerate() {
        let active = state.doc.mockup.backdrop == bg;
        let hov = hovered == Some(Hit::Backdrop(i));
        draw_backdrop_button(&mut surf, font, rect, bg, active, hov, &pal);
    }

    for (i, &(pad, rect)) in l.padding_btns.iter().enumerate() {
        let lbl = format!("P{}", pad);
        draw_button(
            &mut surf,
            font,
            rect,
            &lbl,
            state.doc.mockup.padding == pad,
            hovered == Some(Hit::Padding(i)),
            false,
            true,
            &pal,
        );
    }

    for (i, &(rad, rect)) in l.radius_btns.iter().enumerate() {
        let lbl = format!("R{}", rad);
        draw_button(
            &mut surf,
            font,
            rect,
            &lbl,
            state.doc.mockup.corner_radius == rad,
            hovered == Some(Hit::Radius(i)),
            false,
            true,
            &pal,
        );
    }

    draw_checkbox_button(
        &mut surf,
        font,
        l.btn_chrome,
        "Chrome",
        state.doc.mockup.window_chrome,
        hovered == Some(Hit::ToggleChrome),
        &pal,
    );
    draw_checkbox_button(
        &mut surf,
        font,
        l.btn_shadow,
        "Shadow",
        state.doc.mockup.soft_shadow,
        hovered == Some(Hit::ToggleShadow),
        &pal,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_select_mode,
        if state.select_mode { "Select:ON" } else { "Select (V)" },
        state.select_mode,
        hovered == Some(Hit::ToggleSelectMode),
        false,
        true,
        &pal,
    );

    // ------------------------------------------------------------------------
    // Left Tool & Style Dock
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.tool_panel, 6, pal.panel);
    surf.draw_rounded_outline(l.tool_panel, 6, pal.line);

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 107, "TOOLS (7)", pal.accent, l.tool_panel);
    for &(tool, rect) in &l.tool_btns {
        let active = !state.select_mode && state.doc.active_tool == tool;
        let hov = hovered == Some(Hit::Tool(tool));
        draw_button(&mut surf, font, rect, tool.label(), active, hov, false, true, &pal);
    }

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 339, "COLOR (1-6)", pal.accent, l.tool_panel);
    for (i, &rect) in l.swatch_rects.iter().enumerate() {
        let (r, g, b, _) = RgbaImage::unpack(ANNOTATION_COLORS[i]);
        let col = Color::rgb(r, g, b);
        surf.fill_rounded_rect(rect, 4, col);
        let active = state.doc.color_index == i;
        let hov = hovered == Some(Hit::Swatch(i));
        let border = if active {
            Color::rgb(255, 255, 255)
        } else if hov {
            pal.accent
        } else {
            Color::rgb(24, 32, 46)
        };
        surf.draw_rounded_outline(rect, 4, border);
        if active {
            let inner = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
            surf.draw_rounded_outline(inner, 3, Color::rgb(12, 18, 30));
        }
    }

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 415, "STROKE", pal.accent, l.tool_panel);
    draw_button(
        &mut surf,
        font,
        l.btn_stroke_minus,
        "-",
        false,
        hovered == Some(Hit::StrokeMinus),
        false,
        state.doc.stroke_width > MIN_STROKE,
        &pal,
    );
    surf.fill_rounded_rect(l.stroke_pill, 4, pal.inset);
    surf.draw_rounded_outline(l.stroke_pill, 4, pal.line);
    let sw_txt = format!("{}px", state.doc.stroke_width);
    let sw_w = fonts::text_width(Weight::Bold, 11, &sw_txt);
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Bold,
        11,
        l.stroke_pill.left + (l.stroke_pill.width() - sw_w) / 2,
        l.stroke_pill.top + 4,
        &sw_txt,
        pal.text,
        l.stroke_pill,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_stroke_plus,
        "+",
        false,
        hovered == Some(Hit::StrokePlus),
        false,
        state.doc.stroke_width < MAX_STROKE,
        &pal,
    );

    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 16, 467, "TEXT PILL", pal.accent, l.tool_panel);
    surf.fill_rounded_rect(l.callout_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.callout_box,
        4,
        if state.focus == FocusArea::CalloutText { pal.accent } else { pal.line },
    );
    let callout_disp = if state.focus == FocusArea::CalloutText {
        format!("{}|", truncate_chars(&state.doc.callout_text, 12))
    } else {
        truncate_chars(&state.doc.callout_text, 13)
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        11,
        l.callout_box.left + 5,
        l.callout_box.top + 4,
        &callout_disp,
        pal.text,
        l.callout_box,
    );
    draw_button(
        &mut surf,
        font,
        l.btn_apply_callout,
        "Apply / Add Pill",
        false,
        hovered == Some(Hit::ApplyCallout),
        false,
        true,
        &pal,
    );

    fonts::draw_text(&mut surf, font, Weight::Regular, 10, 16, 546, "Drag on canvas", pal.muted, l.tool_panel);

    // ------------------------------------------------------------------------
    // Center Presentation Canvas Viewport
    // ------------------------------------------------------------------------
    draw_checkerboard(&mut surf, l.canvas);
    let dst = state.mockup_dst_rect(l.canvas);
    blit_rgba_image(&mut surf, &state.composite, dst, l.canvas);

    // Selection bounding box overlay for currently selected annotation
    if let Some(idx) = state.doc.selected_index() {
        let (x0, y0, x1, y1) = state.doc.annotations[idx].normalized_bounds();
        let (sx0, sy0) = state.capture_to_screen(x0, y0, l.canvas);
        let (sx1, sy1) = state.capture_to_screen(x1, y1, l.canvas);
        let sel_r = Rect::new(
            sx0.min(sx1) - 3,
            sy0.min(sy1) - 3,
            sx0.max(sx1) + 4,
            sy0.max(sy1) + 4,
        );
        draw_dashed_rect(
            &mut surf,
            sel_r,
            l.canvas,
            Color::rgb(255, 255, 255),
            Color::rgb(6, 182, 212),
        );
    }

    // Live drag rubber-band preview
    if let Some((tool, x0, y0, x1, y1)) = state.drag_preview {
        let (sx0, sy0) = state.capture_to_screen(x0, y0, l.canvas);
        let (sx1, sy1) = state.capture_to_screen(x1, y1, l.canvas);
        let (r, g, b, _) = RgbaImage::unpack(state.doc.active_color());
        let pcol = Color::rgb(r, g, b);
        match tool {
            Tool::Arrow => draw_preview_line(&mut surf, sx0, sy0, sx1, sy1, l.canvas, pcol),
            Tool::Rect | Tool::Highlight | Tool::Mosaic | Tool::Redact => {
                let pr = Rect::new(sx0.min(sx1), sy0.min(sy1), sx0.max(sx1).max(sx0.min(sx1) + 4), sy0.max(sy1).max(sy0.min(sy1) + 4));
                draw_dashed_rect(&mut surf, pr, l.canvas, pcol, Color::rgb(255, 255, 255));
            }
            Tool::Step | Tool::Text => {}
        }
    }

    // Bottom HUD pills inside canvas viewport
    let hud_txt = format!(
        "{} | {}% | {} redacted",
        state.doc.mockup.backdrop.label(),
        zoom,
        state.doc.redaction_count()
    );
    let hw = fonts::text_width(Weight::Bold, 11, &hud_txt);
    let hud_pill = Rect::from_xywh(l.canvas.left + 8, l.canvas.bottom - 26, hw + 14, 20);
    surf.fill_rounded_rect_alpha(hud_pill, 4, Color::rgb(10, 14, 24), 210);
    surf.draw_rounded_outline(hud_pill, 4, Color::rgb(62, 84, 118));
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, hud_pill.left + 7, hud_pill.top + 2, &hud_txt, pal.text, hud_pill);

    if let Some((cx, cy)) = state.cursor_capture {
        let ctxt = format!("({},{})", cx, cy);
        let cw = fonts::text_width(Weight::Bold, 11, &ctxt);
        let cpill = Rect::from_xywh(l.canvas.right - cw - 20, l.canvas.bottom - 26, cw + 12, 20);
        surf.fill_rounded_rect_alpha(cpill, 4, Color::rgb(10, 14, 24), 210);
        surf.draw_rounded_outline(cpill, 4, Color::rgb(62, 84, 118));
        fonts::draw_text(&mut surf, font, Weight::Bold, 11, cpill.left + 6, cpill.top + 2, &ctxt, pal.accent, cpill);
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

    let ann_hdr = format!("ANNOTATIONS ({})", state.doc.annotations.len());
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 680, 108, &ann_hdr, pal.accent, l.sidebar);
    let sel_idx = state.doc.selected_index();
    draw_button(&mut surf, font, l.btn_ann_up, "Up", false, hovered == Some(Hit::AnnUp), false, sel_idx.map(|i| i > 0).unwrap_or(false), &pal);
    draw_button(&mut surf, font, l.btn_ann_down, "Dn", false, hovered == Some(Hit::AnnDown), false, sel_idx.map(|i| i + 1 < state.doc.annotations.len()).unwrap_or(false), &pal);

    surf.fill_rounded_rect(l.ann_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.ann_list_rect, 5, pal.line);
    if state.doc.annotations.is_empty() {
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            11,
            l.ann_list_rect.left + 10,
            l.ann_list_rect.top + 14,
            "No annotations — draw on canvas",
            pal.muted,
            l.ann_list_rect,
        );
    } else {
        for slot in 0..ANNS_VISIBLE {
            let idx = state.ann_scroll + slot;
            let Some(ann) = state.doc.annotations.get(idx) else {
                break;
            };
            let row = l.ann_rows[slot];
            let is_sel = state.doc.selected_id == Some(ann.id);
            let is_hov = hovered == Some(Hit::AnnRow(slot));
            let bg = if is_sel {
                pal.selection
            } else if is_hov {
                Color::rgb(34, 46, 68)
            } else {
                Color::rgb(18, 24, 38)
            };
            surf.fill_rounded_rect(row, 4, bg);
            surf.draw_rounded_outline(row, 4, if is_sel { pal.accent } else { Color::rgb(38, 50, 72) });
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                10,
                row.left + 5,
                row.top + 4,
                ann.kind.short_badge(),
                tool_badge_color(ann.kind, &pal),
                row,
            );
            let desc = truncate_chars(&ann.summary(), 20);
            fonts::draw_text(&mut surf, font, Weight::Regular, 11, row.left + 38, row.top + 4, &desc, pal.text, row);
        }
    }

    let has_anns = !state.doc.annotations.is_empty();
    let has_sel = state.doc.selected_id.is_some();
    draw_button(&mut surf, font, l.btn_ann_prev, "Prev", false, hovered == Some(Hit::AnnPrev), false, has_anns, &pal);
    draw_button(&mut surf, font, l.btn_ann_next, "Next", false, hovered == Some(Hit::AnnNext), false, has_anns, &pal);
    draw_button(&mut surf, font, l.btn_ann_dup, "Dup", false, hovered == Some(Hit::AnnDup), false, has_sel, &pal);
    draw_button(&mut surf, font, l.btn_ann_del, "Delete", false, hovered == Some(Hit::AnnDel), false, has_sel, &pal);

    // Files (/home & /home/Pictures)
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 680, 322, "FILES (/home, Pics)", pal.accent, l.sidebar);
    draw_button(&mut surf, font, l.btn_scan_files, "Scan", false, hovered == Some(Hit::ScanFiles), false, true, &pal);

    surf.fill_rounded_rect(l.file_list_rect, 5, pal.inset);
    surf.draw_rounded_outline(l.file_list_rect, 5, pal.line);
    if state.files.is_empty() {
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            11,
            l.file_list_rect.left + 8,
            l.file_list_rect.top + 14,
            "No .png/.bmp/.ppm in /home",
            pal.muted,
            l.file_list_rect,
        );
    } else {
        for slot in 0..FILES_VISIBLE {
            let idx = state.file_scroll + slot;
            let Some(entry) = state.files.get(idx) else {
                break;
            };
            let row = l.file_rows[slot];
            let is_cur = state.doc.source_path == entry.path;
            let is_hov = hovered == Some(Hit::FileRow(slot));
            let bg = if is_cur {
                pal.selection
            } else if is_hov {
                Color::rgb(34, 46, 68)
            } else {
                Color::rgb(18, 24, 38)
            };
            surf.fill_rounded_rect(row, 4, bg);
            surf.draw_rounded_outline(row, 4, if is_cur || is_hov { pal.accent } else { Color::rgb(38, 50, 72) });
            let bcol = match entry.badge {
                "PNG" => pal.emerald,
                "BMP" => pal.violet,
                "PPM" => pal.amber,
                "JSON" => pal.accent,
                _ => pal.muted,
            };
            fonts::draw_text(&mut surf, font, Weight::Bold, 10, row.left + 5, row.top + 5, entry.badge, bcol, row);
            let short = truncate_chars(&entry.name, 19);
            fonts::draw_text(&mut surf, font, Weight::Regular, 11, row.left + 40, row.top + 5, &short, pal.text, row);
        }
    }

    draw_button(&mut surf, font, l.btn_files_up, "Files Up", false, hovered == Some(Hit::FilesUp), false, state.file_scroll > 0, &pal);
    draw_button(&mut surf, font, l.btn_files_down, "Files Dn", false, hovered == Some(Hit::FilesDown), false, state.file_scroll + FILES_VISIBLE < state.files.len(), &pal);
    draw_button(&mut surf, font, l.btn_load_demo_side, "Demo", state.doc.is_demo, hovered == Some(Hit::LoadDemoSide), false, true, &pal);

    // Export Filename bar
    fonts::draw_text(&mut surf, font, Weight::Bold, 11, 680, 531, "File:", pal.muted, l.sidebar);
    surf.fill_rounded_rect(l.filename_box, 4, pal.inset);
    surf.draw_rounded_outline(
        l.filename_box,
        4,
        if state.focus == FocusArea::Filename { pal.accent } else { pal.line },
    );
    let fn_disp = if state.focus == FocusArea::Filename {
        format!("{}|", truncate_chars(&state.filename, 18))
    } else {
        truncate_chars(&state.filename, 20)
    };
    fonts::draw_text(
        &mut surf,
        font,
        Weight::Regular,
        12,
        l.filename_box.left + 6,
        l.filename_box.top + 5,
        &fn_disp,
        pal.text,
        l.filename_box,
    );

    // ------------------------------------------------------------------------
    // Bottom Status Bar
    // ------------------------------------------------------------------------
    surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
    surf.draw_rounded_outline(l.status_bar, 5, pal.line);
    let hints = "A/N/R/H/T/P/B  V:Sel  1-6:Col  [/]:Str  ^Z/^Y  ^S:JSON  ^E:PNG  Del";
    let hint_w = fonts::text_width(Weight::Regular, 11, hints);
    let left_clip = Rect::new(
        l.status_bar.left + 8,
        l.status_bar.top,
        (l.status_bar.right - hint_w - 14).max(l.status_bar.left + 40),
        l.status_bar.bottom,
    );
    let mode_tag = if state.select_mode {
        "SEL"
    } else {
        state.doc.active_tool.short_badge()
    };
    let st_line = format!("[{}] {}  (Undo:{})", mode_tag, state.status, state.doc.undo_len());
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.left + 8, l.status_bar.top + 4, &st_line, pal.text, left_clip);
    fonts::draw_text(&mut surf, font, Weight::Regular, 11, l.status_bar.right - hint_w - 8, l.status_bar.top + 4, hints, pal.muted, l.status_bar);

    drop(surf);
    let _ = client.commit_full(win);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Window(i32, i32),
    Create(Tool, i32, i32, i32, i32),
    MoveAnn(i32, i32),
}

fn handle_click(state: &mut AppState, hit: Hit, l: &Layout, fs: &mut NativeFs) -> bool {
    let ts = now_ms();
    if !matches!(hit, Hit::FilenameBox | Hit::CalloutBox) {
        state.focus = FocusArea::Canvas;
    }
    match hit {
        Hit::ResetDemo | Hit::LoadDemoSide => {
            state.reset_demo();
            state.sem_log.log_human(ts, semantic::NID_RESET_DEMO, "reset", "Demo Capture", "loaded");
        }
        Hit::ScanTop | Hit::ScanFiles => {
            state.scan_capture_files(fs);
            let detail = format!("{} files", state.files.len());
            state.sem_log.log_file(ts, LogActor::Human, "files.scan", "/home", &detail);
        }
        Hit::SaveJson => match state.save_shot_json(fs) {
            Ok(path) => {
                let detail = format!("{} ann", state.doc.annotations.len());
                state.sem_log.log_file(ts, LogActor::Human, "save.json", &path, &detail);
            }
            Err(e) => {
                state.status = format!("Save JSON failed: {e}");
                state.sem_log.log_error(ts, NID_SAVE_JSON, "save.json", &state.filename, &e);
            }
        },
        Hit::ExportPng => match state.export_png(fs) {
            Ok(path) => {
                let detail = format!("{}x{}", state.composite.width, state.composite.height);
                state.sem_log.log_file(ts, LogActor::Human, "export.png", &path, &detail);
            }
            Err(e) => {
                state.status = format!("Export PNG failed: {e}");
                state.sem_log.log_error(ts, NID_EXP_PNG, "export.png", &state.filename, &e);
            }
        },
        Hit::ExportPdf => match state.export_pdf(fs) {
            Ok(path) => {
                let detail = format!("{}x{}", state.composite.width, state.composite.height);
                state.sem_log.log_file(ts, LogActor::Human, "export.pdf", &path, &detail);
            }
            Err(e) => {
                state.status = format!("Export PDF failed: {e}");
                state.sem_log.log_error(ts, NID_EXP_PDF, "export.pdf", &state.filename, &e);
            }
        },
        Hit::Undo => {
            state.undo();
            let msg = state.status.clone();
            state.sem_log.log_human(ts, semantic::NID_UNDO, "undo", "Canvas", &msg);
        }
        Hit::Redo => {
            state.redo();
            let msg = state.status.clone();
            state.sem_log.log_human(ts, semantic::NID_REDO, "redo", "Canvas", &msg);
        }
        Hit::DeleteTop | Hit::AnnDel => {
            state.delete_selected();
            let msg = state.status.clone();
            state.sem_log.log_human(ts, semantic::NID_DEL_TOP, "delete", "Annotation", &msg);
        }
        Hit::ClearAll => {
            state.clear_all();
            state.sem_log.log_human(ts, semantic::NID_CLEAR_ALL, "clear", "Canvas", "cleared");
        }
        Hit::ZoomOut => {
            state.zoom_out(l.canvas);
            let msg = state.status.clone();
            state.sem_log.log_human(ts, semantic::NID_ZOOM_OUT, "zoom", "Canvas", &msg);
        }
        Hit::ZoomFit => {
            state.zoom_to_fit();
            state.sem_log.log_human(ts, semantic::NID_ZOOM_FIT, "zoom", "Canvas", "fit");
        }
        Hit::ZoomIn => {
            state.zoom_in(l.canvas);
            let msg = state.status.clone();
            state.sem_log.log_human(ts, semantic::NID_ZOOM_IN, "zoom", "Canvas", &msg);
        }
        Hit::Backdrop(i) => {
            state.set_backdrop(Backdrop::ALL[i]);
            state.sem_log.log_human(
                ts,
                semantic::NID_BACKDROP_BASE + i as u32,
                "backdrop",
                Backdrop::ALL[i].label(),
                "select",
            );
        }
        Hit::Padding(i) => {
            state.set_padding(PADDING_OPTIONS[i]);
            state.sem_log.log_human(
                ts,
                semantic::NID_PADDING_BASE + i as u32,
                "padding",
                "Mockup Padding",
                &format!("{}px", PADDING_OPTIONS[i]),
            );
        }
        Hit::Radius(i) => {
            state.set_corner_radius(RADIUS_OPTIONS[i]);
            state.sem_log.log_human(
                ts,
                semantic::NID_RADIUS_BASE + i as u32,
                "radius",
                "Corner Radius",
                &format!("{}px", RADIUS_OPTIONS[i]),
            );
        }
        Hit::ToggleChrome => {
            state.toggle_window_chrome();
            state.sem_log.log_human(
                ts,
                semantic::NID_CHROME_TOGGLE,
                "toggle",
                "Window Chrome",
                if state.doc.mockup.window_chrome { "on" } else { "off" },
            );
        }
        Hit::ToggleShadow => {
            state.toggle_soft_shadow();
            state.sem_log.log_human(
                ts,
                semantic::NID_SHADOW_TOGGLE,
                "toggle",
                "Soft Shadow",
                if state.doc.mockup.soft_shadow { "on" } else { "off" },
            );
        }
        Hit::ToggleSelectMode => {
            state.toggle_select_mode();
            state.sem_log.log_human(
                ts,
                semantic::NID_SELECT_MODE,
                "toggle",
                "Select Mode",
                if state.select_mode { "on" } else { "off" },
            );
        }
        Hit::Tool(t) => {
            state.set_tool(t);
            state.sem_log.log_human(ts, semantic::NID_TOOL_BASE, "tool", t.label(), "select");
        }
        Hit::Swatch(i) => {
            state.set_color_index(i);
            state.sem_log.log_human(
                ts,
                semantic::NID_COLOR_BASE + i as u32,
                "color",
                "Annotation Color",
                &format!("idx={i}"),
            );
        }
        Hit::StrokeMinus => {
            state.adjust_stroke(-1);
            state.sem_log.log_human(
                ts,
                semantic::NID_STROKE_MINUS,
                "stroke",
                "Stroke Width",
                &format!("{}px", state.doc.stroke_width),
            );
        }
        Hit::StrokePlus => {
            state.adjust_stroke(1);
            state.sem_log.log_human(
                ts,
                semantic::NID_STROKE_PLUS,
                "stroke",
                "Stroke Width",
                &format!("{}px", state.doc.stroke_width),
            );
        }
        Hit::CalloutBox => {
            state.focus = FocusArea::CalloutText;
            state.sem_log.log_human(ts, semantic::NID_CALLOUT_TEXT, "focus", "Callout Pill Label", "edit");
        }
        Hit::ApplyCallout => {
            state.apply_or_insert_callout();
            let msg = state.status.clone();
            state.sem_log.log_human(ts, semantic::NID_APPLY_CALLOUT, "callout", "Text Pill", &msg);
        }
        Hit::Canvas => state.focus = FocusArea::Canvas,
        Hit::AnnUp => {
            if state.doc.reorder_selected(-1) {
                state.ensure_selected_visible();
                state.recomposite();
                state.status = String::from("Moved annotation up");
                state.sem_log.log_human(ts, semantic::NID_ANN_UP, "reorder", "Annotation", "up");
            }
        }
        Hit::AnnDown => {
            if state.doc.reorder_selected(1) {
                state.ensure_selected_visible();
                state.recomposite();
                state.status = String::from("Moved annotation down");
                state.sem_log.log_human(ts, semantic::NID_ANN_DOWN, "reorder", "Annotation", "down");
            }
        }
        Hit::AnnRow(slot) => {
            if let Some(ann) = state.doc.annotations.get(state.ann_scroll + slot) {
                let id = ann.id;
                let sum = ann.summary();
                state.doc.selected_id = Some(id);
                state.status = format!("Selected {sum}");
                state.sem_log.log_human(
                    ts,
                    semantic::NID_ANN_ITEM_BASE + slot as u32,
                    "select",
                    "Annotation",
                    &sum,
                );
            }
        }
        Hit::AnnPrev => {
            if state.doc.select_cycle(-1) {
                state.ensure_selected_visible();
                state.sem_log.log_human(ts, semantic::NID_ANN_PREV, "select", "Annotation", "prev");
            }
        }
        Hit::AnnNext => {
            if state.doc.select_cycle(1) {
                state.ensure_selected_visible();
                state.sem_log.log_human(ts, semantic::NID_ANN_NEXT, "select", "Annotation", "next");
            }
        }
        Hit::AnnDup => {
            if state.doc.duplicate_selected().is_some() {
                state.ensure_selected_visible();
                state.recomposite();
                state.status = String::from("Duplicated annotation");
                state.sem_log.log_human(ts, semantic::NID_ANN_DUP, "duplicate", "Annotation", "ok");
            }
        }
        Hit::FileRow(slot) => {
            if let Some(ent) = state.files.get(state.file_scroll + slot).cloned() {
                match state.open_file_path(&ent.path, fs) {
                    Ok(()) => {
                        let detail = format!("{}x{}", state.doc.capture.width, state.doc.capture.height);
                        state.sem_log.log_file(ts, LogActor::Human, "file.open", &ent.path, &detail);
                    }
                    Err(e) => {
                        state.status = format!("Open failed: {e}");
                        state.sem_log.log_error(
                            ts,
                            semantic::NID_FILE_ITEM_BASE + slot as u32,
                            "file.open",
                            &ent.path,
                            &e,
                        );
                    }
                }
            }
        }
        Hit::FilesUp => {
            state.file_scroll = state.file_scroll.saturating_sub(1);
            state.sem_log.log_human(
                ts,
                semantic::NID_FILES_UP,
                "scroll",
                "Capture Files List",
                &format!("off={}", state.file_scroll),
            );
        }
        Hit::FilesDown => {
            let max_s = state.files.len().saturating_sub(FILES_VISIBLE);
            state.file_scroll = (state.file_scroll + 1).min(max_s);
            state.sem_log.log_human(
                ts,
                semantic::NID_FILES_DOWN,
                "scroll",
                "Capture Files List",
                &format!("off={}", state.file_scroll),
            );
        }
        Hit::FilenameBox => {
            state.focus = FocusArea::Filename;
            state.sem_log.log_human(ts, semantic::NID_FILENAME, "focus", "Export Filename", "edit");
        }
    }
    true
}

fn handle_key(state: &mut AppState, vk: u16, mods: u32, l: &Layout, fs: &mut NativeFs) -> bool {
    let ts = now_ms();
    if (mods & MOD_ALT) != 0 {
        return false;
    }

    if (mods & MOD_CTRL) != 0 {
        let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'z' => {
                state.undo();
                let msg = state.status.clone();
                state.sem_log.log_human(ts, semantic::NID_UNDO, "key.undo", "Canvas", &msg);
                return true;
            }
            b'y' => {
                state.redo();
                let msg = state.status.clone();
                state.sem_log.log_human(ts, semantic::NID_REDO, "key.redo", "Canvas", &msg);
                return true;
            }
            b's' => {
                match state.save_shot_json(fs) {
                    Ok(path) => {
                        let detail = format!("{} ann", state.doc.annotations.len());
                        state.sem_log.log_file(ts, LogActor::Human, "save.json", &path, &detail);
                    }
                    Err(e) => {
                        state.status = format!("Save JSON failed: {e}");
                        state.sem_log.log_error(ts, NID_SAVE_JSON, "save.json", &state.filename, &e);
                    }
                }
                return true;
            }
            b'e' => {
                match state.export_png(fs) {
                    Ok(path) => {
                        let detail = format!("{}x{}", state.composite.width, state.composite.height);
                        state.sem_log.log_file(ts, LogActor::Human, "export.png", &path, &detail);
                    }
                    Err(e) => {
                        state.status = format!("Export PNG failed: {e}");
                        state.sem_log.log_error(ts, NID_EXP_PNG, "export.png", &state.filename, &e);
                    }
                }
                return true;
            }
            b'p' => {
                match state.export_pdf(fs) {
                    Ok(path) => {
                        let detail = format!("{}x{}", state.composite.width, state.composite.height);
                        state.sem_log.log_file(ts, LogActor::Human, "export.pdf", &path, &detail);
                    }
                    Err(e) => {
                        state.status = format!("Export PDF failed: {e}");
                        state.sem_log.log_error(ts, NID_EXP_PDF, "export.pdf", &state.filename, &e);
                    }
                }
                return true;
            }
            b'd' => {
                if state.doc.duplicate_selected().is_some() {
                    state.ensure_selected_visible();
                    state.recomposite();
                    state.status = String::from("Duplicated annotation");
                    state.sem_log.log_human(ts, semantic::NID_ANN_DUP, "key.duplicate", "Annotation", "ok");
                }
                return true;
            }
            _ => return false,
        }
    }

    // Textbox editing modes
    if state.focus == FocusArea::Filename {
        return match vk {
            VK_ESCAPE | VK_RETURN => {
                state.focus = FocusArea::Canvas;
                true
            }
            VK_BACK => {
                state.pop_filename_char();
                true
            }
            _ => {
                if let Some(b) = vk_to_ascii(vk, mods) {
                    state.push_filename_char(b as char);
                    true
                } else {
                    false
                }
            }
        };
    }

    if state.focus == FocusArea::CalloutText {
        return match vk {
            VK_ESCAPE => {
                state.focus = FocusArea::Canvas;
                true
            }
            VK_RETURN => {
                state.apply_or_insert_callout();
                state.focus = FocusArea::Canvas;
                true
            }
            VK_BACK => {
                state.pop_callout_char();
                true
            }
            _ => {
                if let Some(b) = vk_to_ascii(vk, mods) {
                    state.push_callout_char(b as char);
                    true
                } else {
                    false
                }
            }
        };
    }

    // Canvas shortcuts
    match vk {
        VK_ESCAPE => {
            state.select_mode = false;
            state.drag_preview = None;
            return true;
        }
        VK_DELETE | VK_BACK => {
            return state.delete_selected();
        }
        VK_LEFT => return state.nudge_selected(-4, 0),
        VK_RIGHT => return state.nudge_selected(4, 0),
        VK_UP => return state.nudge_selected(0, -4),
        VK_DOWN => return state.nudge_selected(0, 4),
        _ => {}
    }

    let Some(ch) = vk_to_ascii(vk, mods) else {
        return false;
    };
    match ch.to_ascii_lowercase() {
        b'a' => state.set_tool(Tool::Arrow),
        b'n' => state.set_tool(Tool::Step),
        b'r' => state.set_tool(Tool::Rect),
        b'h' => state.set_tool(Tool::Highlight),
        b't' => state.set_tool(Tool::Text),
        b'p' => state.set_tool(Tool::Mosaic),
        b'b' => state.set_tool(Tool::Redact),
        b'v' => state.toggle_select_mode(),
        b'[' => state.adjust_stroke(-1),
        b']' => state.adjust_stroke(1),
        b'1' => state.set_color_index(0),
        b'2' => state.set_color_index(1),
        b'3' => state.set_color_index(2),
        b'4' => state.set_color_index(3),
        b'5' => state.set_color_index(4),
        b'6' => state.set_color_index(5),
        b'+' | b'=' => state.zoom_in(l.canvas),
        b'-' | b'_' => state.zoom_out(l.canvas),
        b'0' => state.zoom_to_fit(),
        _ => return false,
    }
    true
}

fn cursor_for_hit(hit: Option<Hit>, state: &AppState) -> u32 {
    match hit {
        Some(Hit::Canvas) => {
            if state.select_mode {
                CURSOR_SIZEALL
            } else {
                CURSOR_CROSS
            }
        }
        Some(Hit::FilenameBox | Hit::CalloutBox) => CURSOR_IBEAM,
        Some(_) => CURSOR_HAND,
        None => CURSOR_ARROW,
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "ShotCraft",
    ) else {
        return 2;
    };

    let font = Font8x16::embedded();
    let l = Box::new(layout());
    let mut fs = NativeFs::new();
    let mut state = Box::new(AppState::new());
    state.scan_capture_files(&fs);
    state.status = String::from("Ready — 360x220 Demo Capture (3 starter annotations)");
    state.record_startup(now_ms());

    let mut hovered: Option<Hit> = None;
    let mut drag: Option<DragMode> = None;
    let mut semantic_hash: u64 = 0;
    let mut last_win_pos = (win.x, win.y);

    draw_app(&mut client, &mut win, &font, &state, &l, hovered);
    build_semantic_tree(&state, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);
    let _ = state.sem_log.flush_to_os(&mut client, win.wid);

    loop {
        let mut redraw = false;
        for ev in client.drain_events() {
            let (prev_active, prev_focused) = (win.active, win.focused);
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    log_exit(&mut state, &mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) => redraw = true,
                UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        drag = None;
                        hovered = None;
                        state.drag_preview = None;
                    }
                    if (win.active, win.focused) != (prev_active, prev_focused) {
                        redraw = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let ts = now_ms();
                    let pre_tree = build_semantic_tree(&state, &l);
                    let mut log = core::mem::replace(
                        &mut state.sem_log,
                        SemanticLogger::new("shotcraft"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts,
                        Some(&pre_tree),
                        |nid, action| handle_semantic_act(&mut state, &l, &mut fs, nid, action),
                    );
                    let domain_log = core::mem::replace(&mut state.sem_log, log);
                    merge_semantic_log(&mut state.sem_log, &domain_log, ts);
                    let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                    }
                }
                UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                    if is_alt_f4(k.vk, k.modifiers) {
                        log_exit(&mut state, &mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if k.vk == VK_ESCAPE && drag.is_some() {
                        drag = None;
                        state.drag_preview = None;
                        redraw = true;
                    } else {
                        let prev_status = state.status.clone();
                        let changed = handle_key(&mut state, k.vk, k.modifiers, &l, &mut fs);
                        if changed && state.status != prev_status && (k.modifiers & MOD_CTRL) == 0 {
                            let msg = state.status.clone();
                            state.sem_log.log_human(now_ms(), NID_CANVAS, "key.act", "Canvas", &msg);
                        }
                        redraw |= changed;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                        if win.close_btn_rect().contains_point(p.x, p.y) {
                            log_exit(&mut state, &mut client, win.wid, "close_button");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if win.is_in_titlebar(p.x, p.y) {
                            drag = Some(DragMode::Window(p.x, p.y));
                            continue;
                        }
                        if let Some(hit) = hit_test(&l, &state, p.x, p.y) {
                            if hit == Hit::Canvas {
                                state.focus = FocusArea::Canvas;
                                if let Some((cx, cy)) = state.screen_to_capture(p.x, p.y, l.canvas, true) {
                                    if state.select_mode {
                                        if let Some(aid) = state.doc.hit_test_annotation(cx, cy) {
                                            state.doc.selected_id = Some(aid);
                                            state.doc.push_undo();
                                            state.ensure_selected_visible();
                                            drag = Some(DragMode::MoveAnn(cx, cy));
                                        }
                                        redraw = true;
                                    } else {
                                        let tool = state.doc.active_tool;
                                        match tool {
                                            Tool::Step | Tool::Text => {
                                                state.commit_drag_annotation(tool, cx, cy, cx, cy);
                                                let msg = state.status.clone();
                                                state.sem_log.log_human(
                                                    now_ms(),
                                                    NID_CANVAS,
                                                    "draw.commit",
                                                    tool.json_key(),
                                                    &msg,
                                                );
                                                redraw = true;
                                            }
                                            _ => {
                                                drag = Some(DragMode::Create(tool, cx, cy, cx, cy));
                                                state.drag_preview = Some((tool, cx, cy, cx, cy));
                                                redraw = true;
                                            }
                                        }
                                    }
                                }
                            } else {
                                drag = None;
                                redraw |= handle_click(&mut state, hit, &l, &mut fs);
                            }
                        }
                        let _ = client.set_cursor(cursor_for_hit(hit_test(&l, &state, p.x, p.y), &state));
                    }
                    POINTER_KIND_MOVE => {
                        state.cursor_capture = if l.canvas.contains_point(p.x, p.y) {
                            state.screen_to_capture(p.x, p.y, l.canvas, false)
                        } else {
                            None
                        };
                        match drag {
                            Some(DragMode::Window(dx, dy)) => {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                            Some(DragMode::Create(t, x0, y0, _, _)) => {
                                if let Some((cx, cy)) = state.screen_to_capture(p.x, p.y, l.canvas, true) {
                                    drag = Some(DragMode::Create(t, x0, y0, cx, cy));
                                    state.drag_preview = Some((t, x0, y0, cx, cy));
                                    redraw = true;
                                }
                            }
                            Some(DragMode::MoveAnn(lx, ly)) => {
                                if let Some((cx, cy)) = state.screen_to_capture(p.x, p.y, l.canvas, true) {
                                    let dx = cx - lx;
                                    let dy = cy - ly;
                                    if dx != 0 || dy != 0 {
                                        if let Some(idx) = state.doc.selected_index() {
                                            let w = state.doc.capture.width as i32;
                                            let h = state.doc.capture.height as i32;
                                            state.doc.annotations[idx].translate(dx, dy, w, h);
                                            state.recomposite();
                                        }
                                        drag = Some(DragMode::MoveAnn(cx, cy));
                                        redraw = true;
                                    }
                                }
                            }
                            None => {
                                let nh = hit_test(&l, &state, p.x, p.y);
                                if nh != hovered || l.canvas.contains_point(p.x, p.y) {
                                    hovered = nh;
                                    redraw = true;
                                }
                                let _ = client.set_cursor(cursor_for_hit(nh, &state));
                            }
                        }
                    }
                    POINTER_KIND_UP => {
                        match drag.take() {
                            Some(DragMode::Create(t, x0, y0, x1, y1)) => {
                                state.drag_preview = None;
                                state.commit_drag_annotation(t, x0, y0, x1, y1);
                                let msg = state.status.clone();
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_CANVAS,
                                    "draw.commit",
                                    t.json_key(),
                                    &msg,
                                );
                                redraw = true;
                            }
                            Some(DragMode::MoveAnn(_, _)) => {
                                if let Some(idx) = state.doc.selected_index() {
                                    let sum = state.doc.annotations[idx].summary();
                                    state.sem_log.log_human(
                                        now_ms(),
                                        NID_CANVAS,
                                        "move.commit",
                                        "Annotation",
                                        &sum,
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                    POINTER_KIND_WHEEL => {
                        let ts = now_ms();
                        if l.canvas.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                state.zoom_in(l.canvas);
                            } else if p.wheel < 0 {
                                state.zoom_out(l.canvas);
                            }
                            let msg = state.status.clone();
                            state.sem_log.log_human(ts, NID_CANVAS, "wheel.zoom", "Canvas", &msg);
                            redraw = true;
                        } else if l.ann_list_rect.contains_point(p.x, p.y) {
                            let max_s = state.doc.annotations.len().saturating_sub(ANNS_VISIBLE);
                            if p.wheel > 0 {
                                state.ann_scroll = state.ann_scroll.saturating_sub(1);
                            } else if p.wheel < 0 {
                                state.ann_scroll = (state.ann_scroll + 1).min(max_s);
                            }
                            state.sem_log.log_human(
                                ts,
                                NID_ANN_LIST,
                                "wheel.scroll",
                                "Annotations List",
                                &format!("off={}", state.ann_scroll),
                            );
                            redraw = true;
                        } else if l.file_list_rect.contains_point(p.x, p.y) {
                            let max_s = state.files.len().saturating_sub(FILES_VISIBLE);
                            if p.wheel > 0 {
                                state.file_scroll = state.file_scroll.saturating_sub(1);
                            } else if p.wheel < 0 {
                                state.file_scroll = (state.file_scroll + 1).min(max_s);
                            }
                            state.sem_log.log_human(
                                ts,
                                NID_FILE_LIST,
                                "wheel.scroll",
                                "Capture Files List",
                                &format!("off={}", state.file_scroll),
                            );
                            redraw = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            draw_app(&mut client, &mut win, &font, &state, &l, hovered);
        }
        if redraw || (win.x, win.y) != last_win_pos {
            last_win_pos = (win.x, win.y);
            build_semantic_tree(&state, &l).commit_if_changed(
                &mut client,
                &win,
                &mut semantic_hash,
            );
        }
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
