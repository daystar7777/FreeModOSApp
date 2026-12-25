//! FreeModOS `uitk` visual renderer for DevKit Toolbox (`no_std`, zero-float).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H, FONT_W};
use uitk::{
    coast::Icon,
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    DevKitState, FocusField, HitTarget, Layout, TextBox, Tool, ToolbarButton, UrlHexMode,
    GUTTER_W, REGEX_VISIBLE_MATCH_ROWS, WIN_H, WIN_W,
};
use crate::json::{tokenize_json_line, JsonTokKind};

#[derive(Clone, Copy)]
struct Colors {
    bar: Color,
    surface: Color,
    raised: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    selection: Color,
    on_selection: Color,
    ok_fg: Color,
    ok_bg: Color,
    err_fg: Color,
    err_bg: Color,
    key_fg: Color,
    str_fg: Color,
    num_fg: Color,
    kw_fg: Color,
    jwt_hdr: Color,
    jwt_pay: Color,
    jwt_sig: Color,
    match_bg: Color,
    hover_bg: Color,
    card_hdr: Color,
}

impl Colors {
    fn current() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let c = Color::from_xrgb_u32;
        let surf = c(p.surface);
        let dark = (surf.r as u16 + surf.g as u16 + surf.b as u16) < 384;
        if dark {
            Self {
                bar: c(p.bar),
                surface: surf,
                raised: c(p.raised),
                inset: c(p.inset),
                line: c(p.line),
                text: c(p.text),
                muted: c(p.muted),
                accent: c(p.accent),
                selection: c(p.selection),
                on_selection: c(p.on_selection),
                ok_fg: Color::rgb(52, 211, 153),
                ok_bg: Color::rgb(16, 56, 46),
                err_fg: Color::rgb(251, 113, 133),
                err_bg: Color::rgb(68, 22, 34),
                key_fg: Color::rgb(96, 189, 255),
                str_fg: Color::rgb(110, 231, 183),
                num_fg: Color::rgb(251, 191, 36),
                kw_fg: Color::rgb(196, 149, 255),
                jwt_hdr: Color::rgb(251, 113, 133),
                jwt_pay: Color::rgb(192, 132, 252),
                jwt_sig: Color::rgb(56, 189, 248),
                match_bg: Color::rgb(34, 92, 132),
                hover_bg: Color::rgb(46, 66, 90),
                card_hdr: Color::rgb(28, 42, 58),
            }
        } else {
            Self {
                bar: c(p.bar),
                surface: surf,
                raised: c(p.raised),
                inset: c(p.inset),
                line: c(p.line),
                text: c(p.text),
                muted: c(p.muted),
                accent: c(p.accent),
                selection: c(p.selection),
                on_selection: c(p.on_selection),
                ok_fg: Color::rgb(14, 118, 72),
                ok_bg: Color::rgb(212, 242, 226),
                err_fg: Color::rgb(176, 30, 48),
                err_bg: Color::rgb(250, 222, 226),
                key_fg: Color::rgb(20, 88, 168),
                str_fg: Color::rgb(18, 120, 72),
                num_fg: Color::rgb(166, 92, 12),
                kw_fg: Color::rgb(122, 46, 170),
                jwt_hdr: Color::rgb(180, 32, 64),
                jwt_pay: Color::rgb(116, 42, 176),
                jwt_sig: Color::rgb(14, 102, 168),
                match_bg: Color::rgb(250, 226, 148),
                hover_bg: Color::rgb(228, 222, 210),
                card_hdr: Color::rgb(234, 229, 219),
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

pub fn render(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &DevKitState,
    ptr: PointerUi,
) {
    let col = Colors::current();
    widgets::draw_window_frame_with_icon(surf, font, "DevKit Toolbox", active, true, Icon::Command);

    draw_sidebar(surf, font, state, ptr, &col);
    draw_header(surf, font, state, ptr, &col);
    draw_toolbar(surf, font, state, ptr, &col);

    match state.tool {
        Tool::Json => draw_json_view(surf, font, state, &col),
        Tool::Base64 => draw_b64_view(surf, font, state, &col),
        Tool::UrlHex => draw_url_hex_view(surf, font, state, &col),
        Tool::Hash => draw_hash_view(surf, font, state, ptr, &col),
        Tool::Uuid => draw_uuid_view(surf, font, state, ptr, &col),
        Tool::Regex => draw_regex_view(surf, font, state, ptr, &col),
        Tool::Jwt => draw_jwt_view(surf, font, state, &col),
        Tool::Time => draw_time_view(surf, font, state, ptr, &col),
    }

    draw_statusbar(surf, font, state, &col);
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    ptr: PointerUi,
    col: &Colors,
) {
    let sb = Layout::sidebar_rect();
    surf.fill_rect(sb, col.bar);
    surf.fill_rect(Rect::new(sb.right - 1, sb.top, sb.right, sb.bottom), col.line);

    // Brand card
    let brand_rect = Rect::from_xywh(10, 40, 152, 44);
    surf.fill_rounded_rect(brand_rect, 7, col.raised);
    surf.draw_rounded_outline(brand_rect, 7, col.line);

    let emblem = Rect::from_xywh(18, 48, 28, 28);
    surf.fill_rounded_rect(emblem, 6, col.selection);
    let ew = fonts::text_width(Weight::Bold, 12, "</>");
    let ex = emblem.left + ((emblem.width() - ew) / 2).max(1);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        ex,
        emblem.top + 6,
        "</>",
        col.on_selection,
        emblem,
    );
    fonts::draw_text(surf, font, Weight::Bold, 14, 53, 44, "DevKit", col.text, brand_rect);
    fonts::draw_text(surf, font, Weight::Regular, 12, 53, 62, "8 Offline Tools", col.muted, brand_rect);

    // Section heading
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        14,
        92,
        "UTILITIES",
        col.muted,
        sb,
    );

    for tool in Tool::ALL {
        let r = Layout::nav_rect(tool);
        let selected = state.tool == tool;
        let hovered = ptr.hover == Some(HitTarget::Nav(tool));
        let pressed = ptr.pressed == Some(HitTarget::Nav(tool));

        let bg = if selected {
            col.selection
        } else if pressed {
            col.raised
        } else if hovered {
            col.hover_bg
        } else {
            col.bar
        };
        if selected || hovered || pressed {
            surf.fill_rounded_rect(r, 6, bg);
        }
        if selected {
            // Crisp left indicator bar
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 2, r.top + 7, 3, r.height() - 14), 1, col.on_selection);
        } else if hovered {
            surf.draw_rounded_outline(r, 6, col.line);
        }

        // Compact tool badge pill
        let badge_r = Rect::from_xywh(r.left + 9, r.top + 9, 26, 24);
        let badge_bg = if selected { col.on_selection } else { col.inset };
        let badge_fg = if selected { col.selection } else { col.accent };
        surf.fill_rounded_rect(badge_r, 5, badge_bg);
        let bw = fonts::text_width(Weight::Bold, 12, tool.badge());
        let bx = badge_r.left + ((badge_r.width() - bw) / 2).max(1);
        fonts::draw_text(surf, font, Weight::Bold, 12, bx, badge_r.top + 4, tool.badge(), badge_fg, badge_r);

