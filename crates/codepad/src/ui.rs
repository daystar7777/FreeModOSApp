//! FreeModOS `uitk` zero-float renderer for CodePad Editor (`target_os = "none"`).

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H, FONT_W};
use uitk::{
    coast::Icon,
    desktop_theme,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    clamp_char_boundary, CodePadState, FocusTarget, HitTarget, Layout, ToolbarId, VisualRow,
    DRAWER_HEADER_H, LINE_H, MAX_DRAWER_ROWS, STATUSBAR_TOP, TOOLBAR_TOP,
};
use crate::highlight::{compute_line_states, tokenize_line, TokenKind};

#[derive(Clone, Copy)]
struct Palette {
    bar: Color,
    surface: Color,
    raised: Color,
    inset: Color,
    editor_bg: Color,
    gutter_bg: Color,
    active_line: Color,
    line: Color,
    text: Color,
    muted: Color,
    emerald: Color,
    emerald_bg: Color,
    selection: Color,
    sel_bg: Color,
    on_selection: Color,
    hover_bg: Color,
    match_bg: Color,
    match_cur_bg: Color,
    err_fg: Color,
    err_bg: Color,
    // Syntax colors
    syn_normal: Color,
    syn_keyword: Color,
    syn_type: Color,
    syn_string: Color,
    syn_number: Color,
    syn_comment: Color,
    syn_macro: Color,
    syn_func: Color,
    syn_punct: Color,
}

