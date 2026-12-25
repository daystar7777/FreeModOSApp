//! High-contrast dark-glass `uitk` / `gui_core` renderer for HexView (`836 x 568`).

use alloc::format;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H, FONT_W};
use uitk::{fonts, fonts::Weight, widgets};

use crate::engine::{
    format_size, truncate_prefix_chars, truncate_suffix_chars, EditPane, Endian, HexViewState,
    HitTarget, Layout, SearchMode, SidebarTab, StatusTone, BOOKMARK_VISIBLE_ROWS, COLS,
    FILE_VISIBLE_ROWS, ROW_H, STRUCT_VISIBLE_ROWS, VISIBLE_ROWS,
};
use crate::formats::{PresetKind, RegionTone};

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

// Cohesive dark-glass ImHex/Hex-Fiend inspired palette.
const BG_WIN: Color = Color::rgb(15, 21, 33);
const BG_BAR: Color = Color::rgb(22, 31, 48);
const BG_PANEL: Color = Color::rgb(18, 25, 39);
const BG_INSET: Color = Color::rgb(11, 16, 26);
const BG_ROW_ALT: Color = Color::rgb(15, 22, 35);
const BG_ROW_CUR: Color = Color::rgb(22, 34, 54);
const BG_BTN: Color = Color::rgb(31, 43, 64);
const BG_BTN_HOVER: Color = Color::rgb(42, 58, 86);
const BG_BTN_ACTIVE: Color = Color::rgb(26, 66, 118);
const BG_SEL: Color = Color::rgb(30, 68, 128);
const BG_CUR_ACTIVE: Color = Color::rgb(32, 92, 168);
const BG_MATCH: Color = Color::rgb(82, 58, 18);
const BG_MATCH_ACTIVE: Color = Color::rgb(146, 98, 18);
const BG_DIRTY: Color = Color::rgb(18, 66, 52);

const BORDER_LINE: Color = Color::rgb(44, 60, 88);
const BORDER_SUBTLE: Color = Color::rgb(31, 44, 66);
const ACCENT: Color = Color::rgb(56, 189, 248);
const ACCENT_BRIGHT: Color = Color::rgb(125, 211, 252);
const TEXT_PRI: Color = Color::rgb(236, 244, 254);
const TEXT_MUTED: Color = Color::rgb(138, 160, 190);
const TEXT_DIM: Color = Color::rgb(88, 108, 138);

const COL_OK: Color = Color::rgb(52, 211, 153);
const COL_WARN: Color = Color::rgb(251, 191, 36);
const COL_ERR: Color = Color::rgb(251, 113, 133);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_TEAL: Color = Color::rgb(45, 212, 191);
const COL_PINK: Color = Color::rgb(244, 114, 182);

fn region_tone_color(tone: RegionTone) -> Color {
    match tone {
        RegionTone::Magic => COL_VIOLET,
        RegionTone::Header => ACCENT,
        RegionTone::Address => COL_WARN,
        RegionTone::Code => COL_OK,
        RegionTone::Data => COL_TEAL,
        RegionTone::StringLit => COL_PINK,
    }
}

fn byte_syntax_color(b: u8) -> Color {
    match b {
        0x00 => TEXT_DIM,
        0x01..=0x1F => Color::rgb(245, 196, 110),
        0x20..=0x7E => Color::rgb(230, 242, 255),
        0x7F => Color::rgb(218, 156, 246),
        0x80..=0xFE => Color::rgb(142, 192, 250),
        0xFF => Color::rgb(251, 138, 158),
    }
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    accent_override: Option<Color>,
    enabled: bool,
) {
    let fill = if !enabled {
        Color::rgb(21, 29, 44)
    } else if active {
        accent_override
            .map(|c| Color::rgb(c.r / 3, c.g / 3, c.b / 3))
            .unwrap_or(BG_BTN_ACTIVE)
    } else if hovered {
        BG_BTN_HOVER
    } else {
        BG_BTN
    };
    let border = if !enabled {
        BORDER_SUBTLE
    } else if active {
        accent_override.unwrap_or(ACCENT)
    } else if hovered {
        Color::rgb(78, 108, 152)
    } else {
        BORDER_LINE
    };
    let ink = if !enabled {
        TEXT_DIM
    } else if active {
        accent_override.unwrap_or(ACCENT_BRIGHT)
    } else {
        TEXT_PRI
    };
    surf.fill_rounded_rect(rect, 5, fill);
    surf.draw_rounded_outline(rect, 5, border);
    let w = fonts::text_width(Weight::Bold, 12, label);
    let tx = rect.left + ((rect.width() - w) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, label, ink, rect);
}