        let title_fg = if selected { col.on_selection } else { col.text };
        let sub_fg = if selected { col.on_selection } else { col.muted };
        let text_clip = Rect::new(r.left + 40, r.top + 2, r.right - 4, r.bottom - 2);
        fonts::draw_text(surf, font, Weight::Bold, 14, r.left + 41, r.top + 4, tool.nav_title(), title_fg, text_clip);
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 41, r.top + 22, tool.nav_sub(), sub_fg, text_clip);
    }

    // Bottom shortcut hint card
    let hint = Rect::from_xywh(10, 486, 152, 40);
    surf.fill_rounded_rect(hint, 6, col.inset);
    surf.draw_rounded_outline(hint, 6, col.line);
    fonts::draw_text(surf, font, Weight::Bold, 12, hint.left + 8, hint.top + 4, "Alt+1..8  Tools", col.accent, hint);
    fonts::draw_text(surf, font, Weight::Regular, 12, hint.left + 8, hint.top + 21, "^C/V Clip  ^S Save", col.muted, hint);
}

fn draw_header(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    ptr: PointerUi,
    col: &Colors,
) {
    let hdr = Layout::header_rect();
    surf.fill_rect(hdr, col.surface);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), col.line);

    let title_clip = Rect::new(184, 34, 560, 76);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        16,
        184,
        37,
        state.tool.header_title(),
        col.text,
        title_clip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        184,
        58,
        state.tool.header_sub(),
        col.muted,
        title_clip,
    );

    // Preset pills on the right
    let presets = state.tool.presets();
    for (idx, label) in presets.iter().enumerate() {
        let r = Layout::preset_rect(idx);
        let hovered = ptr.hover == Some(HitTarget::Preset(idx));
        let pressed = ptr.pressed == Some(HitTarget::Preset(idx));
        let bg = if pressed {
            col.selection
        } else if hovered {
            col.hover_bg
        } else {
            col.raised
        };
        let fg = if pressed { col.on_selection } else { col.text };
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, if hovered { col.accent } else { col.line });
        let w = fonts::text_width(Weight::Regular, 12, label);
        let tx = r.left + ((r.width() - w) / 2).max(2);
        fonts::draw_text(surf, font, Weight::Regular, 12, tx, r.top + 4, label, fg, r);
    }
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    ptr: PointerUi,
    col: &Colors,
) {
    for btn in state.toolbar_buttons() {
        draw_tool_button(surf, font, &btn, ptr, col);
    }
}

fn draw_tool_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    btn: &ToolbarButton,
    ptr: PointerUi,
    col: &Colors,
) {
    let hovered = ptr.hover == Some(HitTarget::Toolbar(btn.action));
    let pressed = ptr.pressed == Some(HitTarget::Toolbar(btn.action));

    let (bg, border, fg) = if btn.active || pressed {
        (col.selection, col.accent, col.on_selection)
    } else if btn.primary {
        if hovered {
            (col.selection, col.accent, col.on_selection)
        } else {
            (col.raised, col.accent, col.accent)
        }
    } else if hovered {
        (col.hover_bg, col.accent, col.text)
    } else {
        (col.raised, col.line, col.text)
    };

    surf.fill_rounded_rect(btn.rect, 5, bg);
    surf.draw_rounded_outline(btn.rect, 5, border);
    let weight = if btn.active || btn.primary { Weight::Bold } else { Weight::Regular };
    let w = fonts::text_width(weight, 12, btn.label);
    let tx = btn.rect.left + ((btn.rect.width() - w) / 2).max(2);
    let ty = btn.rect.top + (btn.rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, 12, tx, ty, btn.label, fg, btn.rect);
}

fn draw_card_frame(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    title: &str,
    right_hint: &str,
    focused: bool,
    col: &Colors,
) -> Rect {
    surf.fill_rounded_rect(rect, 6, col.inset);
    let hdr = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.top + 22);
    surf.fill_rect(hdr, col.card_hdr);
    surf.fill_rect(Rect::new(rect.left + 1, rect.top + 22, rect.right - 1, rect.top + 23), col.line);
    if focused {
        surf.fill_rect(Rect::new(rect.left + 6, rect.top + 1, rect.right - 6, rect.top + 3), col.accent);
    }
    surf.draw_rounded_outline(rect, 6, if focused { col.accent } else { col.line });

    fonts::draw_text(surf, font, Weight::Bold, 12, rect.left + 9, rect.top + 3, title, col.accent, hdr);
    if !right_hint.is_empty() {
        let rw = fonts::text_width(Weight::Regular, 12, right_hint);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            (rect.right - rw - 9).max(rect.left + 120),
            rect.top + 3,
            right_hint,
            col.muted,
            hdr,
        );
    }
    Rect::new(rect.left + 4, rect.top + 24, rect.right - 4, rect.bottom - 3)
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    h: i32,
    text: &str,
    bg: Color,
    fg: Color,
    clip: Rect,
) -> i32 {
    let tw = fonts::text_width(Weight::Bold, 12, text);
    let w = tw + 14;
    let r = Rect::from_xywh(x, y, w, h).intersect(clip);
    if !r.is_empty() {
        surf.fill_rounded_rect(r, 4, bg);
        fonts::draw_text(surf, font, Weight::Bold, 12, x + 7, y + (h - FONT_H) / 2, text, fg, r);
    }
    x + w + 8
}

/// Editable monospace textbox with line-number gutter, horizontal cursor follow, and caret.
fn draw_editable_textbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    body: Rect,
    tb: &TextBox,
    focused: bool,
    show_line_nums: bool,
    col: &Colors,
) {
    let gutter_w = if show_line_nums { GUTTER_W } else { 4 };
    if show_line_nums {
        surf.fill_rect(Rect::new(body.left, body.top, body.left + gutter_w - 2, body.bottom), col.bar);
        surf.fill_rect(Rect::new(body.left + gutter_w - 2, body.top, body.left + gutter_w - 1, body.bottom), col.line);
    }

    let text_x = body.left + gutter_w + 4;
    let text_clip = Rect::new(text_x, body.top, body.right - 8, body.bottom);
    let line_h = 17;
    let vis_rows = ((body.height() - 2) / line_h).max(1) as usize;
    let vis_cols = ((text_clip.width()) / FONT_W).max(1) as usize;

    let lines: Vec<&str> = tb.text.split('\n').collect();
    let (cur_line, cur_col) = tb.cursor_line_col();

    for row in 0..vis_rows {
        let li = tb.scroll_y + row;
        if li >= lines.len() {
            break;
        }
        let py = body.top + 2 + (row as i32) * line_h;
        if show_line_nums {
            let num = format!("{:>3}", li + 1);
            let nfg = if focused && li == cur_line { col.accent } else { col.muted };
            surf.draw_text_8x16(font, body.left + 2, py, &num, nfg, None, body);
        }
        let line_str = lines[li];
        let h_scroll = if focused && li == cur_line && cur_col + 2 > vis_cols {
            cur_col + 2 - vis_cols
        } else {
            0
        };
        let visible_slice = slice_chars(line_str, h_scroll, vis_cols + 1);
        surf.draw_text_8x16(font, text_x, py, visible_slice, col.text, None, text_clip);

        if focused && li == cur_line {
            let cx = text_x + ((cur_col.saturating_sub(h_scroll)) as i32) * FONT_W;
            if cx >= text_clip.left && cx < text_clip.right {
                surf.fill_rect(Rect::from_xywh(cx, py, 2, FONT_H), col.accent);
            }
        }
    }

    draw_scrollbar(surf, body, lines.len(), vis_rows, tb.scroll_y, col);
}