impl Palette {
    fn current() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let c = Color::from_xrgb_u32;
        let surf = c(p.surface);
        let dark = (surf.r as u16 + surf.g as u16 + surf.b as u16) < 384;
        if dark {
            Self {
                bar: Color::rgb(15, 20, 32),
                surface: Color::rgb(20, 27, 42),
                raised: Color::rgb(29, 39, 59),
                inset: Color::rgb(12, 16, 26),
                editor_bg: Color::rgb(13, 18, 29),
                gutter_bg: Color::rgb(16, 22, 35),
                active_line: Color::rgb(24, 34, 52),
                line: Color::rgb(44, 58, 84),
                text: Color::rgb(236, 243, 252),
                muted: Color::rgb(136, 154, 184),
                emerald: Color::rgb(74, 222, 128),
                emerald_bg: Color::rgb(20, 62, 42),
                selection: Color::rgb(21, 128, 61),
                sel_bg: Color::rgb(34, 76, 134),
                on_selection: Color::rgb(244, 252, 248),
                hover_bg: Color::rgb(38, 52, 78),
                match_bg: Color::rgb(74, 60, 24),
                match_cur_bg: Color::rgb(142, 92, 22),
                err_fg: Color::rgb(251, 113, 133),
                err_bg: Color::rgb(68, 22, 34),
                syn_normal: Color::rgb(226, 234, 246),
                syn_keyword: Color::rgb(125, 211, 252),
                syn_type: Color::rgb(45, 212, 191),
                syn_string: Color::rgb(110, 231, 183),
                syn_number: Color::rgb(251, 191, 36),
                syn_comment: Color::rgb(114, 134, 166),
                syn_macro: Color::rgb(196, 149, 255),
                syn_func: Color::rgb(253, 224, 71),
                syn_punct: Color::rgb(164, 182, 210),
            }
        } else {
            Self {
                bar: c(p.bar),
                surface: surf,
                raised: c(p.raised),
                inset: c(p.inset),
                editor_bg: Color::rgb(250, 251, 253),
                gutter_bg: Color::rgb(238, 242, 247),
                active_line: Color::rgb(232, 241, 248),
                line: c(p.line),
                text: c(p.text),
                muted: c(p.muted),
                emerald: Color::rgb(21, 128, 61),
                emerald_bg: Color::rgb(216, 244, 226),
                selection: Color::rgb(21, 128, 61),
                sel_bg: Color::rgb(186, 218, 252),
                on_selection: Color::rgb(255, 255, 255),
                hover_bg: Color::rgb(224, 232, 242),
                match_bg: Color::rgb(253, 236, 166),
                match_cur_bg: Color::rgb(250, 198, 86),
                err_fg: Color::rgb(185, 28, 48),
                err_bg: Color::rgb(252, 224, 228),
                syn_normal: Color::rgb(30, 41, 59),
                syn_keyword: Color::rgb(18, 86, 186),
                syn_type: Color::rgb(15, 118, 110),
                syn_string: Color::rgb(21, 128, 61),
                syn_number: Color::rgb(180, 83, 9),
                syn_comment: Color::rgb(116, 130, 150),
                syn_macro: Color::rgb(126, 34, 206),
                syn_func: Color::rgb(146, 64, 14),
                syn_punct: Color::rgb(71, 85, 105),
            }
        }
    }

    fn token_color(&self, kind: TokenKind) -> Color {
        match kind {
            TokenKind::Normal => self.syn_normal,
            TokenKind::Keyword => self.syn_keyword,
            TokenKind::Type => self.syn_type,
            TokenKind::String => self.syn_string,
            TokenKind::Number => self.syn_number,
            TokenKind::Comment => self.syn_comment,
            TokenKind::Macro => self.syn_macro,
            TokenKind::Function => self.syn_func,
            TokenKind::Punctuation => self.syn_punct,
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
    state: &CodePadState,
    ptr: PointerUi,
) {
    let pal = Palette::current();
    widgets::draw_window_frame_with_icon(surf, font, "CodePad Editor", active, true, Icon::Notepad);

    draw_tabbar(surf, font, state, ptr, &pal);
    draw_toolbar(surf, font, state, ptr, &pal);
    if state.find_bar_open {
        draw_findbar(surf, font, state, ptr, &pal);
    }
    if state.open_drawer_open {
        draw_home_drawer(surf, font, state, ptr, &pal);
    }
    draw_editor_viewport(surf, font, state, &pal);
    draw_statusbar(surf, font, state, &pal);
}

fn draw_tabbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CodePadState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::tabbar_rect();
    surf.fill_rect(bar, pal.bar);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), pal.line);

    let (start, end) = state.visible_tab_range();
    for (slot, tab_idx) in (start..end).enumerate() {
        let tab = &state.tabs[tab_idx];
        let full = Layout::tab_full_rect(slot, state.tabs.len(), state.tab_scroll);
        let close_r = Layout::tab_close_rect(slot, state.tabs.len(), state.tab_scroll);
        let is_active = tab_idx == state.active_tab;
        let hovered = ptr.hover == Some(HitTarget::Tab(tab_idx));

        let bg = if is_active {
            pal.surface
        } else if hovered {
            pal.hover_bg
        } else {
            pal.inset
        };
        surf.fill_rounded_rect(full, 5, bg);
        if is_active {
            // Merge bottom seamlessly into toolbar & paint crisp emerald active accent strip
            surf.fill_rect(Rect::new(full.left, full.bottom - 4, full.right, full.bottom), bg);
            surf.fill_rect(Rect::new(full.left + 2, full.top, full.right - 2, full.top + 3), pal.emerald);
            surf.draw_rect_outline(
                Rect::new(full.left, full.top, full.right, full.bottom),
                pal.line,
                1,
            );
            surf.fill_rect(Rect::new(full.left + 1, full.bottom - 1, full.right - 1, full.bottom), bg);
        } else {
            surf.draw_rounded_outline(full, 5, pal.line);
        }

        // Language micro-badge
        let badge_r = Rect::from_xywh(full.left + 7, full.top + 6, 22, 16);
        surf.fill_rounded_rect(badge_r, 3, if is_active { pal.emerald_bg } else { pal.raised });
        let bw = fonts::text_width(Weight::Bold, 11, tab.language.badge());
        let bx = badge_r.left + ((badge_r.width() - bw) / 2).max(1);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            bx,
            badge_r.top + 1,
            tab.language.badge(),
            if is_active { pal.emerald } else { pal.muted },
            badge_r,
        );

        // Title + dirty '*' indicator
        let title_str = if tab.dirty {
            format!("{}*", tab.title)
        } else {
            tab.title.clone()
        };
        let tclip = Rect::new(full.left + 33, full.top + 2, close_r.left - 3, full.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            if is_active { Weight::Bold } else { Weight::Regular },
            12,
            tclip.left,
            full.top + 6,
            &title_str,
            if is_active { pal.text } else { pal.muted },
            tclip,
        );

        // Close 'x' button
        let close_hov = ptr.hover == Some(HitTarget::TabClose(tab_idx));
        if close_hov {
            surf.fill_rounded_rect(close_r, 4, pal.err_bg);
        }
        let cx = (close_r.left + close_r.right) / 2;
        let cy = (close_r.top + close_r.bottom) / 2;
        let x_col = if close_hov { pal.err_fg } else { pal.muted };
        for d in -3..=3 {
            surf.put_rgb(cx + d, cy + d, x_col);
            surf.put_rgb(cx + d, cy - d, x_col);
        }
    }

    // "+ New" tab button
    let new_r = Layout::tab_new_rect(state.tabs.len(), state.tab_scroll);
    let new_hov = ptr.hover == Some(HitTarget::TabNew);
    let new_prs = ptr.pressed == Some(HitTarget::TabNew);
    let new_bg = if new_prs {
        pal.selection
    } else if new_hov {
        pal.emerald_bg
    } else {
        pal.raised
    };
    let new_fg = if new_prs {
        pal.on_selection
    } else if new_hov {
        pal.emerald
    } else {
        pal.text
    };
    surf.fill_rounded_rect(new_r, 5, new_bg);
    surf.draw_rounded_outline(new_r, 5, if new_hov { pal.emerald } else { pal.line });
    let nw = fonts::text_width(Weight::Bold, 12, "+ New");
    let nx = new_r.left + ((new_r.width() - nw) / 2).max(2);
    fonts::draw_text(surf, font, Weight::Bold, 12, nx, new_r.top + 3, "+ New", new_fg, new_r);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CodePadState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let tb = Layout::toolbar_rect();
    surf.fill_rect(tb, pal.surface);
    surf.fill_rect(Rect::new(tb.left, tb.bottom - 1, tb.right, tb.bottom), pal.line);

    // Subtle vertical dividers between toolbar groups
    for sx in [228, 358, 428, 548, 686] {
        surf.fill_rect(Rect::new(sx, TOOLBAR_TOP + 8, sx + 1, TOOLBAR_TOP + 28), pal.line);
    }

    let doc = state.doc();
    for id in ToolbarId::ALL {
        let r = Layout::toolbar_rect_for(id);
        let hovered = ptr.hover == Some(HitTarget::Toolbar(id));
        let pressed = ptr.pressed == Some(HitTarget::Toolbar(id));

        if id == ToolbarId::WordWrap {
            draw_checkbox_control(surf, font, r, "Word Wrap", state.word_wrap, hovered, pal);
            continue;
        }

        let (label_owned, enabled, active_toggle, accent_primary): (String, bool, bool, bool) =
            match id {
                ToolbarId::New => (String::from("New"), true, false, false),
                ToolbarId::OpenHome => (String::from("Open /home"), true, state.open_drawer_open, false),
                ToolbarId::Save => (String::from("Save"), true, false, doc.dirty),
                ToolbarId::Undo => (String::from("Undo"), doc.can_undo(), false, false),
                ToolbarId::Redo => (String::from("Redo"), doc.can_redo(), false, false),
                ToolbarId::Find => (String::from("Find"), true, state.find_bar_open, false),
                ToolbarId::Language => (format!("Lang: {}", doc.language.label()), true, false, false),
                ToolbarId::Copy => (String::from("Copy"), true, false, false),
                ToolbarId::Paste => (String::from("Paste"), true, false, false),
                ToolbarId::WordWrap => unreachable!(),
            };

        let (bg, border, fg) = if !enabled {
            (pal.inset, pal.line, pal.muted)
        } else if active_toggle || pressed {
            (pal.selection, pal.emerald, pal.on_selection)
        } else if accent_primary {
            if hovered {
                (pal.selection, pal.emerald, pal.on_selection)
            } else {
                (pal.emerald_bg, pal.emerald, pal.emerald)
            }
        } else if hovered {
            (pal.hover_bg, pal.emerald, pal.text)
        } else {
            (pal.raised, pal.line, pal.text)
        };

        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, border);
        let weight = if active_toggle || accent_primary || id == ToolbarId::Language {
            Weight::Bold
        } else {
            Weight::Regular
        };
        let tw = fonts::text_width(weight, 12, &label_owned);
        let tx = r.left + ((r.width() - tw) / 2).max(3);
        let ty = r.top + (r.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, weight, 12, tx, ty, &label_owned, fg, r);
    }
}