fn draw_clipped_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    x: i32,
    y: i32,
    text: &str,
    color: Color,
    clip: Rect,
) {
    fonts::draw_text(surf, font, weight, px, x, y, text, color, clip);
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &HexViewState,
    pointer: PointerUi,
) {
    let dirty_mark = if state.is_dirty() { " *" } else { "" };
    let title = format!(
        "HexView — {}{} [{}]",
        state.file_name, dirty_mark, state.analysis.badge
    );
    widgets::draw_window_frame(surf, font, &title, active_win, true);

    // Fill client background cleanly inside window border
    let client = Rect::new(1, 32, (surf.width as i32) - 1, (surf.height as i32) - 1);
    surf.fill_rect(client, BG_WIN);

    draw_toolbar(surf, font, state, pointer);
    draw_hex_panel(surf, font, state);
    draw_sidebar(surf, font, state, pointer);
    draw_statusbar(surf, font, state);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HexViewState,
    pointer: PointerUi,
) {
    surf.fill_rect(Layout::TOOLBAR, BG_BAR);
    surf.fill_rect(Rect::new(1, 67, 835, 68), BORDER_LINE);

    // Preset quick-load tabs
    for kind in PresetKind::ALL {
        let r = Layout::preset_btn(kind);
        let active = state.active_preset == Some(kind) && state.disk_path.is_none();
        let hovered = pointer.hover == Some(HitTarget::Preset(kind));
        draw_pill_btn(surf, font, r, kind.short_label(), active, hovered, None, true);
    }

    // Subtle divider
    surf.fill_rect(Rect::new(214, 41, 215, 59), BORDER_LINE);

    // Search mode toggle
    let mode_col = match state.search_mode {
        SearchMode::Hex => ACCENT,
        SearchMode::Text => COL_OK,
        SearchMode::Goto => COL_VIOLET,
    };
    draw_pill_btn(
        surf,
        font,
        Layout::SEARCH_MODE_BTN,
        state.search_mode.label(),
        true,
        pointer.hover == Some(HitTarget::SearchModeBtn),
        Some(mode_col),
        true,
    );

    // Search / Goto input field
    let ir = Layout::SEARCH_INPUT;
    surf.fill_rounded_rect(ir, 5, BG_INSET);
    surf.draw_rounded_outline(
        ir,
        5,
        if state.search_focused {
            ACCENT
        } else if pointer.hover == Some(HitTarget::SearchInput) {
            Color::rgb(78, 108, 152)
        } else {
            BORDER_LINE
        },
    );
    let inner = Rect::new(ir.left + 6, ir.top + 2, ir.right - 6, ir.bottom - 2);
    let ty = ir.top + (ir.height() - FONT_H) / 2;
    if state.search_query.is_empty() {
        draw_clipped_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            ty,
            state.search_mode.placeholder(),
            TEXT_DIM,
            inner,
        );
        if state.search_focused {
            surf.fill_rect(Rect::from_xywh(inner.left, ir.top + 5, 2, 14), ACCENT);
        }
    } else {
        // Reserve space on the right if there is a match counter pill (dynamic width, no clipping)
        let badge = if !state.search_matches.is_empty() {
            let cur = state.active_match.map(|i| i + 1).unwrap_or(1);
            Some(format!("{cur}/{}", state.search_matches.len()))
        } else {
            None
        };
        let badge_w = badge
            .as_deref()
            .map(|b| (fonts::text_width(Weight::Bold, 12, b) + 8).clamp(28, 56))
            .unwrap_or(0);
        let text_right = if badge_w > 0 {
            ir.right - badge_w - 6
        } else {
            inner.right
        };
        let text_clip = Rect::new(inner.left, inner.top, text_right, inner.bottom);
        // Show trailing characters safely on UTF-8 boundaries if query is longer than box width
        let max_chars = ((text_clip.width() / FONT_W).max(1)) as usize;
        let visible_q = truncate_suffix_chars(&state.search_query, max_chars);
        let caret_x = if visible_q.is_ascii() {
            surf.draw_text_8x16(font, inner.left, ty, visible_q, TEXT_PRI, None, text_clip);
            inner.left + (visible_q.len() as i32) * FONT_W
        } else {
            draw_clipped_text(
                surf,
                font,
                Weight::Regular,
                12,
                inner.left,
                ty,
                visible_q,
                TEXT_PRI,
                text_clip,
            );
            inner.left + fonts::text_width(Weight::Regular, 12, visible_q)
        };
        if state.search_focused {
            let cx = caret_x.min(text_right - 2);
            surf.fill_rect(Rect::from_xywh(cx, ir.top + 5, 2, 14), ACCENT);
        }
        if let Some(b) = badge {
            let br = Rect::new(ir.right - badge_w - 4, ir.top + 4, ir.right - 4, ir.bottom - 4);
            surf.fill_rounded_rect(br, 3, Color::rgb(78, 56, 18));
            let bw = fonts::text_width(Weight::Bold, 12, &b);
            let bx = br.left + ((br.width() - bw) / 2).max(1);
            draw_clipped_text(surf, font, Weight::Bold, 12, bx, br.top, &b, COL_WARN, br);
        }
    }

    draw_pill_btn(
        surf,
        font,
        Layout::FIND_BTN,
        if state.search_mode == SearchMode::Goto { "Go" } else { "Find" },
        false,
        pointer.hover == Some(HitTarget::FindBtn),
        None,
        true,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::NEXT_BTN,
        "Next",
        false,
        pointer.hover == Some(HitTarget::NextBtn),
        None,
        !state.search_matches.is_empty() || state.search_mode == SearchMode::Goto,
    );

    // Subtle divider
    surf.fill_rect(Rect::new(545, 41, 546, 59), BORDER_LINE);

    // Endian toggle + Edit actions
    draw_pill_btn(
        surf,
        font,
        Layout::ENDIAN_BTN,
        state.endian.short(),
        true,
        pointer.hover == Some(HitTarget::EndianBtn),
        Some(if state.endian == Endian::Little { ACCENT } else { COL_WARN }),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::UNDO_BTN,
        "Undo",
        false,
        pointer.hover == Some(HitTarget::UndoBtn),
        None,
        !state.undo_stack.is_empty(),
    );
    draw_pill_btn(
        surf,
        font,
        Layout::REDO_BTN,
        "Redo",
        false,
        pointer.hover == Some(HitTarget::RedoBtn),
        None,
        !state.redo_stack.is_empty(),
    );
    draw_pill_btn(
        surf,
        font,
        Layout::SAVE_BTN,
        "Save",
        state.is_dirty(),
        pointer.hover == Some(HitTarget::SaveBtn),
        if state.is_dirty() { Some(COL_OK) } else { None },
        true,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::COPY_BTN,
        "Copy",
        false,
        pointer.hover == Some(HitTarget::CopyBtn),
        None,
        !state.data.is_empty(),
    );
    draw_pill_btn(
        surf,
        font,
        Layout::BMK_BTN,
        "Bmk",
        state.bookmarks.iter().any(|b| b.offset == state.cursor),
        pointer.hover == Some(HitTarget::BookmarkBtn),
        Some(COL_WARN),
        !state.data.is_empty(),
    );
}