fn draw_single_line_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    tb: &TextBox,
    placeholder: &str,
    focused: bool,
    col: &Colors,
) {
    surf.fill_rounded_rect(rect, 5, col.inset);
    surf.draw_rounded_outline(rect, 5, if focused { col.accent } else { col.line });
    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let vis_cols = (inner.width() / FONT_W).max(1) as usize;

    if tb.text.is_empty() && !focused {
        surf.draw_text_8x16(font, inner.left, ty, placeholder, col.muted, None, inner);
        return;
    }
    let (_, cur_col) = tb.cursor_line_col();
    let h_scroll = if focused && cur_col + 2 > vis_cols {
        cur_col + 2 - vis_cols
    } else {
        0
    };
    let slice = slice_chars(&tb.text, h_scroll, vis_cols + 1);
    surf.draw_text_8x16(font, inner.left, ty, slice, col.text, None, inner);
    if focused {
        let cx = inner.left + ((cur_col.saturating_sub(h_scroll)) as i32) * FONT_W;
        if cx >= inner.left && cx < inner.right {
            surf.fill_rect(Rect::from_xywh(cx, ty, 2, FONT_H), col.accent);
        }
    }
}

fn draw_scrollbar(
    surf: &mut SurfaceMut<'_>,
    body: Rect,
    total_lines: usize,
    vis_rows: usize,
    scroll_y: usize,
    col: &Colors,
) {
    if total_lines <= vis_rows {
        return;
    }
    let track = Rect::new(body.right - 5, body.top + 2, body.right - 1, body.bottom - 2);
    let th = track.height().max(1);
    let thumb_h = ((th as usize * vis_rows) / total_lines).max(16) as i32;
    let max_scroll = total_lines.saturating_sub(vis_rows).max(1);
    let travel = (th - thumb_h).max(0);
    let thumb_y = track.top + ((travel as usize * scroll_y.min(max_scroll)) / max_scroll) as i32;
    surf.fill_rounded_rect(Rect::from_xywh(track.left, thumb_y, 4, thumb_h), 2, col.line);
}

fn slice_chars(s: &str, start_char: usize, max_chars: usize) -> &str {
    let mut start_byte = s.len();
    let mut end_byte = s.len();
    for (ci, (bi, _)) in s.char_indices().enumerate() {
        if ci == start_char {
            start_byte = bi;
        }
        if ci == start_char + max_chars {
            end_byte = bi;
            break;
        }
    }
    if start_byte >= end_byte { "" } else { &s[start_byte..end_byte] }
}

fn draw_json_colored_lines(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    body: Rect,
    text: &str,
    scroll_y: usize,
    show_line_nums: bool,
    col: &Colors,
) {
    let gutter_w = if show_line_nums { GUTTER_W } else { 4 };
    if show_line_nums {
        surf.fill_rect(Rect::new(body.left, body.top, body.left + gutter_w - 2, body.bottom), col.bar);
        surf.fill_rect(Rect::new(body.left + gutter_w - 2, body.top, body.left + gutter_w - 1, body.bottom), col.line);
    }
    let text_x = body.left + gutter_w + 4;
    let text_clip = Rect::new(text_x, body.top, body.right - 8, body.bottom);
    let line_h = 17;
    let vis_rows = ((body.height() - 2) / line_h).max(1) as usize;
    let lines: Vec<&str> = text.split('\n').collect();

    for row in 0..vis_rows {
        let li = scroll_y + row;
        if li >= lines.len() {
            break;
        }
        let py = body.top + 2 + (row as i32) * line_h;
        if show_line_nums {
            let num = format!("{:>3}", li + 1);
            surf.draw_text_8x16(font, body.left + 2, py, &num, col.muted, None, body);
        }
        let line = lines[li];
        let mut cx = text_x;
        for sp in tokenize_json_line(line) {
            let seg = &line[sp.start..sp.end];
            let fg = match sp.kind {
                JsonTokKind::Key => col.key_fg,
                JsonTokKind::Str => col.str_fg,
                JsonTokKind::Number => col.num_fg,
                JsonTokKind::Keyword => col.kw_fg,
                JsonTokKind::Punct => col.muted,
                JsonTokKind::Plain => col.text,
            };
            surf.draw_text_8x16(font, cx, py, seg, fg, None, text_clip);
            cx += (seg.chars().count() as i32) * FONT_W;
            if cx >= text_clip.right {
                break;
            }
        }
    }
    draw_scrollbar(surf, body, lines.len(), vis_rows, scroll_y, col);
}