fn draw_checkbox_control(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
    pal: &Palette,
) {
    let bg = if hovered { pal.hover_bg } else { pal.surface };
    surf.fill_rounded_rect(r, 5, bg);
    if hovered {
        surf.draw_rounded_outline(r, 5, pal.line);
    }

    let box_r = Rect::from_xywh(r.left + 7, r.top + 6, 14, 14);
    surf.fill_rounded_rect(box_r, 3, if checked { pal.selection } else { pal.inset });
    surf.draw_rounded_outline(box_r, 3, if checked { pal.emerald } else { pal.line });
    if checked {
        // Crisp integer checkmark inside 14x14 box
        let cx = box_r.left + 3;
        let cy = box_r.top + 7;
        for i in 0..3 {
            surf.put_rgb(cx + i, cy + i, pal.on_selection);
            surf.put_rgb(cx + i, cy + i + 1, pal.on_selection);
        }
        for i in 0..5 {
            surf.put_rgb(cx + 2 + i, cy + 2 - i, pal.on_selection);
            surf.put_rgb(cx + 2 + i, cy + 3 - i, pal.on_selection);
        }
    }

    let lbl_clip = Rect::new(box_r.right + 6, r.top + 1, r.right - 2, r.bottom - 1);
    fonts::draw_text(
        surf,
        font,
        if checked { Weight::Bold } else { Weight::Regular },
        12,
        lbl_clip.left,
        r.top + (r.height() - FONT_H) / 2,
        label,
        if checked { pal.emerald } else { pal.text },
        lbl_clip,
    );
}