fn draw_hex_panel(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &HexViewState) {
    let panel = Layout::HEX_PANEL;
    surf.fill_rounded_rect(panel, 6, BG_INSET);
    let panel_border = if !state.search_focused {
        Color::rgb(46, 118, 176)
    } else {
        BORDER_LINE
    };
    surf.draw_rounded_outline(panel, 6, panel_border);

    // Column header bar
    let hdr = Layout::HEX_HEADER;
    surf.fill_rect(
        Rect::new(hdr.left + 1, hdr.top + 1, hdr.right - 1, hdr.bottom),
        BG_BAR,
    );
    surf.fill_rect(Rect::new(hdr.left + 1, hdr.bottom - 1, hdr.right - 1, hdr.bottom), BORDER_LINE);

    // Active pane indicator underline in column header when hex/ASCII grid is focused
    if !state.search_focused {
        match state.edit_pane {
            EditPane::Hex => {
                surf.fill_rect(
                    Rect::new(Layout::SEP1_X + 2, hdr.bottom - 2, Layout::SEP2_X - 2, hdr.bottom),
                    ACCENT,
                );
            }
            EditPane::Ascii => {
                surf.fill_rect(
                    Rect::new(Layout::SEP2_X + 2, hdr.bottom - 2, hdr.right - 2, hdr.bottom),
                    ACCENT,
                );
            }
        }
    }

    let active_col = state.cursor % COLS;
    let hdr_y = hdr.top + 3;
    surf.draw_text_8x16(font, Layout::OFFSET_X, hdr_y, "OFFSET", TEXT_MUTED, None, hdr);
    const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    for c in 0..COLS {
        let lbl = [b'0', HEX_DIGITS[c]];
        let col_str = core::str::from_utf8(&lbl).unwrap_or("00");
        let hex_fg = if c == active_col {
            if state.edit_pane == EditPane::Hex && !state.search_focused {
                ACCENT_BRIGHT
            } else {
                ACCENT
            }
        } else {
            TEXT_MUTED
        };
        let asc_fg = if c == active_col {
            if state.edit_pane == EditPane::Ascii && !state.search_focused {
                ACCENT_BRIGHT
            } else {
                ACCENT
            }
        } else {
            TEXT_MUTED
        };
        surf.draw_text_8x16(font, Layout::hex_col_x(c), hdr_y, col_str, hex_fg, None, hdr);
        let ac = core::str::from_utf8(&lbl[1..2]).unwrap_or("0");
        surf.draw_text_8x16(font, Layout::ascii_col_x(c), hdr_y, ac, asc_fg, None, hdr);
    }

    // Vertical column separators inside grid
    surf.fill_rect(Rect::new(Layout::SEP1_X, hdr.top + 1, Layout::SEP1_X + 1, Layout::HEX_FOOTER.top), BORDER_SUBTLE);
    surf.fill_rect(Rect::new(Layout::SEP2_X, hdr.top + 1, Layout::SEP2_X + 1, Layout::HEX_FOOTER.top), BORDER_SUBTLE);

    // Grid rows
    let (sel_start, sel_end) = state.selection_range();
    let has_sel = !state.data.is_empty() && sel_end > sel_start;
    let cur_row = state.cursor / COLS;

    for vis in 0..VISIBLE_ROWS {
        let abs_row = state.scroll_row + vis;
        let row_off = abs_row * COLS;
        let y = Layout::row_y(vis);
        let row_rect = Rect::new(panel.left + 1, y, Layout::HEX_SCROLLBAR.left - 1, y + ROW_H);

        if row_off >= state.data.len() && !(state.data.is_empty() && vis == 0) {
            break;
        }

        // Row background (active row or zebra)
        if abs_row == cur_row && !state.data.is_empty() {
            surf.fill_rect(row_rect, BG_ROW_CUR);
        } else if vis % 2 == 1 {
            surf.fill_rect(row_rect, BG_ROW_ALT);
        }

        // Offset column (8 hex digits)
        let off_str = format!("{row_off:08X}");
        let off_col = if abs_row == cur_row { ACCENT } else { TEXT_DIM };
        surf.draw_text_8x16(font, Layout::OFFSET_X, y + 2, &off_str, off_col, None, row_rect);

        // 16 byte cells (hex + ASCII)
        for c in 0..COLS {
            let off = row_off + c;
            if off >= state.data.len() {
                break;
            }
            let b = state.data[off];
            let is_cur = off == state.cursor;
            let in_sel = has_sel && off >= sel_start && off <= sel_end;
            let match_hit = state.is_offset_in_match(off);
            let is_dirty = state.is_byte_modified(off);
            let region = state.region_at(off);

            let hx = Layout::hex_col_x(c);
            let ax = Layout::ascii_col_x(c);
            let hex_cell = Rect::from_xywh(hx - 2, y + 1, 20, ROW_H - 2);
            let asc_cell = Rect::from_xywh(ax, y + 1, 8, ROW_H - 2);

            // Background priority: active cursor > search match > selection > dirty
            if is_cur {
                if state.edit_pane == EditPane::Hex {
                    surf.fill_rounded_rect(hex_cell, 3, BG_CUR_ACTIVE);
                    surf.draw_rounded_outline(hex_cell, 3, ACCENT);
                    surf.draw_rect_outline(asc_cell, ACCENT, 1);
                } else {
                    surf.draw_rounded_outline(hex_cell, 3, ACCENT);
                    surf.fill_rect(asc_cell, BG_CUR_ACTIVE);
                    surf.draw_rect_outline(asc_cell, ACCENT, 1);
                }
            } else if let Some(is_active_match) = match_hit {
                let bg = if is_active_match { BG_MATCH_ACTIVE } else { BG_MATCH };
                surf.fill_rounded_rect(hex_cell, 3, bg);
                surf.fill_rect(asc_cell, bg);
            } else if in_sel {
                surf.fill_rect(hex_cell, BG_SEL);
                surf.fill_rect(asc_cell, BG_SEL);
            } else if is_dirty {
                surf.fill_rounded_rect(hex_cell, 3, BG_DIRTY);
                surf.fill_rect(asc_cell, BG_DIRTY);
            }

            // Structure region subtle colored underline under hex cell
            if let Some(reg) = region {
                if !is_cur {
                    let rc = region_tone_color(reg.tone);
                    surf.fill_rect(Rect::new(hx - 1, y + ROW_H - 2, hx + 17, y + ROW_H - 1), rc);
                }
            }

            // Bookmark micro-dot at top-left of hex cell
            if state.bookmarks.iter().any(|bm| bm.offset == off) {
                surf.fill_rect(Rect::from_xywh(hx - 1, y + 1, 3, 3), COL_WARN);
            }

            // Foreground color
            let fg = if is_cur {
                Color::rgb(255, 255, 255)
            } else if match_hit.is_some() {
                Color::rgb(255, 232, 148)
            } else if is_dirty {
                Color::rgb(110, 231, 183)
            } else {
                byte_syntax_color(b)
            };

            let hex_chars = [HEX_DIGITS[(b >> 4) as usize], HEX_DIGITS[(b & 0x0F) as usize]];
            let hs = core::str::from_utf8(&hex_chars).unwrap_or("00");
            surf.draw_text_8x16(font, hx, y + 2, hs, fg, None, row_rect);

            // Active hex nibble caret underline
            if is_cur && state.edit_pane == EditPane::Hex && !state.search_focused {
                let nx = if state.low_nibble { hx + 8 } else { hx };
                surf.fill_rect(Rect::from_xywh(nx, y + ROW_H - 3, 8, 2), COL_WARN);
            }

            // ASCII representation
            let ch = if (0x20..=0x7E).contains(&b) { b } else { b'.' };
            let asc_fg = if is_cur {
                Color::rgb(255, 255, 255)
            } else if match_hit.is_some() {
                Color::rgb(255, 232, 148)
            } else if is_dirty {
                Color::rgb(110, 231, 183)
            } else if (0x20..=0x7E).contains(&b) {
                Color::rgb(214, 234, 252)
            } else {
                Color::rgb(64, 82, 108)
            };
            surf.draw_glyph_8x16(font, ax, y + 2, ch, asc_fg, None, row_rect);
        }
    }

    // Re-draw vertical dividers cleanly over zebra rows
    surf.fill_rect(
        Rect::new(Layout::SEP1_X, hdr.bottom, Layout::SEP1_X + 1, Layout::HEX_FOOTER.top),
        BORDER_SUBTLE,
    );
    surf.fill_rect(
        Rect::new(Layout::SEP2_X, hdr.bottom, Layout::SEP2_X + 1, Layout::HEX_FOOTER.top),
        BORDER_SUBTLE,
    );

    // Scrollbar
    let sb = Layout::HEX_SCROLLBAR;
    surf.fill_rounded_rect(sb, 4, Color::rgb(16, 23, 36));
    let total = state.total_rows().max(1);
    let track_h = sb.height().max(1);
    let thumb_h = ((VISIBLE_ROWS as i32 * track_h) / (total as i32)).clamp(24, track_h);
    let max_s = state.max_scroll_row();
    let thumb_y = if max_s == 0 {
        sb.top
    } else {
        sb.top + ((state.scroll_row as i32 * (track_h - thumb_h)) / (max_s as i32))
    };
    let thumb = Rect::from_xywh(sb.left + 1, thumb_y + 1, sb.width() - 2, (thumb_h - 2).max(16));
    surf.fill_rounded_rect(thumb, 3, Color::rgb(64, 92, 134));

    // Bottom format + active region strip inside Hex Panel
    let ftr = Layout::HEX_FOOTER;
    surf.fill_rect(Rect::new(ftr.left + 1, ftr.top, ftr.right - 1, ftr.bottom - 1), BG_BAR);
    surf.fill_rect(Rect::new(ftr.left + 1, ftr.top, ftr.right - 1, ftr.top + 1), BORDER_LINE);

    let badge = &state.analysis.badge;
    let bw = (fonts::text_width(Weight::Bold, 12, badge) + 12).min(170);
    let badge_r = Rect::from_xywh(ftr.left + 6, ftr.top + 2, bw, 16);
    surf.fill_rounded_rect(badge_r, 3, BG_BTN_ACTIVE);
    draw_clipped_text(surf, font, Weight::Bold, 12, badge_r.left + 6, badge_r.top, badge, ACCENT_BRIGHT, badge_r);

    let info_clip = Rect::new(badge_r.right + 8, ftr.top + 2, ftr.right - 8, ftr.bottom - 1);
    if let Some(reg) = state.region_at(state.cursor) {
        let rc = region_tone_color(reg.tone);
        surf.fill_circle(info_clip.left + 4, ftr.top + 10, 3, rc, info_clip);
        let desc = format!(
            "{} [0x{:X}..+{}]: {}",
            reg.name, reg.offset, reg.len, reg.value
        );
        draw_clipped_text(surf, font, Weight::Regular, 12, info_clip.left + 12, ftr.top + 2, &desc, TEXT_PRI, info_clip);
    } else {
        draw_clipped_text(
            surf,
            font,
            Weight::Regular,
            12,
            info_clip.left,
            ftr.top + 2,
            &state.analysis.summary,
            TEXT_MUTED,
            info_clip,
        );
    }
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HexViewState,
    pointer: PointerUi,
) {
    let sb = Layout::SIDEBAR;
    surf.fill_rounded_rect(sb, 6, BG_PANEL);
    surf.draw_rounded_outline(sb, 6, BORDER_LINE);

    // 3 Sidebar Tabs
    for (tab, label) in [
        (SidebarTab::Inspect, "Inspect"),
        (SidebarTab::Struct, "Struct"),
        (SidebarTab::Files, "Files"),
    ] {
        let r = Layout::sidebar_tab(tab);
        let active = state.sidebar_tab == tab;
        let hovered = pointer.hover == Some(HitTarget::SidebarTab(tab));
        let fill = if active {
            BG_PANEL
        } else if hovered {
            Color::rgb(28, 39, 58)
        } else {
            BG_BAR
        };
        surf.fill_rect(Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom), fill);
        if active {
            surf.fill_rect(Rect::new(r.left + 4, r.bottom - 2, r.right - 4, r.bottom), ACCENT);
        } else {
            surf.fill_rect(Rect::new(r.left, r.bottom - 1, r.right, r.bottom), BORDER_LINE);
        }
        let tw = fonts::text_width(Weight::Bold, 12, label);
        let tx = r.left + (r.width() - tw) / 2;
        let ty = r.top + (r.height() - FONT_H) / 2;
        draw_clipped_text(
            surf,
            font,
            Weight::Bold,
            12,
            tx,
            ty,
            label,
            if active { ACCENT_BRIGHT } else { TEXT_MUTED },
            r,
        );
    }

    match state.sidebar_tab {
        SidebarTab::Inspect => draw_tab_inspect(surf, font, state, pointer),
        SidebarTab::Struct => draw_tab_struct(surf, font, state, pointer),
        SidebarTab::Files => draw_tab_files(surf, font, state, pointer),
    }
}