fn wrap_monospace_lines(text: &str, max_cols: usize) -> Vec<String> {
    let cols = max_cols.max(8);
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut count = 0usize;
        for ch in raw_line.chars() {
            cur.push(ch);
            count += 1;
            if count >= cols {
                out.push(cur);
                cur = String::new();
                count = 0;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 1. JSON Studio View
// ---------------------------------------------------------------------------

fn draw_json_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    col: &Colors,
) {
    let in_rect = Layout::json_input_rect();
    let in_body = draw_card_frame(
        surf,
        font,
        in_rect,
        "INPUT JSON",
        &format!("{} B", state.json_input.text.len()),
        state.focus == FocusField::PrimaryInput,
        col,
    );
    draw_editable_textbox(
        surf,
        font,
        in_body,
        &state.json_input,
        state.focus == FocusField::PrimaryInput,
        true,
        col,
    );

    // Middle stats / validation strip
    let st = Layout::json_stats_rect();
    surf.fill_rounded_rect(st, 5, col.raised);
    surf.draw_rounded_outline(st, 5, col.line);
    if let Some(ref err) = state.json_error {
        let nx = draw_pill(surf, font, st.left + 5, st.top + 3, 18, "INVALID", col.err_bg, col.err_fg, st);
        fonts::draw_text(surf, font, Weight::Regular, 12, nx, st.top + 4, err, col.err_fg, st);
    } else if let Some(ref stats) = state.json_stats {
        let nx = draw_pill(surf, font, st.left + 5, st.top + 3, 18, "VALID JSON", col.ok_bg, col.ok_fg, st);
        let summary = format!(
            "{}  |  {} keys  |  {} array items  |  Depth {}  |  {} B -> {} B",
            stats.root_kind,
            stats.object_keys,
            stats.array_items,
            stats.max_depth,
            state.json_input.text.len(),
            state.json_output.len()
        );
        fonts::draw_text(surf, font, Weight::Regular, 12, nx, st.top + 4, &summary, col.text, st);
    }

    // Syntax-highlighted output card
    let out_rect = Layout::json_output_rect();
    let out_body = draw_card_frame(
        surf,
        font,
        out_rect,
        "FORMATTED OUTPUT (SYNTAX HIGHLIGHTED)",
        &format!("{} lines", state.json_output.lines().count()),
        false,
        col,
    );
    if let Some(ref err) = state.json_error {
        fonts::draw_text(surf, font, Weight::Bold, 14, out_body.left + 10, out_body.top + 10, "Parse Error", col.err_fg, out_body);
        fonts::draw_text(surf, font, Weight::Regular, 14, out_body.left + 10, out_body.top + 32, err, col.text, out_body);
    } else {
        draw_json_colored_lines(surf, font, out_body, &state.json_output, state.json_out_scroll, true, col);
    }
}

// ---------------------------------------------------------------------------
// 2. Base64 Codec View
// ---------------------------------------------------------------------------

fn draw_b64_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    col: &Colors,
) {
    let in_rect = Layout::b64_input_rect();
    let in_title = if state.b64_encode_mode { "PLAIN TEXT INPUT" } else { "BASE64 INPUT" };
    let in_body = draw_card_frame(
        surf,
        font,
        in_rect,
        in_title,
        &format!("{} bytes", state.b64_input.text.len()),
        state.focus == FocusField::PrimaryInput,
        col,
    );
    draw_editable_textbox(
        surf,
        font,
        in_body,
        &state.b64_input,
        state.focus == FocusField::PrimaryInput,
        true,
        col,
    );

    let st = Layout::b64_stats_rect();
    surf.fill_rounded_rect(st, 5, col.raised);
    surf.draw_rounded_outline(st, 5, col.line);
    if let Some(ref err) = state.b64_error {
        let nx = draw_pill(surf, font, st.left + 5, st.top + 3, 18, "DECODE ERR", col.err_bg, col.err_fg, st);
        fonts::draw_text(surf, font, Weight::Regular, 12, nx, st.top + 4, err, col.err_fg, st);
    } else {
        let badge = if state.b64_encode_mode { "ENCODED" } else { "DECODED" };
        let nx = draw_pill(surf, font, st.left + 5, st.top + 3, 18, badge, col.ok_bg, col.ok_fg, st);
        let alpha = if state.b64_url_safe { "RFC 4648 URL-Safe (-_)" } else { "RFC 4648 Standard (+/=)" };
        let info = format!(
            "{alpha}  |  Input {} B -> Output {} B",
            state.b64_input.text.len(),
            state.b64_output.len()
        );
        fonts::draw_text(surf, font, Weight::Regular, 12, nx, st.top + 4, &info, col.text, st);
    }

    let out_rect = Layout::b64_output_rect();
    let out_title = if state.b64_encode_mode { "BASE64 OUTPUT" } else { "DECODED OUTPUT" };
    let out_body = draw_card_frame(surf, font, out_rect, out_title, "Auto-wrapped", false, col);
    if let Some(ref err) = state.b64_error {
        fonts::draw_text(surf, font, Weight::Regular, 14, out_body.left + 10, out_body.top + 10, err, col.err_fg, out_body);
    } else {
        let cols = ((out_body.width() - 18) / FONT_W).max(16) as usize;
        let lines = wrap_monospace_lines(&state.b64_output, cols);
        let vis_rows = ((out_body.height() - 4) / 18).max(1) as usize;
        for row in 0..vis_rows {
            let li = state.b64_out_scroll + row;
            if li >= lines.len() {
                break;
            }
            let py = out_body.top + 4 + (row as i32) * 18;
            surf.draw_text_8x16(font, out_body.left + 8, py, &lines[li], col.str_fg, None, out_body);
        }
        draw_scrollbar(surf, out_body, lines.len(), vis_rows, state.b64_out_scroll, col);
    }
}

// ---------------------------------------------------------------------------
// 3. URL & Hex Codec View
// ---------------------------------------------------------------------------

fn draw_url_hex_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    col: &Colors,
) {
    let in_rect = Layout::url_input_rect();
    let in_body = draw_card_frame(
        surf,
        font,
        in_rect,
        "SOURCE INPUT",
        &format!("{} bytes", state.url_input.text.len()),
        state.focus == FocusField::PrimaryInput,
        col,
    );
    draw_editable_textbox(
        surf,
        font,
        in_body,
        &state.url_input,
        state.focus == FocusField::PrimaryInput,
        true,
        col,
    );

    let st = Layout::url_stats_rect();
    surf.fill_rounded_rect(st, 5, col.raised);
    surf.draw_rounded_outline(st, 5, col.line);
    let mode_lbl = match state.url_mode {
        UrlHexMode::UrlEncode => "URL ENCODE",
        UrlHexMode::UrlDecode => "URL DECODE",
        UrlHexMode::HexEncode => "HEX ENCODE",
        UrlHexMode::HexDecode => "HEX DECODE",
    };
    if let Some(ref err) = state.url_error {
        let nx = draw_pill(surf, font, st.left + 5, st.top + 3, 18, "ERROR", col.err_bg, col.err_fg, st);
        fonts::draw_text(surf, font, Weight::Regular, 12, nx, st.top + 4, err, col.err_fg, st);
    } else {
        let nx = draw_pill(surf, font, st.left + 5, st.top + 3, 18, mode_lbl, col.ok_bg, col.ok_fg, st);
        let info = format!(
            "In: {} B  ->  Out: {} B  |  Query params: {}",
            state.url_input.text.len(),
            state.url_output.len(),
            state.url_query_params.len()
        );
        fonts::draw_text(surf, font, Weight::Regular, 12, nx, st.top + 4, &info, col.text, st);
    }

    let out_rect = Layout::url_output_rect();
    let out_body = draw_card_frame(surf, font, out_rect, "CONVERTED RESULT", "", false, col);
    if let Some(ref err) = state.url_error {
        fonts::draw_text(surf, font, Weight::Regular, 14, out_body.left + 10, out_body.top + 10, err, col.err_fg, out_body);
    } else {
        let cols = ((out_body.width() - 18) / FONT_W).max(16) as usize;
        let lines = wrap_monospace_lines(&state.url_output, cols);
        for (row, line) in lines.iter().take(4).enumerate() {
            surf.draw_text_8x16(font, out_body.left + 8, out_body.top + 4 + (row as i32) * 18, line, col.key_fg, None, out_body);
        }
    }

    // Bottom inspector card: Query Parameters (URL modes) or 16-byte Hex/ASCII Dump (Hex modes)
    let insp_rect = Layout::url_inspector_rect();
    let is_hex = matches!(state.url_mode, UrlHexMode::HexEncode | UrlHexMode::HexDecode);
    if is_hex || state.url_query_params.is_empty() {
        let insp_body = draw_card_frame(
            surf,
            font,
            insp_rect,
            "16-BYTE HEX + ASCII INSPECTOR",
            "Offset | Hex Bytes | ASCII",
            false,
            col,
        );
        let lines: Vec<&str> = state.hex_dump.lines().collect();
        for (row, line) in lines.iter().skip(state.url_out_scroll).take(4).enumerate() {
            surf.draw_text_8x16(
                font,
                insp_body.left + 8,
                insp_body.top + 4 + (row as i32) * 18,
                line,
                col.num_fg,
                None,
                insp_body,
            );
        }
    } else {
        let insp_body = draw_card_frame(
            surf,
            font,
            insp_rect,
            "PARSED URL QUERY PARAMETERS",
            &format!("{} pairs", state.url_query_params.len()),
            false,
            col,
        );
        for (row, (k, v)) in state.url_query_params.iter().take(4).enumerate() {
            let py = insp_body.top + 2 + (row as i32) * 21;
            let pill_h = 20;
            let k_rect = Rect::from_xywh(insp_body.left + 8, py, 160, pill_h);
            let v_rect = Rect::from_xywh(insp_body.left + 178, py, insp_body.width() - 186, pill_h);
            let ty = py + (pill_h - FONT_H) / 2;
            surf.fill_rounded_rect(k_rect, 4, col.raised);
            fonts::draw_text(surf, font, Weight::Bold, 12, k_rect.left + 8, ty, k, col.key_fg, k_rect);
            fonts::draw_text(surf, font, Weight::Regular, 12, v_rect.left, ty, v, col.str_fg, v_rect);
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Hash & Checksum View
// ---------------------------------------------------------------------------

fn draw_hash_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    ptr: PointerUi,
    col: &Colors,
) {
    let in_rect = Layout::hash_input_rect();
    let in_body = draw_card_frame(
        surf,
        font,
        in_rect,
        "MESSAGE TO HASH (LIVE UTF-8 BYTES)",
        &format!("{} bytes", state.hash_input.text.len()),
        state.focus == FocusField::PrimaryInput,
        col,
    );
    draw_editable_textbox(
        surf,
        font,
        in_body,
        &state.hash_input,
        state.focus == FocusField::PrimaryInput,
        false,
        col,
    );

    // Checksum verify bar
    let lbl_clip = Rect::from_xywh(184, 240, 58, 32);
    fonts::draw_text(surf, font, Weight::Bold, 12, 186, 248, "Verify:", col.muted, lbl_clip);
    draw_single_line_input(
        surf,
        font,
        Layout::hash_verify_input_rect(),
        &state.hash_verify,
        "Paste expected digest to verify...",
        state.focus == FocusField::SecondaryInput,
        col,
    );

    let badge_r = Layout::hash_verify_badge_rect();
    if state.hash_verify.text.trim().is_empty() {
        surf.fill_rounded_rect(badge_r, 5, col.raised);
        surf.draw_rounded_outline(badge_r, 5, col.line);
        let msg = "Live Ready";
        let w = fonts::text_width(Weight::Regular, 12, msg);
        fonts::draw_text(surf, font, Weight::Regular, 12, badge_r.left + (badge_r.width() - w) / 2, badge_r.top + 8, msg, col.muted, badge_r);
    } else if let Some(algo) = state.hashes.match_expected(&state.hash_verify.text) {
        surf.fill_rounded_rect(badge_r, 5, col.ok_bg);
        surf.draw_rounded_outline(badge_r, 5, col.ok_fg);
        let msg = format!("MATCH {algo}");
        let w = fonts::text_width(Weight::Bold, 12, &msg);
        fonts::draw_text(surf, font, Weight::Bold, 12, badge_r.left + ((badge_r.width() - w) / 2).max(2), badge_r.top + 8, &msg, col.ok_fg, badge_r);
    } else {
        surf.fill_rounded_rect(badge_r, 5, col.err_bg);
        surf.draw_rounded_outline(badge_r, 5, col.err_fg);
        let msg = "NO MATCH";
        let w = fonts::text_width(Weight::Bold, 12, msg);
        fonts::draw_text(surf, font, Weight::Bold, 12, badge_r.left + (badge_r.width() - w) / 2, badge_r.top + 8, msg, col.err_fg, badge_r);
    }

    // 6 Clickable Hash Digest Cards (full 64-char SHA-256 visible with zero clipping!)
    let rows = state.hashes.rows();
    for (i, (name, bits, digest)) in rows.iter().enumerate() {
        let r = Layout::hash_row_rect(i);
        let hovered = ptr.hover == Some(HitTarget::HashRow(i));
        let pressed = ptr.pressed == Some(HitTarget::HashRow(i));
        let matched = state.hashes.match_expected(&state.hash_verify.text) == Some(*name);

        let bg = if pressed {
            col.selection
        } else if matched {
            col.ok_bg
        } else if hovered {
            col.hover_bg
        } else {
            col.inset
        };
        let border = if matched {
            col.ok_fg
        } else if hovered || pressed {
            col.accent
        } else {
            col.line
        };
        surf.fill_rounded_rect(r, 6, bg);
        surf.draw_rounded_outline(r, 6, border);

        let name_fg = if pressed { col.on_selection } else if i == 0 { col.accent } else { col.key_fg };
        let meta_fg = if pressed { col.on_selection } else { col.muted };
        let val_fg = if pressed { col.on_selection } else if matched { col.ok_fg } else { col.text };

        fonts::draw_text(surf, font, Weight::Bold, 12, r.left + 10, r.top + 2, name, name_fg, r);
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 88, r.top + 2, bits, meta_fg, r);

        let copy_hint = if hovered { "Click to Copy" } else { "Copy" };
        let cw = fonts::text_width(Weight::Regular, 12, copy_hint);
        fonts::draw_text(surf, font, Weight::Regular, 12, r.right - cw - 10, r.top + 2, copy_hint, meta_fg, r);

        let val_clip = Rect::new(r.left + 10, r.top + 17, r.right - 10, r.bottom - 1);
        surf.draw_text_8x16(font, r.left + 10, r.top + 18, digest, val_fg, None, val_clip);
    }
}

// ---------------------------------------------------------------------------
// 5. UUID v4 Generator & Inspector View
// ---------------------------------------------------------------------------

fn draw_uuid_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    ptr: PointerUi,
    col: &Colors,
) {
    let spot = Layout::uuid_spotlight_rect();
    surf.fill_rounded_rect(spot, 7, col.raised);
    surf.draw_rounded_outline(spot, 7, col.accent);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        spot.left + 12,
        spot.top + 6,
        "SELECTED UUID v4 INSPECTOR",
        col.accent,
        spot,
    );

    let sel_str = state
        .formatted_uuid(state.uuid_selected)
        .unwrap_or_else(|| String::from("(none)"));
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        20,
        spot.left + 12,
        spot.top + 26,
        &sel_str,
        col.text,
        spot,
    );
    let meta = state.uuid_inspector_summary();
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        spot.left + 12,
        spot.top + 54,
        &meta,
        col.muted,
        spot,
    );

    let list_r = Layout::uuid_list_rect();
    let _body = draw_card_frame(
        surf,
        font,
        list_r,
        "GENERATED BATCH (CLICK ANY ROW TO SELECT & COPY)",
        &format!("{} item(s)", state.uuids.len()),
        false,
        col,
    );

    for i in 0..state.uuids.len().min(10) {
        let r = Layout::uuid_row_rect(i);
        let selected = i == state.uuid_selected;
        let hovered = ptr.hover == Some(HitTarget::UuidRow(i));
        let bg = if selected {
            col.selection
        } else if hovered {
            col.hover_bg
        } else if i % 2 == 0 {
            col.inset
        } else {
            col.bar
        };
        surf.fill_rounded_rect(r, 5, bg);
        if selected || hovered {
            surf.draw_rounded_outline(r, 5, col.accent);
        }

        let idx_str = format!("#{:02}", i + 1);
        let fg = if selected { col.on_selection } else { col.text };
        let sub_fg = if selected { col.on_selection } else { col.muted };
        surf.draw_text_8x16(font, r.left + 10, r.top + 5, &idx_str, sub_fg, None, r);
        if let Some(u) = state.formatted_uuid(i) {
            surf.draw_text_8x16(font, r.left + 48, r.top + 5, &u, fg, None, r);
        }
        let tag = if selected { "Selected / Copy" } else { "Copy" };
        let tw = fonts::text_width(Weight::Regular, 12, tag);
        fonts::draw_text(surf, font, Weight::Regular, 12, r.right - tw - 10, r.top + 5, tag, sub_fg, r);
    }
}