fn draw_inline_textbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    text: &str,
    placeholder: &str,
    cursor_byte: usize,
    focused: bool,
    pal: &Palette,
) {
    surf.fill_rounded_rect(r, 5, pal.inset);
    surf.draw_rounded_outline(r, 5, if focused { pal.emerald } else { pal.line });
    let inner = Rect::new(r.left + 7, r.top + 2, r.right - 7, r.bottom - 2);
    let ty = r.top + (r.height() - FONT_H) / 2;

    if text.is_empty() && !focused {
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, placeholder, pal.muted, inner);
        return;
    }

    let max_cols = (inner.width() / FONT_W).max(4) as usize;
    let cur = clamp_char_boundary(text, cursor_byte);
    let cur_col = text[..cur].chars().count();
    let skip_cols = cur_col.saturating_sub(max_cols.saturating_sub(1));
    let start_byte = text
        .char_indices()
        .nth(skip_cols)
        .map(|(i, _)| i)
        .unwrap_or(text.len());
    let visible = &text[start_byte..];
    draw_mono_slice(surf, font, inner.left, ty, visible, pal.text, inner);

    if focused {
        let caret_col = cur_col.saturating_sub(skip_cols);
        let cx = (inner.left + (caret_col as i32) * FONT_W).min(inner.right - 2);
        surf.fill_rect(Rect::from_xywh(cx, r.top + 5, 2, r.height() - 10), pal.emerald);
    }
}