fn draw_tab_inspect(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HexViewState,
    pointer: PointerUi,
) {
    let insp = state.inspect_cursor();

    // Header Card: Offset + Endianness badge
    let hc = Layout::INSP_HEADER_CARD;
    surf.fill_rounded_rect(hc, 5, BG_INSET);
    surf.draw_rounded_outline(hc, 5, BORDER_SUBTLE);
    let off_txt = format!("0x{:08X}", insp.offset);
    draw_clipped_text(surf, font, Weight::Bold, 14, hc.left + 8, hc.top + 6, &off_txt, ACCENT_BRIGHT, hc);
    let dec_txt = format!("#{}", insp.offset);
    let dec_clip = Rect::new(hc.left + 92, hc.top, Layout::INSP_ENDIAN_BADGE.left - 4, hc.bottom);
    draw_clipped_text(surf, font, Weight::Regular, 12, hc.left + 94, hc.top + 7, &dec_txt, TEXT_MUTED, dec_clip);

    let eb = Layout::INSP_ENDIAN_BADGE;
    let eb_col = if state.endian == Endian::Little { ACCENT } else { COL_WARN };
    draw_pill_btn(
        surf,
        font,
        eb,
        state.endian.label().split(' ').next().unwrap_or("LE"),
        true,
        pointer.hover == Some(HitTarget::InspectorEndianBadge),
        Some(eb_col),
        true,
    );

    // 8-Bit Interactive Bit Toggle Card
    let bc = Layout::INSP_BITS_CARD;
    surf.fill_rounded_rect(bc, 5, BG_INSET);
    surf.draw_rounded_outline(bc, 5, BORDER_SUBTLE);
    let byte_val = insp.byte.unwrap_or(0);
    let bits_hdr = format!("BITS (click)   0x{byte_val:02X}  oct {byte_val:03o}");
    draw_clipped_text(surf, font, Weight::Regular, 12, bc.left + 7, bc.top + 2, &bits_hdr, TEXT_MUTED, bc);

    for i in 0..8usize {
        let bit_idx = (7 - i) as u8;
        let is_set = ((byte_val >> bit_idx) & 1) != 0;
        let br = Layout::bit_box(i);
        let hovered = pointer.hover == Some(HitTarget::InspectorBit(bit_idx));
        let fill = if is_set {
            BG_BTN_ACTIVE
        } else if hovered {
            BG_BTN_HOVER
        } else {
            Color::rgb(20, 28, 43)
        };
        let border = if is_set {
            ACCENT
        } else if hovered {
            Color::rgb(82, 112, 156)
        } else {
            BORDER_SUBTLE
        };
        surf.fill_rounded_rect(br, 3, fill);
        surf.draw_rounded_outline(br, 3, border);
        let bit_ch = if is_set { "1" } else { "0" };
        let fg = if is_set { ACCENT_BRIGHT } else { TEXT_DIM };
        surf.draw_text_8x16(font, br.left + 8, br.top + 2, bit_ch, fg, None, br);
    }

    // 10-Row Live Data Inspector Table
    let tbl = Layout::INSP_TABLE;
    surf.fill_rounded_rect(tbl, 5, BG_INSET);
    surf.draw_rounded_outline(tbl, 5, BORDER_SUBTLE);
    for r in 0..10usize {
        let rr = Layout::insp_row(r);
        let hovered = pointer.hover == Some(HitTarget::InspectorRow(r));
        if hovered {
            surf.fill_rect(rr, Color::rgb(26, 40, 64));
        } else if r % 2 == 1 {
            surf.fill_rect(rr, BG_ROW_ALT);
        }
        let (label, val, _span) = insp.row_entry(r);
        let ty = rr.top + 2;
        draw_clipped_text(
            surf,
            font,
            Weight::Bold,
            12,
            rr.left + 6,
            ty,
            label,
            if r >= 7 { COL_TEAL } else { TEXT_MUTED },
            Rect::new(rr.left + 4, rr.top, rr.left + 64, rr.bottom),
        );
        let val_clip = Rect::new(rr.left + 62, rr.top, rr.right - 4, rr.bottom);
        let val_col = if val == "--" {
            TEXT_DIM
        } else if r == 9 {
            COL_PINK
        } else if r == 7 || r == 8 {
            COL_WARN
        } else {
            TEXT_PRI
        };
        draw_clipped_text(surf, font, Weight::Regular, 12, rr.left + 64, ty, val, val_col, val_clip);
    }

    // Selection / File Checksum & Byte Composition Card
    let sc = Layout::INSP_STATS_CARD;
    surf.fill_rounded_rect(sc, 5, BG_INSET);
    surf.draw_rounded_outline(sc, 5, BORDER_SUBTLE);
    draw_clipped_text(
        surf,
        font,
        Weight::Bold,
        12,
        sc.left + 7,
        sc.top + 3,
        &insp.scope_label,
        ACCENT_BRIGHT,
        Rect::new(sc.left + 5, sc.top, sc.right - 64, sc.top + 20),
    );
    let asc_tag = format!("ASC {}%", insp.ascii_pct);
    let asc_w = fonts::text_width(Weight::Bold, 12, &asc_tag);
    draw_clipped_text(surf, font, Weight::Bold, 12, sc.right - asc_w - 6, sc.top + 3, &asc_tag, COL_OK, sc);
    let crc_line = format!("CRC32: 0x{:08X}", insp.crc32);
    draw_clipped_text(surf, font, Weight::Regular, 12, sc.left + 7, sc.top + 20, &crc_line, TEXT_PRI, sc);
    let sum_line = format!(
        "Sum8: {:02X}  XOR8: {:02X}  Null {}%",
        insp.sum8, insp.xor8, insp.null_pct
    );
    draw_clipped_text(surf, font, Weight::Regular, 12, sc.left + 7, sc.top + 37, &sum_line, TEXT_MUTED, sc);

    // Visual composition meter (ASCII / Null / Binary)
    let bar = Rect::new(sc.left + 7, sc.top + 58, sc.right - 7, sc.top + 66);
    surf.fill_rounded_rect(bar, 3, Color::rgb(34, 48, 72));
    let bw = bar.width();
    let asc_w = (bw * insp.ascii_pct as i32) / 100;
    let nul_w = (bw * insp.null_pct as i32) / 100;
    if asc_w > 0 {
        surf.fill_rect(Rect::from_xywh(bar.left, bar.top, asc_w, bar.height()), COL_OK);
    }
    if nul_w > 0 {
        surf.fill_rect(
            Rect::from_xywh(bar.left + asc_w, bar.top, nul_w.min(bw - asc_w), bar.height()),
            TEXT_DIM,
        );
    }
    let bin_x = bar.left + asc_w + nul_w;
    if bin_x < bar.right {
        surf.fill_rect(Rect::new(bin_x, bar.top, bar.right, bar.bottom), ACCENT);
    }

    // Bottom Quick Structure Jump + Buffer Edit Tools
    let tc = Layout::INSP_TOOLS_CARD;
    surf.fill_rounded_rect(tc, 5, BG_INSET);
    surf.draw_rounded_outline(tc, 5, BORDER_SUBTLE);

    for idx in 0..2usize {
        let btn = Layout::quick_jump_btn(idx);
        let target_region = state.quick_jump_region(idx);
        let lbl = target_region
            .map(|r| truncate_prefix_chars(r.name.as_str(), 13))
            .unwrap_or("Start 0x0");
        draw_pill_btn(
            surf,
            font,
            btn,
            lbl,
            false,
            pointer.hover == Some(HitTarget::QuickJump(idx)),
            None,
            target_region.is_some(),
        );
    }

    draw_pill_btn(
        surf,
        font,
        Layout::APPEND_ROW_BTN,
        "+16 Bytes",
        false,
        pointer.hover == Some(HitTarget::AppendRowBtn),
        None,
        true,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::ZERO_SEL_BTN,
        "Zero Sel",
        false,
        pointer.hover == Some(HitTarget::ZeroSelBtn),
        None,
        !state.data.is_empty(),
    );
}