// ---------------------------------------------------------------------------
// 6. Regex Tester View
// ---------------------------------------------------------------------------

fn draw_regex_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    ptr: PointerUi,
    col: &Colors,
) {
    let pat_r = Layout::regex_pattern_rect();
    let pat_focused = state.focus == FocusField::PrimaryInput;
    surf.fill_rounded_rect(pat_r, 6, col.inset);
    surf.draw_rounded_outline(pat_r, 6, if pat_focused { col.accent } else { col.line });

    // Leading slash
    surf.draw_text_8x16(font, pat_r.left + 8, pat_r.top + 9, "/", col.accent, None, pat_r);
    let inner = Rect::new(pat_r.left + 20, pat_r.top + 4, pat_r.right - 104, pat_r.bottom - 4);
    let ty = pat_r.top + 9;
    let vis_cols = (inner.width() / FONT_W).max(1) as usize;
    let (_, cur_col) = state.regex_pattern.cursor_line_col();
    let h_scroll = if pat_focused && cur_col + 2 > vis_cols {
        cur_col + 2 - vis_cols
    } else {
        0
    };
    let pat_slice = slice_chars(&state.regex_pattern.text, h_scroll, vis_cols + 1);
    surf.draw_text_8x16(font, inner.left, ty, pat_slice, col.num_fg, None, inner);
    if pat_focused {
        let cx = inner.left + ((cur_col.saturating_sub(h_scroll)) as i32) * FONT_W;
        if cx >= inner.left && cx < inner.right {
            surf.fill_rect(Rect::from_xywh(cx, ty, 2, FONT_H), col.accent);
        }
    }

    // Trailing flags & match count pill
    let flag_str = format!(
        "/{}{}{}",
        if state.regex_flags.ignore_case { "i" } else { "" },
        if state.regex_flags.multiline { "m" } else { "" },
        if state.regex_flags.global { "g" } else { "" }
    );
    surf.draw_text_8x16(font, pat_r.right - 100, ty, &flag_str, col.accent, None, pat_r);
    let badge_r = Rect::new(pat_r.right - 64, pat_r.top + 6, pat_r.right - 6, pat_r.bottom - 6);
    if state.regex_error.is_some() {
        surf.fill_rounded_rect(badge_r, 4, col.err_bg);
        fonts::draw_text(surf, font, Weight::Bold, 12, badge_r.left + 8, badge_r.top + 3, "ERROR", col.err_fg, badge_r);
    } else {
        let lbl = format!("{} hits", state.regex_matches.len());
        let bg = if state.regex_matches.is_empty() { col.raised } else { col.ok_bg };
        let fg = if state.regex_matches.is_empty() { col.muted } else { col.ok_fg };
        surf.fill_rounded_rect(badge_r, 4, bg);
        let w = fonts::text_width(Weight::Bold, 12, &lbl);
        fonts::draw_text(surf, font, Weight::Bold, 12, badge_r.left + ((badge_r.width() - w) / 2).max(2), badge_r.top + 3, &lbl, fg, badge_r);
    }

    // Test String Box with inline match highlights!
    let txt_r = Layout::regex_text_rect();
    let txt_focused = state.focus == FocusField::SecondaryInput;
    let txt_body = draw_card_frame(
        surf,
        font,
        txt_r,
        "TEST STRING (MATCHES HIGHLIGHTED)",
        "Click to edit text",
        txt_focused,
        col,
    );
    draw_regex_highlighted_textbox(surf, font, txt_body, state, txt_focused, col);

    // Matches & Capture Groups table
    let mat_r = Layout::regex_matches_rect();
    let mat_body = draw_card_frame(
        surf,
        font,
        mat_r,
        "MATCHES & CAPTURE GROUPS",
        if state.regex_error.is_some() { "Pattern error" } else { "Byte offsets & $1..$n" },
        false,
        col,
    );
    if let Some(ref err) = state.regex_error {
        fonts::draw_text(surf, font, Weight::Bold, 14, mat_body.left + 10, mat_body.top + 10, "Invalid Pattern", col.err_fg, mat_body);
        fonts::draw_text(surf, font, Weight::Regular, 14, mat_body.left + 10, mat_body.top + 32, err, col.text, mat_body);
    } else if state.regex_matches.is_empty() {
        fonts::draw_text(surf, font, Weight::Regular, 14, mat_body.left + 10, mat_body.top + 12, "No matches found in test string.", col.muted, mat_body);
    } else {
        // Table header
        let th_y = mat_body.top + 2;
        surf.fill_rect(Rect::new(mat_body.left, th_y, mat_body.right, th_y + 18), col.bar);
        fonts::draw_text(surf, font, Weight::Bold, 12, mat_body.left + 8, th_y + 1, "#", col.muted, mat_body);
        fonts::draw_text(surf, font, Weight::Bold, 12, mat_body.left + 40, th_y + 1, "Range", col.muted, mat_body);
        fonts::draw_text(surf, font, Weight::Bold, 12, mat_body.left + 116, th_y + 1, "Match", col.muted, mat_body);
        fonts::draw_text(surf, font, Weight::Bold, 12, mat_body.left + 320, th_y + 1, "Capture Groups", col.muted, mat_body);

        let vis_rows = ((mat_body.height() - 24) / 19).max(1).min(REGEX_VISIBLE_MATCH_ROWS as i32) as usize;
        for row in 0..vis_rows {
            let mi = state.regex_out_scroll + row;
            let Some(m) = state.regex_matches.get(mi) else { break };
            let row_rect = Layout::regex_match_row_rect(row);
            let py = row_rect.top + 1;
            let hovered = ptr.hover == Some(HitTarget::RegexMatchRow(row));
            let pressed = ptr.pressed == Some(HitTarget::RegexMatchRow(row));
            if pressed {
                surf.fill_rounded_rect(row_rect, 3, col.selection);
            } else if hovered {
                surf.fill_rounded_rect(row_rect, 3, col.hover_bg);
            } else if row % 2 == 1 {
                surf.fill_rect(row_rect, col.bar);
            }
            let num_fg = if pressed { col.on_selection } else { col.muted };
            let rng_fg = if pressed { col.on_selection } else { col.num_fg };
            let txt_fg = if pressed { col.on_selection } else { col.str_fg };
            let grp_fg = if pressed { col.on_selection } else { col.key_fg };
            let num_s = format!("{:>2}", mi + 1);
            let rng_s = format!("{}..{}", m.start, m.end);
            surf.draw_text_8x16(font, mat_body.left + 8, py, &num_s, num_fg, None, mat_body);
            surf.draw_text_8x16(font, mat_body.left + 40, py, &rng_s, rng_fg, None, Rect::new(mat_body.left + 40, py, mat_body.left + 112, py + 17));
            surf.draw_text_8x16(font, mat_body.left + 116, py, &m.text, txt_fg, None, Rect::new(mat_body.left + 116, py, mat_body.left + 314, py + 17));
            let grp_str = if m.groups.is_empty() {
                String::from("—")
            } else {
                let mut parts = Vec::new();
                for (gi, g) in m.groups.iter().enumerate() {
                    if let Some(val) = g {
                        parts.push(format!("${}={val}", gi + 1));
                    }
                }
                if parts.is_empty() { String::from("—") } else { parts.join("  ") }
            };
            surf.draw_text_8x16(font, mat_body.left + 320, py, &grp_str, grp_fg, None, Rect::new(mat_body.left + 320, py, mat_body.right - 8, py + 17));
        }
        draw_scrollbar(surf, mat_body, state.regex_matches.len(), vis_rows, state.regex_out_scroll, col);
    }
}