fn draw_findbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CodePadState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::findbar_rect();
    surf.fill_rect(bar, pal.bar);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), pal.line);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        12,
        bar.top + 10,
        "Find",
        pal.muted,
        bar,
    );
    draw_inline_textbox(
        surf,
        font,
        Layout::find_input_rect(),
        &state.find_query,
        "Search text...",
        state.find_cursor,
        state.focus == FocusTarget::FindInput,
        pal,
    );

    // Match count badge
    let mr = Layout::find_matches_rect();
    let has_q = !state.find_query.is_empty();
    let has_m = !state.find_matches.is_empty();
    let (mbg, mfg) = if !has_q {
        (pal.inset, pal.muted)
    } else if has_m {
        (pal.emerald_bg, pal.emerald)
    } else {
        (pal.err_bg, pal.err_fg)
    };
    surf.fill_rounded_rect(mr, 4, mbg);
    let mtxt = state.match_counter_text();
    let mw = fonts::text_width(Weight::Bold, 11, &mtxt);
    let mx = mr.left + ((mr.width() - mw) / 2).max(2);
    fonts::draw_text(surf, font, Weight::Bold, 11, mx, mr.top + 4, &mtxt, mfg, mr);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        338,
        bar.top + 10,
        "Repl",
        pal.muted,
        bar,
    );
    draw_inline_textbox(
        surf,
        font,
        Layout::replace_input_rect(),
        &state.replace_query,
        "Replace with...",
        state.replace_cursor,
        state.focus == FocusTarget::ReplaceInput,
        pal,
    );

    let buttons = [
        (Layout::find_next_rect(), HitTarget::FindNext, "Next", has_q, true),
        (Layout::replace_one_rect(), HitTarget::ReplaceOne, "Replace", has_m, false),
        (Layout::replace_all_rect(), HitTarget::ReplaceAll, "Repl All", has_m, false),
        (Layout::find_close_rect(), HitTarget::FindClose, "X", true, false),
    ];
    for (r, ht, lbl, enabled, primary) in buttons {
        let hovered = ptr.hover == Some(ht);
        let pressed = ptr.pressed == Some(ht);
        let (bg, border, fg) = if !enabled {
            (pal.inset, pal.line, pal.muted)
        } else if pressed {
            (pal.selection, pal.emerald, pal.on_selection)
        } else if hovered {
            (pal.hover_bg, pal.emerald, pal.text)
        } else if primary {
            (pal.emerald_bg, pal.emerald, pal.emerald)
        } else {
            (pal.raised, pal.line, pal.text)
        };
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, border);
        let tw = fonts::text_width(Weight::Bold, 12, lbl);
        let tx = r.left + ((r.width() - tw) / 2).max(2);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            tx,
            r.top + (r.height() - FONT_H) / 2,
            lbl,
            fg,
            r,
        );
    }
}

fn draw_home_drawer(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CodePadState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let dr = Layout::drawer_rect(state.find_bar_open);
    surf.fill_rect(dr, pal.bar);
    surf.fill_rect(Rect::new(dr.right - 1, dr.top, dr.right, dr.bottom), pal.line);

    let hdr = Rect::new(dr.left, dr.top, dr.right - 1, dr.top + DRAWER_HEADER_H);
    surf.fill_rect(hdr, pal.surface);
    surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), pal.line);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        dr.left + 10,
        dr.top + 7,
        "/home Files",
        pal.emerald,
        Layout::drawer_heading_rect(state.find_bar_open),
    );

    // Refresh & Close buttons
    for (r, ht, lbl) in [
        (Layout::drawer_refresh_rect(state.find_bar_open), HitTarget::DrawerRefresh, "Reload"),
        (Layout::drawer_close_rect(state.find_bar_open), HitTarget::DrawerClose, "X"),
    ] {
        let hov = ptr.hover == Some(ht);
        surf.fill_rounded_rect(r, 4, if hov { pal.hover_bg } else { pal.raised });
        surf.draw_rounded_outline(r, 4, if hov { pal.emerald } else { pal.line });
        let tw = fonts::text_width(Weight::Regular, 11, lbl);
        let tx = r.left + ((r.width() - tw) / 2).max(2);
        fonts::draw_text(surf, font, Weight::Regular, 11, tx, r.top + 4, lbl, pal.text, r);
    }

    if state.home_files.is_empty() {
        let empty_r = Rect::new(dr.left + 10, dr.top + 42, dr.right - 10, dr.top + 96);
        fonts::draw_text(surf, font, Weight::Regular, 12, empty_r.left, empty_r.top, "No files found in", pal.muted, empty_r);
        fonts::draw_text(surf, font, Weight::Bold, 12, empty_r.left, empty_r.top + 18, "/home", pal.text, empty_r);
        return;
    }

    let active_path = state.doc().path.as_deref();
    let vis = state
        .home_files
        .len()
        .saturating_sub(state.drawer_scroll)
        .min(MAX_DRAWER_ROWS);
    for row in 0..vis {
        let idx = state.drawer_scroll + row;
        let entry = &state.home_files[idx];
        let r = Layout::drawer_row_rect(state.find_bar_open, row);
        let selected = active_path == Some(entry.path.as_str());
        let hovered = ptr.hover == Some(HitTarget::DrawerFile(idx));
        let bg = if selected {
            pal.selection
        } else if hovered {
            pal.hover_bg
        } else {
            pal.bar
        };
        if selected || hovered {
            surf.fill_rounded_rect(r, 4, bg);
        }
        let fg = if selected { pal.on_selection } else { pal.text };
        let sub = if selected { pal.on_selection } else { pal.muted };
        let name_clip = Rect::new(r.left + 6, r.top + 2, r.right - 46, r.bottom - 2);
        fonts::draw_text(surf, font, Weight::Regular, 12, name_clip.left, r.top + 4, &entry.name, fg, name_clip);

        let sz = format_size_short(entry.size);
        let sw = fonts::text_width(Weight::Regular, 11, &sz);
        let sz_clip = Rect::new(r.right - 44, r.top + 2, r.right - 4, r.bottom - 2);
        fonts::draw_text(surf, font, Weight::Regular, 11, (r.right - sw - 5).max(sz_clip.left), r.top + 5, &sz, sub, sz_clip);
    }
}