fn draw_tab_struct(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HexViewState,
    pointer: PointerUi,
) {
    let hdr_clip = Rect::from_xywh(594, 102, 228, 18);
    let total_fields = state.analysis.regions.len();
    let hdr_txt = if total_fields > STRUCT_VISIBLE_ROWS {
        let first = state.struct_scroll + 1;
        let last = (state.struct_scroll + STRUCT_VISIBLE_ROWS).min(total_fields);
        format!("PARSED FIELDS ({total_fields}) [{first}-{last}]")
    } else {
        format!("PARSED FIELDS ({total_fields})")
    };
    draw_clipped_text(surf, font, Weight::Bold, 12, 596, 102, &hdr_txt, ACCENT_BRIGHT, hdr_clip);

    let list = Layout::STRUCT_LIST;
    surf.fill_rounded_rect(list, 5, BG_INSET);
    surf.draw_rounded_outline(list, 5, BORDER_SUBTLE);

    if state.analysis.regions.is_empty() {
        draw_clipped_text(surf, font, Weight::Regular, 12, list.left + 8, list.top + 8, "No structure fields.", TEXT_DIM, list);
    } else {
        for vis in 0..STRUCT_VISIBLE_ROWS {
            let idx = state.struct_scroll + vis;
            let Some(reg) = state.analysis.regions.get(idx) else {
                break;
            };
            let rr = Layout::struct_row(vis);
            let active = state.cursor >= reg.offset && state.cursor < reg.offset + reg.len;
            let hovered = pointer.hover == Some(HitTarget::StructRow(idx));
            if active {
                surf.fill_rect(rr, BG_BTN_ACTIVE);
            } else if hovered {
                surf.fill_rect(rr, Color::rgb(26, 40, 64));
            } else if vis % 2 == 1 {
                surf.fill_rect(rr, BG_ROW_ALT);
            }

            let dot_col = region_tone_color(reg.tone);
            surf.fill_circle(rr.left + 8, rr.top + 10, 3, dot_col, rr);

            let name_clip = Rect::new(rr.left + 15, rr.top, rr.left + 126, rr.bottom);
            draw_clipped_text(
                surf,
                font,
                Weight::Bold,
                12,
                rr.left + 15,
                rr.top + 3,
                &reg.name,
                if active { Color::rgb(255, 255, 255) } else { TEXT_PRI },
                name_clip,
            );
            let val_clip = Rect::new(rr.left + 126, rr.top, rr.right - 4, rr.bottom);
            draw_clipped_text(
                surf,
                font,
                Weight::Regular,
                12,
                rr.left + 128,
                rr.top + 3,
                &reg.value,
                if active { ACCENT_BRIGHT } else { TEXT_MUTED },
                val_clip,
            );
        }
    }

    // Bookmarks section
    draw_clipped_text(
        surf,
        font,
        Weight::Bold,
        12,
        596,
        374,
        &format!("BOOKMARKS ({})", state.bookmarks.len()),
        COL_WARN,
        Rect::from_xywh(594, 372, 134, 20),
    );
    draw_pill_btn(
        surf,
        font,
        Layout::BMK_ADD_BTN,
        "+Add",
        false,
        pointer.hover == Some(HitTarget::BookmarkAddBtn),
        Some(COL_WARN),
        !state.data.is_empty(),
    );
    draw_pill_btn(
        surf,
        font,
        Layout::BMK_DEL_BTN,
        "Del",
        false,
        pointer.hover == Some(HitTarget::BookmarkDelBtn),
        None,
        state.selected_bookmark.is_some(),
    );

    let bl = Layout::BMK_LIST;
    surf.fill_rounded_rect(bl, 5, BG_INSET);
    surf.draw_rounded_outline(bl, 5, BORDER_SUBTLE);
    if state.bookmarks.is_empty() {
        draw_clipped_text(
            surf,
            font,
            Weight::Regular,
            12,
            bl.left + 8,
            bl.top + 8,
            "Press Ctrl+B or +Add to bookmark.",
            TEXT_DIM,
            bl,
        );
    } else {
        for vis in 0..BOOKMARK_VISIBLE_ROWS {
            let Some(bm) = state.bookmarks.get(vis) else {
                break;
            };
            let rr = Layout::bookmark_row(vis);
            let sel = state.selected_bookmark == Some(vis);
            let hovered = pointer.hover == Some(HitTarget::BookmarkRow(vis));
            if sel {
                surf.fill_rect(rr, Color::rgb(64, 48, 22));
            } else if hovered {
                surf.fill_rect(rr, Color::rgb(26, 40, 64));
            } else if vis % 2 == 1 {
                surf.fill_rect(rr, BG_ROW_ALT);
            }
            let off_s = format!("0x{:04X}", bm.offset);
            let off_clip = Rect::new(rr.left + 4, rr.top, rr.left + 58, rr.bottom);
            draw_clipped_text(surf, font, Weight::Bold, 12, rr.left + 6, rr.top + 3, &off_s, COL_WARN, off_clip);
            let lbl_clip = Rect::new(rr.left + 58, rr.top, rr.right - 4, rr.bottom);
            draw_clipped_text(surf, font, Weight::Regular, 12, rr.left + 60, rr.top + 3, &bm.label, TEXT_PRI, lbl_clip);
        }
    }
}