fn draw_regex_highlighted_textbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    body: Rect,
    state: &DevKitState,
    focused: bool,
    col: &Colors,
) {
    let tb = &state.regex_text;
    let gutter_w = GUTTER_W;
    surf.fill_rect(Rect::new(body.left, body.top, body.left + gutter_w - 2, body.bottom), col.bar);
    surf.fill_rect(Rect::new(body.left + gutter_w - 2, body.top, body.left + gutter_w - 1, body.bottom), col.line);

    let text_x = body.left + gutter_w + 4;
    let text_clip = Rect::new(text_x, body.top, body.right - 8, body.bottom);
    let line_h = 17;
    let vis_rows = ((body.height() - 2) / line_h).max(1) as usize;
    let (cur_line, cur_col) = tb.cursor_line_col();

    // Compute byte start/end for each line
    let mut line_spans: Vec<(usize, usize)> = Vec::new();
    let mut start = 0usize;
    for (i, b) in tb.text.bytes().enumerate() {
        if b == b'\n' {
            line_spans.push((start, i));
            start = i + 1;
        }
    }
    line_spans.push((start, tb.text.len()));

    for row in 0..vis_rows {
        let li = tb.scroll_y + row;
        let Some(&(ls, le)) = line_spans.get(li) else { break };
        let py = body.top + 2 + (row as i32) * line_h;
        let num = format!("{:>3}", li + 1);
        let nfg = if focused && li == cur_line { col.accent } else { col.muted };
        surf.draw_text_8x16(font, body.left + 2, py, &num, nfg, None, body);

        let line = &tb.text[ls..le];
        // Draw match highlights overlapping this line
        for m in &state.regex_matches {
            if m.end <= ls || m.start >= le || m.start == m.end {
                continue;
            }
            let hs = m.start.max(ls) - ls;
            let he = m.end.min(le) - ls;
            let c0 = line[..hs].chars().count() as i32;
            let c1 = line[..he].chars().count() as i32;
            let hr = Rect::new(text_x + c0 * FONT_W, py, text_x + c1 * FONT_W, py + FONT_H)
                .intersect(text_clip);
            if !hr.is_empty() {
                surf.fill_rounded_rect(hr, 2, col.match_bg);
            }
        }

        surf.draw_text_8x16(font, text_x, py, line, col.text, None, text_clip);
        if focused && li == cur_line {
            let cx = text_x + (cur_col as i32) * FONT_W;
            if cx >= text_clip.left && cx < text_clip.right {
                surf.fill_rect(Rect::from_xywh(cx, py, 2, FONT_H), col.accent);
            }
        }
    }
    draw_scrollbar(surf, body, line_spans.len(), vis_rows, tb.scroll_y, col);
}