fn format_size_short(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else {
        format!("{}K", bytes / 1024)
    }
}

fn draw_editor_viewport(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CodePadState,
    pal: &Palette,
) {
    let ep = Layout::editor_panel_rect(state.find_bar_open, state.open_drawer_open);
    let gutter = Layout::gutter_rect(state.find_bar_open, state.open_drawer_open);
    let text_r = Layout::code_text_rect(state.find_bar_open, state.open_drawer_open);

    surf.fill_rect(ep, pal.editor_bg);
    surf.fill_rect(gutter, pal.gutter_bg);
    surf.fill_rect(Rect::new(gutter.right - 1, gutter.top, gutter.right, gutter.bottom), pal.line);

    let doc = state.doc();
    let rows = state.visual_rows_for_active();
    let (cur_vrow, cur_vcol) = state.cursor_visual_pos(&rows);
    let active_logical_line = rows.get(cur_vrow).map(|r| r.line_idx).unwrap_or(0);
    let vis_rows = Layout::visible_rows(state.find_bar_open);
    let vis_cols = Layout::visible_cols(state.find_bar_open, state.open_drawer_open);

    let line_states = compute_line_states(doc.language, &doc.text);
    let sel_range = doc.selection_range();
    let scroll_x = if state.word_wrap { 0 } else { doc.scroll_x };

    // Collect logical line bounds so tokenizer always sees the complete logical line
    // even when a row is a wrapped slice!
    let mut cached_line_idx: Option<usize> = None;
    let mut cached_line_start: usize = 0;
    let mut cached_spans: alloc::vec::Vec<crate::highlight::TokenSpan> = alloc::vec::Vec::new();

    for screen_row in 0..vis_rows {
        let vrow_idx = doc.scroll_y + screen_row;
        if vrow_idx >= rows.len() {
            break;
        }
        let vrow = &rows[vrow_idx];
        let row_y = text_r.top + (screen_row as i32) * LINE_H;
        if row_y + LINE_H > ep.bottom {
            break;
        }

        // Active logical line highlight
        if vrow.line_idx == active_logical_line {
            surf.fill_rect(Rect::new(ep.left, row_y - 1, ep.right - 12, row_y + LINE_H - 1), pal.active_line);
            surf.fill_rect(Rect::new(gutter.left, row_y - 1, gutter.left + 3, row_y + LINE_H - 1), pal.emerald);
        }

        // Line number in gutter
        if !vrow.is_wrap_continuation {
            let num_str = format!("{}", vrow.line_idx + 1);
            let num_w = (num_str.len() as i32) * FONT_W;
            let num_x = (gutter.right - num_w - 8).max(gutter.left + 4);
            let num_col = if vrow.line_idx == active_logical_line {
                pal.text
            } else {
                pal.muted
            };
            surf.draw_text_8x16(font, num_x, row_y, &num_str, num_col, None, gutter);
        } else {
            surf.draw_text_8x16(font, gutter.right - 16, row_y, ".", pal.muted, None, gutter);
        }

        // Paint find match backgrounds on this visual row
        if !state.find_matches.is_empty() {
            for (mi, &(ms, me)) in state.find_matches.iter().enumerate() {
                let bg = if state.current_match == Some(mi) {
                    pal.match_cur_bg
                } else {
                    pal.match_bg
                };
                paint_byte_highlight(
                    surf,
                    &doc.text,
                    vrow,
                    ms,
                    me,
                    scroll_x,
                    vis_cols,
                    text_r,
                    row_y,
                    bg,
                );
            }
        }

        // Paint selection background on this visual row
        if let Some((sa, sb)) = sel_range {
            paint_byte_highlight(
                surf,
                &doc.text,
                vrow,
                sa,
                sb,
                scroll_x,
                vis_cols,
                text_r,
                row_y,
                pal.sel_bg,
            );
        }

        // Tokenize logical line (cached across wrapped continuation rows)
        if cached_line_idx != Some(vrow.line_idx) {
            let ls = if vrow.is_wrap_continuation {
                doc.text[..vrow.byte_start]
                    .rfind('\n')
                    .map(|i| i + 1)
                    .unwrap_or(0)
            } else {
                vrow.byte_start
            };
            let le = doc.text[ls..]
                .find('\n')
                .map(|r| ls + r)
                .unwrap_or(doc.text.len());
            let lstate = line_states.get(vrow.line_idx).copied().unwrap_or_default();
            let (spans, _) = tokenize_line(doc.language, &doc.text[ls..le], lstate);
            cached_line_idx = Some(vrow.line_idx);
            cached_line_start = ls;
            cached_spans = spans;
        }

        // Render syntax-colored tokens within this visual row & horizontal window
        draw_visual_row_tokens(
            surf,
            font,
            &doc.text,
            vrow,
            cached_line_start,
            &cached_spans,
            scroll_x,
            vis_cols,
            text_r,
            row_y,
            pal,
        );

        // Visible cursor bar on current visual row
        if vrow_idx == cur_vrow && state.focus == FocusTarget::Editor {
            if cur_vcol >= scroll_x && cur_vcol <= scroll_x + vis_cols {
                let cx = text_r.left + ((cur_vcol - scroll_x) as i32) * FONT_W;
                if cx >= text_r.left && cx <= text_r.right {
                    surf.fill_rect(Rect::from_xywh(cx, row_y, 2, FONT_H), pal.emerald);
                }
            }
        }
    }

    // Vertical scrollbar
    draw_scrollbar(surf, state, rows.len(), vis_rows, pal);
}