fn draw_tab_files(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HexViewState,
    pointer: PointerUi,
) {
    // Current path pill (char-boundary safe for UTF-8 directory names)
    let pb = Layout::FILES_PATH_BOX;
    surf.fill_rounded_rect(pb, 4, BG_INSET);
    surf.draw_rounded_outline(pb, 4, BORDER_SUBTLE);
    let path_str = if state.browse_dir.chars().count() > 28 {
        format!("...{}", truncate_suffix_chars(&state.browse_dir, 25))
    } else {
        state.browse_dir.clone()
    };
    draw_clipped_text(
        surf,
        font,
        Weight::Regular,
        12,
        pb.left + 6,
        pb.top + 3,
        &path_str,
        ACCENT_BRIGHT,
        Rect::new(pb.left + 4, pb.top, pb.right - 4, pb.bottom),
    );

    draw_pill_btn(surf, font, Layout::FILES_UP_BTN, "Up", false, pointer.hover == Some(HitTarget::FilesUpBtn), None, state.browse_dir != "/home");
    draw_pill_btn(surf, font, Layout::FILES_HOME_BTN, "/home", false, pointer.hover == Some(HitTarget::FilesHomeBtn), None, true);
    draw_pill_btn(surf, font, Layout::FILES_SAMPLES_BTN, "Samples", false, pointer.hover == Some(HitTarget::FilesSamplesBtn), None, true);
    draw_pill_btn(surf, font, Layout::FILES_NEW_BTN, "New", false, pointer.hover == Some(HitTarget::FilesNewBtn), None, true);

    let fl = Layout::FILES_LIST;
    surf.fill_rounded_rect(fl, 5, BG_INSET);
    surf.draw_rounded_outline(fl, 5, BORDER_SUBTLE);

    if state.file_entries.is_empty() {
        draw_clipped_text(
            surf,
            font,
            Weight::Regular,
            12,
            fl.left + 8,
            fl.top + 10,
            "No files in this directory.",
            TEXT_DIM,
            fl,
        );
    } else {
        for vis in 0..FILE_VISIBLE_ROWS {
            let idx = state.file_scroll + vis;
            let Some(ent) = state.file_entries.get(idx) else {
                break;
            };
            let rr = Layout::file_row(vis);
            let hovered = pointer.hover == Some(HitTarget::FileRow(idx));
            let is_open = !ent.is_dir && state.file_name.eq_ignore_ascii_case(&ent.name);
            if is_open {
                surf.fill_rect(rr, BG_BTN_ACTIVE);
            } else if hovered {
                surf.fill_rect(rr, Color::rgb(26, 40, 64));
            } else if vis % 2 == 1 {
                surf.fill_rect(rr, BG_ROW_ALT);
            }

            if ent.is_dir {
                draw_clipped_text(surf, font, Weight::Bold, 12, rr.left + 6, rr.top + 3, "[DIR]", COL_WARN, rr);
                let nc = Rect::new(rr.left + 44, rr.top, rr.right - 4, rr.bottom);
                draw_clipped_text(surf, font, Weight::Regular, 12, rr.left + 46, rr.top + 3, &ent.name, TEXT_PRI, nc);
            } else {
                let nc = Rect::new(rr.left + 6, rr.top, rr.right - 58, rr.bottom);
                draw_clipped_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    rr.left + 6,
                    rr.top + 3,
                    &ent.name,
                    if is_open { ACCENT_BRIGHT } else { TEXT_PRI },
                    nc,
                );
                let sz = format_size(ent.size);
                let szw = fonts::text_width(Weight::Regular, 12, &sz);
                draw_clipped_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    (rr.right - szw - 5).max(rr.right - 56),
                    rr.top + 3,
                    &sz,
                    TEXT_MUTED,
                    rr,
                );
            }
        }
    }

    draw_pill_btn(
        surf,
        font,
        Layout::FILES_SAVEAS_BTN,
        "Save to /home",
        state.is_dirty(),
        pointer.hover == Some(HitTarget::FilesSaveAsBtn),
        Some(COL_OK),
        true,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::FILES_REFRESH_BTN,
        "Refresh",
        false,
        pointer.hover == Some(HitTarget::FilesRefreshBtn),
        None,
        true,
    );
}