// ---------------------------------------------------------------------------
// 7. JWT Inspector View
// ---------------------------------------------------------------------------

fn draw_jwt_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    col: &Colors,
) {
    // Encoded token card with rose.violet.sky segment coloring
    let in_r = Layout::jwt_input_rect();
    let focused = state.focus == FocusField::PrimaryInput;
    let in_body = draw_card_frame(
        surf,
        font,
        in_r,
        "ENCODED JWT (HEADER . PAYLOAD . SIGNATURE)",
        &format!("{} chars", state.jwt_input.text.len()),
        focused,
        col,
    );

    let max_cols = ((in_body.width() - 16) / FONT_W).max(16) as usize;
    let mut dot_count = 0usize;
    let mut col_idx = 0usize;
    let mut row_idx = 0usize;
    let max_rows = 3usize;
    let target_cursor = state.jwt_input.cursor.min(state.jwt_input.text.len());
    let mut caret_pos: Option<(i32, i32)> = None;
    for (bi, ch) in state.jwt_input.text.char_indices() {
        if caret_pos.is_none() && bi >= target_cursor && row_idx <= max_rows {
            caret_pos = Some((
                in_body.left + 8 + (col_idx as i32) * FONT_W,
                in_body.top + 2 + (row_idx as i32) * 16,
            ));
        }
        if ch == '\n' || ch == '\r' {
            continue;
        }
        if ch == '.' {
            dot_count += 1;
        }
        if row_idx <= max_rows {
            let fg = if ch == '.' {
                col.text
            } else {
                match dot_count {
                    0 => col.jwt_hdr,
                    1 => col.jwt_pay,
                    _ => col.jwt_sig,
                }
            };
            let px = in_body.left + 8 + (col_idx as i32) * FONT_W;
            let py = in_body.top + 2 + (row_idx as i32) * 16;
            let byte = if ch.is_ascii() { ch as u8 } else { b'?' };
            surf.draw_glyph_8x16(font, px, py, byte, fg, None, in_body);
        }
        col_idx += 1;
        if col_idx >= max_cols {
            col_idx = 0;
            row_idx += 1;
        }
    }
    if focused {
        let pos = caret_pos.or_else(|| {
            if row_idx <= max_rows {
                Some((
                    in_body.left + 8 + (col_idx as i32) * FONT_W,
                    in_body.top + 2 + (row_idx as i32) * 16,
                ))
            } else {
                None
            }
        });
        if let Some((cx, cy)) = pos {
            let caret = Rect::from_xywh(cx, cy, 2, FONT_H).intersect(in_body);
            if !caret.is_empty() {
                surf.fill_rect(caret, col.accent);
            }
        }
    }

    // Claims Summary Strip
    let cl_r = Layout::jwt_claims_rect();
    surf.fill_rounded_rect(cl_r, 6, col.raised);
    surf.draw_rounded_outline(cl_r, 6, col.line);

    match &state.jwt_decoded {
        Ok(jwt) => {
            let mut x = cl_r.left + 8;
            x = draw_pill(surf, font, x, cl_r.top + 6, 19, &format!("ALG: {}", jwt.alg), col.ok_bg, col.ok_fg, cl_r);
            x = draw_pill(surf, font, x, cl_r.top + 6, 19, &format!("TYP: {}", jwt.typ), col.inset, col.jwt_hdr, cl_r);
            if let Some(ref sub) = jwt.sub {
                x = draw_pill(surf, font, x, cl_r.top + 6, 19, &format!("SUB: {sub}"), col.inset, col.jwt_pay, cl_r);
            }
            if let Some(ref iss) = jwt.iss {
                let _ = draw_pill(surf, font, x, cl_r.top + 6, 19, &format!("ISS: {iss}"), col.inset, col.key_fg, cl_r);
            }
            let row2 = format!(
                "IAT: {}   |   EXP: {}   |   SIG: {} B ({})  [offline decode]",
                jwt.iat_human.as_deref().unwrap_or("—"),
                jwt.exp_human.as_deref().unwrap_or("—"),
                jwt.sig_bytes,
                jwt.sig_hex_preview
            );
            fonts::draw_text(surf, font, Weight::Regular, 12, cl_r.left + 10, cl_r.top + 31, &row2, col.muted, cl_r);

            let hdr_body = draw_card_frame(surf, font, Layout::jwt_header_rect(), "HEADER JSON", "JOSE", false, col);
            draw_json_colored_lines(surf, font, hdr_body, &jwt.header_pretty, 0, false, col);

            let pay_body = draw_card_frame(surf, font, Layout::jwt_payload_rect(), "PAYLOAD CLAIMS JSON", "Base64URL Decoded", false, col);
            draw_json_colored_lines(surf, font, pay_body, &jwt.payload_pretty, state.jwt_out_scroll, true, col);
        }
        Err(err) => {
            let nx = draw_pill(surf, font, cl_r.left + 8, cl_r.top + 16, 20, "INVALID JWT", col.err_bg, col.err_fg, cl_r);
            fonts::draw_text(surf, font, Weight::Regular, 12, nx, cl_r.top + 18, err, col.err_fg, cl_r);

            let hdr_body = draw_card_frame(surf, font, Layout::jwt_header_rect(), "HEADER JSON", "", false, col);
            fonts::draw_text(surf, font, Weight::Regular, 12, hdr_body.left + 10, hdr_body.top + 10, "Waiting for valid token...", col.muted, hdr_body);
            let pay_body = draw_card_frame(surf, font, Layout::jwt_payload_rect(), "PAYLOAD CLAIMS JSON", "", false, col);
            fonts::draw_text(surf, font, Weight::Regular, 12, pay_body.left + 10, pay_body.top + 10, err, col.err_fg, pay_body);
        }
    }
}