#[allow(clippy::too_many_arguments)]
fn paint_byte_highlight(
    surf: &mut SurfaceMut<'_>,
    text: &str,
    vrow: &VisualRow,
    hl_start: usize,
    hl_end: usize,
    scroll_x: usize,
    vis_cols: usize,
    text_r: Rect,
    row_y: i32,
    color: Color,
) {
    let s = hl_start.max(vrow.byte_start);
    let e = hl_end.min(vrow.byte_end);
    if s >= e {
        return;
    }
    let start_col = text[vrow.byte_start..s].chars().count();
    let end_col = start_col + text[s..e].chars().count();
    let vis_end = scroll_x + vis_cols;
    if end_col <= scroll_x || start_col >= vis_end {
        return;
    }
    let c0 = start_col.saturating_sub(scroll_x);
    let c1 = end_col.min(vis_end).saturating_sub(scroll_x);
    let x0 = text_r.left + (c0 as i32) * FONT_W;
    let x1 = text_r.left + (c1 as i32) * FONT_W;
    let r = Rect::new(x0, row_y, x1, row_y + FONT_H).intersect(text_r);
    if !r.is_empty() {
        surf.fill_rect(r, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_visual_row_tokens(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    text: &str,
    vrow: &VisualRow,
    line_start: usize,
    spans: &[crate::highlight::TokenSpan],
    scroll_x: usize,
    vis_cols: usize,
    text_r: Rect,
    row_y: i32,
    pal: &Palette,
) {
    if vrow.byte_start >= vrow.byte_end {
        return;
    }
    let vis_end = scroll_x + vis_cols;
    let mut cur_col = 0usize;

    for sp in spans {
        let abs_s = line_start + sp.start;
        let abs_e = line_start + sp.end;
        let seg_s = abs_s.max(vrow.byte_start);
        let seg_e = abs_e.min(vrow.byte_end);
        if seg_s >= seg_e {
            continue;
        }
        let slice = &text[seg_s..seg_e];
        let seg_chars = slice.chars().count();
        let next_col = cur_col + seg_chars;

        if next_col > scroll_x && cur_col < vis_end {
            let skip = scroll_x.saturating_sub(cur_col);
            let take = (vis_end - cur_col.max(scroll_x)).min(seg_chars.saturating_sub(skip));
            if take > 0 {
                let sub_start = slice
                    .char_indices()
                    .nth(skip)
                    .map(|(i, _)| i)
                    .unwrap_or(slice.len());
                let sub_end = slice[sub_start..]
                    .char_indices()
                    .nth(take)
                    .map(|(i, _)| sub_start + i)
                    .unwrap_or(slice.len());
                let draw_col = cur_col.max(scroll_x) - scroll_x;
                let dx = text_r.left + (draw_col as i32) * FONT_W;
                let col = pal.token_color(sp.kind);
                draw_mono_slice(surf, font, dx, row_y, &slice[sub_start..sub_end], col, text_r);
            }
        }
        cur_col = next_col;
        if cur_col >= vis_end {
            break;
        }
    }
}

/// Draw monospace code text using the fast 8x16 bitmap font for ASCII and
/// UTF-8 system typeface fallback for non-ASCII characters so Unicode never garbles.
fn draw_mono_slice(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    s: &str,
    fg: Color,
    clip: Rect,
) {
    if s.is_ascii() {
        surf.draw_text_8x16(font, x, y, s, fg, None, clip);
        return;
    }
    let mut cx = x;
    let mut buf = [0u8; 4];
    for ch in s.chars() {
        if cx >= clip.right {
            break;
        }
        if ch.is_ascii() {
            surf.draw_glyph_8x16(font, cx, y, ch as u8, fg, None, clip);
        } else {
            let enc = ch.encode_utf8(&mut buf);
            let cell = Rect::from_xywh(cx, y, FONT_W * 2, FONT_H).intersect(clip);
            fonts::draw_text(surf, font, Weight::Regular, 14, cx, y, enc, fg, cell);
        }
        cx = cx.saturating_add(FONT_W);
    }
}

fn draw_scrollbar(
    surf: &mut SurfaceMut<'_>,
    state: &CodePadState,
    total_rows: usize,
    vis_rows: usize,
    pal: &Palette,
) {
    let sb = Layout::scrollbar_rect(state.find_bar_open, state.open_drawer_open);
    surf.fill_rounded_rect(sb, 4, pal.bar);
    if total_rows <= vis_rows {
        return;
    }
    let track_h = sb.height().max(1) as usize;
    let thumb_h = ((vis_rows * track_h) / total_rows).clamp(24, track_h);
    let max_scroll = total_rows.saturating_sub(vis_rows).max(1);
    let travel = track_h.saturating_sub(thumb_h);
    let thumb_off = (state.doc().scroll_y.min(max_scroll) * travel) / max_scroll;
    let thumb = Rect::from_xywh(
        sb.left + 1,
        sb.top + thumb_off as i32,
        (sb.width() - 2).max(4),
        thumb_h as i32,
    );
    surf.fill_rounded_rect(thumb, 4, pal.line);
}

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &CodePadState,
    pal: &Palette,
) {
    let sb = Layout::statusbar_rect();
    surf.fill_rect(sb, pal.bar);
    surf.fill_rect(Rect::new(sb.left, STATUSBAR_TOP, sb.right, STATUSBAR_TOP + 1), pal.line);

    // Status indicator dot
    let dot_col = if state.status_is_error {
        pal.err_fg
    } else if state.doc().dirty {
        pal.syn_number
    } else {
        pal.emerald
    };
    surf.fill_circle(16, STATUSBAR_TOP + 13, 4, dot_col, sb);

    let left_clip = Rect::new(26, STATUSBAR_TOP + 2, 438, sb.bottom - 1);
    let msg_col = if state.status_is_error { pal.err_fg } else { pal.text };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        left_clip.left,
        STATUSBAR_TOP + 5,
        &state.status_msg,
        msg_col,
        left_clip,
    );

    let right_txt = state.status_right_text();
    let right_clip = Layout::status_right_rect();
    let rw = fonts::text_width(Weight::Regular, 12, &right_txt);
    let rx = (right_clip.right - rw).max(right_clip.left);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        rx,
        STATUSBAR_TOP + 5,
        &right_txt,
        pal.muted,
        right_clip,
    );
}