fn draw_statusbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &HexViewState) {
    let sb = Layout::STATUSBAR;
    surf.fill_rect(sb, BG_BAR);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), BORDER_LINE);

    let dot = match state.status_tone {
        StatusTone::Ok => COL_OK,
        StatusTone::Info => ACCENT,
        StatusTone::Warn => COL_WARN,
        StatusTone::Error => COL_ERR,
    };
    surf.fill_circle(sb.left + 12, sb.top + 14, 4, dot, sb);

    let msg_clip = Rect::new(sb.left + 22, sb.top + 4, sb.right - 265, sb.bottom - 2);
    draw_clipped_text(surf, font, Weight::Regular, 12, sb.left + 22, sb.top + 6, &state.status_msg, TEXT_PRI, msg_clip);

    let (s, e) = state.selection_range();
    let sel_info = if !state.data.is_empty() && e > s {
        format!("Sel {}B", e - s + 1)
    } else {
        format!("0x{:04X}/{}", state.cursor, format_size(state.data.len() as u64))
    };
    let dirty_txt = if state.is_dirty() { "MOD" } else { "OK" };
    let right_txt = format!(
        "{sel_info}  |  {}  |  {}  |  {dirty_txt}",
        state.edit_pane.short(),
        state.endian.short(),
    );
    let rw = fonts::text_width(Weight::Bold, 12, &right_txt);
    let rx = (sb.right - rw - 10).max(sb.right - 260);
    let right_col = if state.is_dirty() { COL_WARN } else { TEXT_MUTED };
    draw_clipped_text(surf, font, Weight::Bold, 12, rx, sb.top + 6, &right_txt, right_col, sb);
}