// ---------------------------------------------------------------------------
// 8. Timestamp Converter View
// ---------------------------------------------------------------------------

fn draw_time_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    ptr: PointerUi,
    col: &Colors,
) {
    draw_single_line_input(
        surf,
        font,
        Layout::time_input_rect(),
        &state.time_input,
        "Unix epoch (sec / ms), 0xHex, or YYYY-MM-DDTHH:MM:SSZ",
        state.focus == FocusField::PrimaryInput,
        col,
    );

    let det_r = Layout::time_detected_rect();
    match &state.time_report {
        Ok(rep) => {
            surf.fill_rounded_rect(det_r, 5, col.ok_bg);
            surf.draw_rounded_outline(det_r, 5, col.ok_fg);
            let w = fonts::text_width(Weight::Bold, 12, rep.detected_kind);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                det_r.left + ((det_r.width() - w) / 2).max(4),
                det_r.top + 11,
                rep.detected_kind,
                col.ok_fg,
                det_r,
            );

            for i in 0..8 {
                let Some((label, val)) = state.time_card_value(i) else { continue };
                let r = Layout::time_card_rect(i);
                let hovered = ptr.hover == Some(HitTarget::TimeCard(i));
                let pressed = ptr.pressed == Some(HitTarget::TimeCard(i));
                let bg = if pressed {
                    col.selection
                } else if hovered {
                    col.hover_bg
                } else {
                    col.inset
                };
                let border = if hovered || pressed { col.accent } else { col.line };
                surf.fill_rounded_rect(r, 7, bg);
                surf.draw_rounded_outline(r, 7, border);

                let lbl_fg = if pressed { col.on_selection } else { col.accent };
                let val_fg = if pressed { col.on_selection } else { col.text };
                let sub_fg = if pressed { col.on_selection } else { col.muted };

                fonts::draw_text(surf, font, Weight::Bold, 12, r.left + 12, r.top + 10, label, lbl_fg, r);
                let hint = if hovered { "Click to Copy" } else { "Copy" };
                let hw = fonts::text_width(Weight::Regular, 12, hint);
                fonts::draw_text(surf, font, Weight::Regular, 12, r.right - hw - 10, r.top + 10, hint, sub_fg, r);

                let v_clip = Rect::new(r.left + 12, r.top + 34, r.right - 10, r.bottom - 8);
                if val.len() <= 34 {
                    surf.draw_text_8x16(font, r.left + 12, r.top + 40, &val, val_fg, None, v_clip);
                } else {
                    fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 12, r.top + 38, &val, val_fg, v_clip);
                }
            }
        }
        Err(err) => {
            surf.fill_rounded_rect(det_r, 5, col.err_bg);
            surf.draw_rounded_outline(det_r, 5, col.err_fg);
            let msg = "Invalid Input";
            let w = fonts::text_width(Weight::Bold, 12, msg);
            fonts::draw_text(surf, font, Weight::Bold, 12, det_r.left + (det_r.width() - w) / 2, det_r.top + 11, msg, col.err_fg, det_r);

            let box_r = Rect::new(184, 172, 807, 260);
            surf.fill_rounded_rect(box_r, 7, col.inset);
            surf.draw_rounded_outline(box_r, 7, col.err_fg);
            fonts::draw_text(surf, font, Weight::Bold, 14, box_r.left + 14, box_r.top + 16, "Timestamp Parse Error", col.err_fg, box_r);
            fonts::draw_text(surf, font, Weight::Regular, 14, box_r.left + 14, box_r.top + 42, err, col.text, box_r);
        }
    }
}

// ---------------------------------------------------------------------------
// Bottom Status Bar
// ---------------------------------------------------------------------------

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &DevKitState,
    col: &Colors,
) {
    let sb = Layout::statusbar_rect();
    surf.fill_rect(sb, col.bar);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), col.line);

    let dot_col = if state.status_is_error { col.err_fg } else { col.ok_fg };
    surf.fill_circle(sb.left + 12, sb.top + sb.height() / 2, 4, dot_col, sb);

    let msg_clip = Rect::new(sb.left + 22, sb.top + 2, WIN_W as i32 - 220, sb.bottom - 2);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sb.left + 22,
        sb.top + 5,
        &state.status_msg,
        if state.status_is_error { col.err_fg } else { col.text },
        msg_clip,
    );

    let right_info = state.status_right_info();
    let rw = fonts::text_width(Weight::Regular, 12, &right_info);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        (WIN_W as i32 - rw - 12).max(520),
        sb.top + 5,
        &right_info,
        col.muted,
        Rect::new(500, sb.top + 2, WIN_W as i32 - 4, WIN_H as i32 - 2),
    );
}
