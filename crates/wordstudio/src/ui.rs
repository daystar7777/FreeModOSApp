//! FreeModOS `uitk` zero-float renderer for WordStudio Pro (`target_os = "none"`).
//!
//! Renders an Office-inspired dual-row ribbon, Outline/Files sidebar, centered A4 paper
//! canvas with Paper Light & Studio Dark themes, styled headings, inline formatting,
//! interactive bordered tables, page-break dividers, Find & Replace bar, and status bar.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    coast::Icon,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    BlockLayoutKind, FocusTarget, HitTarget, Layout, PaperTheme, Ribbon1Btn, Ribbon2Btn,
    SidebarTab, WordStudioState, MAX_SIDEBAR_ROWS, PAPER_CONTENT_W, PAPER_MARGIN_X,
    PAPER_OUTER_PAD_Y, PAPER_W,
};
use crate::model::{clamp_char_boundary, Align, DocBlock, ParaStyle};

#[derive(Clone, Copy)]
struct Palette {
    ribbon_bg: Color,
    ribbon2_bg: Color,
    sidebar_bg: Color,
    desk_bg: Color,
    paper_bg: Color,
    paper_shadow: Color,
    paper_border: Color,
    panel_border: Color,
    btn_bg: Color,
    btn_hover: Color,
    btn_active: Color,
    btn_active_text: Color,
    input_bg: Color,
    input_focus: Color,
    accent: Color,
    accent_soft: Color,
    text: Color,
    muted: Color,
    paper_text: Color,
    paper_muted: Color,
    h1_ink: Color,
    h2_ink: Color,
    h3_ink: Color,
    quote_bg: Color,
    quote_bar: Color,
    code_bg: Color,
    code_border: Color,
    tbl_hdr_bg: Color,
    tbl_alt_bg: Color,
    tbl_border: Color,
    tbl_active_cell: Color,
    sel_bg: Color,
    caret: Color,
    err_fg: Color,
    ok_fg: Color,
}

impl Palette {
    fn for_theme(theme: PaperTheme) -> Self {
        match theme {
            PaperTheme::PaperLight => Self {
                ribbon_bg: Color::rgb(245, 247, 251),
                ribbon2_bg: Color::rgb(238, 242, 249),
                sidebar_bg: Color::rgb(244, 246, 250),
                desk_bg: Color::rgb(219, 226, 236),
                paper_bg: Color::rgb(255, 255, 255),
                paper_shadow: Color::rgb(190, 200, 214),
                paper_border: Color::rgb(203, 213, 225),
                panel_border: Color::rgb(203, 213, 225),
                btn_bg: Color::rgb(255, 255, 255),
                btn_hover: Color::rgb(226, 236, 252),
                btn_active: Color::rgb(29, 78, 216),
                btn_active_text: Color::rgb(255, 255, 255),
                input_bg: Color::rgb(255, 255, 255),
                input_focus: Color::rgb(37, 99, 235),
                accent: Color::rgb(29, 78, 216),
                accent_soft: Color::rgb(219, 234, 254),
                text: Color::rgb(15, 23, 42),
                muted: Color::rgb(100, 116, 139),
                paper_text: Color::rgb(23, 31, 46),
                paper_muted: Color::rgb(116, 130, 150),
                h1_ink: Color::rgb(29, 78, 216),
                h2_ink: Color::rgb(30, 64, 175),
                h3_ink: Color::rgb(51, 65, 85),
                quote_bg: Color::rgb(241, 245, 249),
                quote_bar: Color::rgb(59, 130, 246),
                code_bg: Color::rgb(241, 245, 249),
                code_border: Color::rgb(203, 213, 225),
                tbl_hdr_bg: Color::rgb(226, 232, 240),
                tbl_alt_bg: Color::rgb(248, 250, 252),
                tbl_border: Color::rgb(148, 163, 184),
                tbl_active_cell: Color::rgb(219, 234, 254),
                sel_bg: Color::rgb(191, 219, 254),
                caret: Color::rgb(29, 78, 216),
                err_fg: Color::rgb(185, 28, 28),
                ok_fg: Color::rgb(21, 128, 61),
            },
            PaperTheme::StudioDark => Self {
                ribbon_bg: Color::rgb(18, 24, 38),
                ribbon2_bg: Color::rgb(24, 32, 50),
                sidebar_bg: Color::rgb(17, 23, 36),
                desk_bg: Color::rgb(11, 15, 25),
                paper_bg: Color::rgb(24, 31, 46),
                paper_shadow: Color::rgb(6, 9, 16),
                paper_border: Color::rgb(46, 59, 86),
                panel_border: Color::rgb(43, 55, 80),
                btn_bg: Color::rgb(33, 44, 66),
                btn_hover: Color::rgb(46, 62, 92),
                btn_active: Color::rgb(37, 99, 235),
                btn_active_text: Color::rgb(248, 250, 252),
                input_bg: Color::rgb(13, 18, 29),
                input_focus: Color::rgb(96, 165, 250),
                accent: Color::rgb(96, 165, 250),
                accent_soft: Color::rgb(30, 58, 108),
                text: Color::rgb(232, 240, 252),
                muted: Color::rgb(140, 158, 186),
                paper_text: Color::rgb(226, 235, 248),
                paper_muted: Color::rgb(138, 156, 184),
                h1_ink: Color::rgb(147, 197, 253),
                h2_ink: Color::rgb(96, 165, 250),
                h3_ink: Color::rgb(203, 213, 225),
                quote_bg: Color::rgb(31, 42, 62),
                quote_bar: Color::rgb(96, 165, 250),
                code_bg: Color::rgb(15, 21, 34),
                code_border: Color::rgb(52, 67, 96),
                tbl_hdr_bg: Color::rgb(35, 48, 72),
                tbl_alt_bg: Color::rgb(28, 37, 56),
                tbl_border: Color::rgb(66, 84, 118),
                tbl_active_cell: Color::rgb(30, 64, 125),
                sel_bg: Color::rgb(37, 78, 146),
                caret: Color::rgb(147, 197, 253),
                err_fg: Color::rgb(251, 113, 133),
                ok_fg: Color::rgb(74, 222, 128),
            },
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
    state: &WordStudioState,
    ptr: PointerUi,
) {
    let pal = Palette::for_theme(state.theme);
    widgets::draw_window_frame_with_icon(surf, font, "WordStudio Pro", active, true, Icon::Documents);

    draw_ribbon1(surf, font, state, ptr, &pal);
    draw_ribbon2(surf, font, state, ptr, &pal);
    if state.find_bar_open {
        draw_findbar(surf, font, state, ptr, &pal);
    }
    draw_sidebar(surf, font, state, ptr, &pal);
    draw_paper_viewport(surf, font, state, &pal);
    draw_statusbar(surf, font, state, &pal);
}

fn ellipsize_to_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) + ell_w > max_w {
            out.pop();
            break;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

fn wrap_cell_ranges(weight: Weight, px: u16, text: &str, max_w: i32) -> Vec<(usize, usize)> {
    let max_w = max_w.max(20);
    let mut lines = Vec::new();
    if text.is_empty() {
        lines.push((0, 0));
        return lines;
    }
    let bytes = text.as_bytes();
    let mut line_start = 0usize;
    let mut pos = 0usize;
    let mut last_space_after: Option<usize> = None;

    while pos < bytes.len() {
        let ch = text[pos..].chars().next().unwrap_or(' ');
        let clen = ch.len_utf8();
        if ch == '\n' {
            lines.push((line_start, pos));
            pos += clen;
            line_start = pos;
            last_space_after = None;
            continue;
        }
        let next_pos = pos + clen;
        if pos > line_start && fonts::text_width(weight, px, &text[line_start..next_pos]) > max_w {
            if let Some(sp_end) = last_space_after {
                if sp_end > line_start {
                    lines.push((line_start, sp_end));
                    line_start = sp_end;
                    last_space_after = None;
                    continue;
                }
            }
            lines.push((line_start, pos));
            line_start = pos;
            last_space_after = None;
            continue;
        }
        if ch == ' ' {
            last_space_after = Some(next_pos);
        }
        pos = next_pos;
    }
    if line_start <= bytes.len() {
        lines.push((line_start, bytes.len()));
    }
    lines
}

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
    enabled: bool,
    bold_label: bool,
    pal: &Palette,
) {
    let bg = if selected {
        pal.btn_active
    } else if hovered && enabled {
        pal.btn_hover
    } else {
        pal.btn_bg
    };
    let fg = if !enabled {
        pal.muted
    } else if selected {
        pal.btn_active_text
    } else {
        pal.text
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, if selected { pal.btn_active } else { pal.panel_border });

    let weight = if bold_label || selected {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let tw = fonts::text_width(weight, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(3);
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    fonts::draw_text(surf, font, weight, 12, tx, ty, label, fg, rect);
}

fn draw_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    pal: &Palette,
) {
    surf.fill_rounded_rect(rect, 4, pal.input_bg);
    surf.draw_rounded_outline(
        rect,
        4,
        if focused {
            pal.input_focus
        } else {
            pal.panel_border
        },
    );
    let inner = Rect::new(rect.left + 6, rect.top + 2, rect.right - 6, rect.bottom - 2);
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    if value.is_empty() {
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, placeholder, pal.muted, inner);
    } else {
        // Show trailing portion if string exceeds box width
        let tw = fonts::text_width(Weight::Regular, 12, value);
        let shift = (tw - inner.width() + 6).max(0);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left - shift,
            ty,
            value,
            pal.text,
            inner,
        );
        if focused {
            let cx = (inner.left + tw - shift).clamp(inner.left, inner.right - 2);
            surf.fill_rect(Rect::from_xywh(cx, rect.top + 4, 2, rect.height() - 8), pal.caret);
        }
    }
    if focused && value.is_empty() {
        surf.fill_rect(Rect::from_xywh(inner.left, rect.top + 4, 2, rect.height() - 8), pal.caret);
    }
}

fn draw_ribbon1(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &WordStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::ribbon1_bar();
    surf.fill_rect(bar, pal.ribbon_bg);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), pal.panel_border);

    let items = [
        (Ribbon1Btn::New, "New", false, true),
        (
            Ribbon1Btn::OpenHome,
            "Open",
            state.sidebar_tab == SidebarTab::Files,
            true,
        ),
        (Ribbon1Btn::SaveDocx, "Save DOCX", false, true),
        (Ribbon1Btn::ExportPdf, "Export PDF", false, true),
        (Ribbon1Btn::ExportMd, "Export MD", false, true),
        (Ribbon1Btn::Undo, "Undo", false, state.can_undo()),
        (Ribbon1Btn::Redo, "Redo", false, state.can_redo()),
        (Ribbon1Btn::Find, "Find", state.find_bar_open, true),
        (
            Ribbon1Btn::Theme,
            state.theme.label(),
            state.theme == PaperTheme::StudioDark,
            true,
        ),
    ];

    for (btn, lbl, sel, en) in items {
        let r = Layout::ribbon1_btn(btn);
        let hov = ptr.hover == Some(HitTarget::Ribbon1(btn));
        draw_pill_btn(
            surf,
            font,
            r,
            lbl,
            sel,
            hov,
            en,
            btn == Ribbon1Btn::SaveDocx,
            pal,
        );
    }

    // Divider line
    surf.fill_rect(Rect::from_xywh(342, bar.top + 7, 1, bar.height() - 14), pal.panel_border);

    draw_input_box(
        surf,
        font,
        Layout::path_input_rect(),
        &state.file_path,
        "/home/document.docx",
        state.focus == FocusTarget::PathInput,
        pal,
    );
}

fn draw_ribbon2(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &WordStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::ribbon2_bar();
    surf.fill_rect(bar, pal.ribbon2_bg);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), pal.panel_border);

    let st = state.active_style();
    let in_para = st.is_some();
    let in_tbl = matches!(state.active_block(), DocBlock::Table(_));

    let items: [(Ribbon2Btn, &str, bool, bool, bool); 18] = [
        (Ribbon2Btn::Normal, "Normal", st == Some(ParaStyle::Normal), in_para, false),
        (Ribbon2Btn::H1, "H1", st == Some(ParaStyle::Heading1), in_para, true),
        (Ribbon2Btn::H2, "H2", st == Some(ParaStyle::Heading2), in_para, true),
        (Ribbon2Btn::H3, "H3", st == Some(ParaStyle::Heading3), in_para, true),
        (Ribbon2Btn::Quote, "Quote", st == Some(ParaStyle::Quote), in_para, false),
        (Ribbon2Btn::Code, "Code", st == Some(ParaStyle::Code), in_para, false),
        (Ribbon2Btn::Bold, "B", state.typing_fmt.bold, in_para, true),
        (Ribbon2Btn::Italic, "I", state.typing_fmt.italic, in_para, false),
        (Ribbon2Btn::Underline, "U", state.typing_fmt.underline, in_para, false),
        (Ribbon2Btn::Color, "Ink", false, in_para, false),
        (Ribbon2Btn::Bullet, "Bullet", st == Some(ParaStyle::Bullet), in_para, false),
        (Ribbon2Btn::Numbered, "Num", st == Some(ParaStyle::Numbered), in_para, false),
        (
            Ribbon2Btn::Align,
            state.active_align().short_label(),
            false,
            in_para,
            false,
        ),
        (Ribbon2Btn::InsertTable, "+Table", false, true, false),
        (Ribbon2Btn::AddRow, "+Row", false, in_tbl, false),
        (Ribbon2Btn::AddCol, "+Col", false, in_tbl, false),
        (Ribbon2Btn::DelRow, "-Row", false, in_tbl, false),
        (Ribbon2Btn::PageBreak, "PageBrk", false, true, false),
    ];

    for (btn, lbl, sel, en, bold_lbl) in items {
        let r = Layout::ribbon2_btn(btn);
        let hov = ptr.hover == Some(HitTarget::Ribbon2(btn));
        draw_pill_btn(surf, font, r, lbl, sel, hov, en, bold_lbl, pal);
        if btn == Ribbon2Btn::Color {
            // Paint crisp ink swatch underline inside the Ink button
            let sw_col = state
                .typing_fmt
                .color_xrgb
                .map(Color::from_xrgb_u32)
                .unwrap_or(pal.text);
            surf.fill_rect(
                Rect::from_xywh(r.left + 8, r.bottom - 5, r.width() - 16, 3),
                sw_col,
            );
        }
    }

    for sx in [278, 432, 592] {
        surf.fill_rect(Rect::from_xywh(sx, bar.top + 6, 1, bar.height() - 12), pal.panel_border);
    }
}

fn draw_findbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &WordStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::find_bar();
    surf.fill_rect(bar, pal.ribbon_bg);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), pal.panel_border);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        10,
        bar.top + 9,
        "Find:",
        pal.muted,
        bar,
    );
    draw_input_box(
        surf,
        font,
        Layout::find_input_rect(),
        &state.find_query,
        "Search text...",
        state.focus == FocusTarget::FindInput,
        pal,
    );

    let mrect = Layout::find_matches_rect();
    let mtxt = if state.find_query.is_empty() {
        String::from("0 found")
    } else if state.find_matches.is_empty() {
        String::from("0 / 0")
    } else {
        format!(
            "{} / {}",
            (state.active_match % state.find_matches.len()) + 1,
            state.find_matches.len()
        )
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        mrect.left + 4,
        mrect.top + 4,
        &mtxt,
        if state.find_matches.is_empty() && !state.find_query.is_empty() {
            pal.err_fg
        } else {
            pal.muted
        },
        mrect,
    );

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        354,
        bar.top + 9,
        "Replace:",
        pal.muted,
        bar,
    );
    draw_input_box(
        surf,
        font,
        Layout::replace_input_rect(),
        &state.replace_query,
        "Replacement...",
        state.focus == FocusTarget::ReplaceInput,
        pal,
    );

    let has_m = !state.find_matches.is_empty();
    draw_pill_btn(
        surf,
        font,
        Layout::find_next_rect(),
        "Next",
        false,
        ptr.hover == Some(HitTarget::FindNext),
        has_m,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::replace_one_rect(),
        "Replace",
        false,
        ptr.hover == Some(HitTarget::ReplaceOne),
        has_m,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::replace_all_rect(),
        "All",
        false,
        ptr.hover == Some(HitTarget::ReplaceAll),
        has_m,
        false,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        Layout::find_close_rect(),
        "X",
        false,
        ptr.hover == Some(HitTarget::FindClose),
        true,
        true,
        pal,
    );
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &WordStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let sb = Layout::sidebar_rect(state.find_bar_open);
    surf.fill_rect(sb, pal.sidebar_bg);
    surf.fill_rect(Rect::new(sb.right - 1, sb.top, sb.right, sb.bottom), pal.panel_border);

    let out_tab = Layout::sidebar_tab_rect(SidebarTab::Outline, state.find_bar_open);
    let fil_tab = Layout::sidebar_tab_rect(SidebarTab::Files, state.find_bar_open);
    draw_pill_btn(
        surf,
        font,
        out_tab,
        "Outline",
        state.sidebar_tab == SidebarTab::Outline,
        ptr.hover == Some(HitTarget::SidebarTab(SidebarTab::Outline)),
        true,
        true,
        pal,
    );
    draw_pill_btn(
        surf,
        font,
        fil_tab,
        "Files",
        state.sidebar_tab == SidebarTab::Files,
        ptr.hover == Some(HitTarget::SidebarTab(SidebarTab::Files)),
        true,
        true,
        pal,
    );

    match state.sidebar_tab {
        SidebarTab::Outline => {
            let outline = state.outline();
            if outline.is_empty() {
                let clip = Rect::new(sb.left + 10, out_tab.bottom + 14, sb.right - 10, sb.bottom - 8);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    clip.left,
                    clip.top,
                    "Add H1-H3 headings",
                    pal.muted,
                    clip,
                );
            } else {
                let vis = outline.len().saturating_sub(state.sidebar_scroll).min(MAX_SIDEBAR_ROWS);
                for slot in 0..vis {
                    let idx = state.sidebar_scroll + slot;
                    let item = &outline[idx];
                    let r = Layout::sidebar_row_rect(SidebarTab::Outline, state.find_bar_open, slot)
                        .intersect(sb);
                    if r.height() <= 0 {
                        continue;
                    }
                    let selected = state.cursor.block == item.block_idx;
                    let hov = ptr.hover == Some(HitTarget::OutlineRow(idx));
                    if selected {
                        surf.fill_rounded_rect(r, 4, pal.accent_soft);
                    } else if hov {
                        surf.fill_rounded_rect(r, 4, pal.btn_hover);
                    }
                    let indent = ((item.level.saturating_sub(1)) as i32) * 10;
                    let badge = match item.level {
                        1 => "H1",
                        2 => "H2",
                        _ => "H3",
                    };
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        r.left + 5 + indent,
                        r.top + 5,
                        badge,
                        pal.accent,
                        r,
                    );
                    let tclip = Rect::new(r.left + 28 + indent, r.top + 2, r.right - 6, r.bottom - 2);
                    let w = if selected { Weight::Bold } else { Weight::Regular };
                    let title_disp = ellipsize_to_width(w, 12, &item.title, tclip.width());
                    fonts::draw_text(
                        surf,
                        font,
                        w,
                        12,
                        tclip.left,
                        r.top + 5,
                        &title_disp,
                        if selected { pal.accent } else { pal.text },
                        tclip,
                    );
                }
            }
        }
        SidebarTab::Files => {
            draw_pill_btn(
                surf,
                font,
                Layout::sidebar_refresh_rect(state.find_bar_open),
                "Refresh /home",
                false,
                ptr.hover == Some(HitTarget::SidebarRefresh),
                true,
                false,
                pal,
            );
            if state.home_files.is_empty() {
                let clip = Rect::new(sb.left + 10, out_tab.bottom + 40, sb.right - 10, sb.bottom - 8);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    clip.left,
                    clip.top,
                    "No .docx/.md/.txt yet",
                    pal.muted,
                    clip,
                );
            } else {
                let vis = state
                    .home_files
                    .len()
                    .saturating_sub(state.sidebar_scroll)
                    .min(MAX_SIDEBAR_ROWS);
                for slot in 0..vis {
                    let idx = state.sidebar_scroll + slot;
                    let ent = &state.home_files[idx];
                    let r = Layout::sidebar_row_rect(SidebarTab::Files, state.find_bar_open, slot)
                        .intersect(sb);
                    if r.height() <= 0 {
                        continue;
                    }
                    let selected = state.file_path == ent.path;
                    let hov = ptr.hover == Some(HitTarget::FileRow(idx));
                    if selected {
                        surf.fill_rounded_rect(r, 4, pal.accent_soft);
                    } else if hov {
                        surf.fill_rounded_rect(r, 4, pal.btn_hover);
                    }
                    let badge_r = Rect::from_xywh(r.left + 4, r.top + 5, 36, 16);
                    surf.fill_rounded_rect(badge_r, 3, pal.btn_bg);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        badge_r.left + 2,
                        badge_r.top,
                        ent.kind_badge,
                        pal.accent,
                        badge_r,
                    );
                    let nclip = Rect::new(badge_r.right + 5, r.top + 2, r.right - 6, r.bottom - 2);
                    let w = if selected { Weight::Bold } else { Weight::Regular };
                    let name_disp = ellipsize_to_width(w, 12, &ent.name, nclip.width());
                    fonts::draw_text(
                        surf,
                        font,
                        w,
                        12,
                        nclip.left,
                        r.top + 5,
                        &name_disp,
                        pal.text,
                        nclip,
                    );
                }
            }
        }
    }
}

fn expand_tabs(s: &str) -> String {
    if s.contains('\t') {
        s.replace('\t', "    ")
    } else {
        String::from(s)
    }
}

fn draw_paper_viewport(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &WordStudioState,
    pal: &Palette,
) {
    let vp = Layout::viewport_rect(state.find_bar_open);
    surf.fill_rect(vp, pal.desk_bg);

    let lay = state.layout();
    let paper_x = Layout::paper_left(state.find_bar_open);
    let paper_top = vp.top + PAPER_OUTER_PAD_Y - state.scroll_y;
    let paper_rect = Rect::from_xywh(paper_x, paper_top, PAPER_W, lay.total_height);

    // Subtle drop shadow under paper sheet
    let shadow_r = Rect::from_xywh(paper_x + 4, paper_top + 4, PAPER_W, lay.total_height).intersect(vp);
    if shadow_r.width() > 0 && shadow_r.height() > 0 {
        surf.fill_rect(shadow_r, pal.paper_shadow);
    }

    let paper_vis = paper_rect.intersect(vp);
    if paper_vis.width() > 0 && paper_vis.height() > 0 {
        surf.fill_rect(paper_vis, pal.paper_bg);
        surf.draw_rect_outline(paper_vis, pal.paper_border, 1);
    }

    let content_x = paper_x + PAPER_MARGIN_X;

    // Paper Header
    if !state.doc.header_text.trim().is_empty() {
        let hy = paper_top + 12;
        if hy + 18 >= vp.top && hy <= vp.bottom {
            let hclip = Rect::from_xywh(content_x, hy, PAPER_CONTENT_W, 18).intersect(vp);
            if hclip.height() > 0 {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    content_x,
                    hy,
                    &state.doc.header_text,
                    pal.paper_muted,
                    hclip,
                );
                let line_y = hy + 19;
                if line_y >= vp.top && line_y < vp.bottom {
                    surf.fill_rect(
                        Rect::from_xywh(content_x, line_y, PAPER_CONTENT_W, 1).intersect(vp),
                        pal.paper_border,
                    );
                }
            }
        }
    }

    // Render every visible block inside the paper sheet
    let sel_range = state.selection_range();
    for bl in &lay.blocks {
        let b_top = paper_top + bl.top;
        let b_bot = b_top + bl.height;
        if b_bot < vp.top || b_top > vp.bottom {
            continue;
        }
        let is_active_block = state.cursor.block == bl.block_idx;

        match (&state.doc.blocks[bl.block_idx], &bl.kind) {
            (
                DocBlock::Paragraph(p),
                BlockLayoutKind::Paragraph {
                    lines,
                    line_h,
                    indent_x,
                    prefix_w,
                },
            ) => {
                // Block-level decorations (Quote bar / Code block tint)
                if p.style == ParaStyle::Quote {
                    let qrect = Rect::from_xywh(content_x, b_top, PAPER_CONTENT_W, bl.height).intersect(vp);
                    if qrect.height() > 0 {
                        surf.fill_rect(qrect, pal.quote_bg);
                    }
                    let qbar = Rect::from_xywh(content_x, b_top, 4, bl.height).intersect(vp);
                    if qbar.height() > 0 {
                        surf.fill_rect(qbar, pal.quote_bar);
                    }
                } else if p.style == ParaStyle::Code {
                    let crect = Rect::from_xywh(content_x, b_top, PAPER_CONTENT_W, bl.height).intersect(vp);
                    if crect.height() > 0 {
                        surf.fill_rect(crect, pal.code_bg);
                        surf.draw_rect_outline(crect, pal.code_border, 1);
                    }
                }

                let plain = p.plain_text();
                let font_px = p.style.font_px();
                let default_ink = match p.style {
                    ParaStyle::Heading1 => pal.h1_ink,
                    ParaStyle::Heading2 => pal.h2_ink,
                    ParaStyle::Heading3 => pal.h3_ink,
                    ParaStyle::Quote => pal.paper_muted,
                    _ => pal.paper_text,
                };

                // List marker (Bullet dot or ordinal number) on first line
                if matches!(p.style, ParaStyle::Bullet | ParaStyle::Numbered) {
                    if let Some(first_ln) = lines.first() {
                        let ly = paper_top + first_ln.y;
                        let mclip = Rect::from_xywh(content_x + *indent_x, ly, *prefix_w, *line_h)
                            .intersect(vp);
                        if mclip.height() > 0 {
                            let marker = if p.style == ParaStyle::Bullet {
                                String::from("\u{2022}")
                            } else {
                                format!("{}.", state.doc.numbered_ordinal(bl.block_idx))
                            };
                            fonts::draw_text(
                                surf,
                                font,
                                Weight::Bold,
                                font_px,
                                content_x + *indent_x,
                                ly + (*line_h - 16) / 2,
                                &marker,
                                pal.accent,
                                mclip,
                            );
                        }
                    }
                }

                let mut caret_drawn = false;
                for (ln_idx, ln) in lines.iter().enumerate() {
                    let ly = paper_top + ln.y;
                    if ly + *line_h < vp.top || ly > vp.bottom {
                        continue;
                    }
                    let line_clip =
                        Rect::from_xywh(content_x, ly, PAPER_CONTENT_W, *line_h).intersect(vp);
                    if line_clip.height() <= 0 {
                        continue;
                    }

                    // Compute exact starting X using real font measurement for Center/Right alignment
                    let line_str = expand_tabs(&plain[ln.byte_start..ln.byte_end]);
                    let line_w_actual = fonts::text_width(
                        if p.style.default_bold() {
                            Weight::Bold
                        } else {
                            Weight::Regular
                        },
                        font_px,
                        &line_str,
                    );
                    let mut pen_x = match p.align {
                        Align::Left => content_x + *indent_x + *prefix_w,
                        Align::Center => {
                            content_x + ((PAPER_CONTENT_W - line_w_actual).max(0) / 2)
                        }
                        Align::Right => {
                            (content_x + PAPER_CONTENT_W - line_w_actual).max(content_x)
                        }
                    };
                    let line_start_x = pen_x;
                    let text_y = ly + (*line_h - 16) / 2;

                    // Draw selection highlight on this line if active
                    if is_active_block {
                        if let Some((sa, sb)) = sel_range {
                            let ov_a = sa.max(ln.byte_start);
                            let ov_b = sb.min(ln.byte_end);
                            if ov_a < ov_b {
                                let pre = expand_tabs(&plain[ln.byte_start..ov_a]);
                                let mid = expand_tabs(&plain[ov_a..ov_b]);
                                let w = if p.style.default_bold() {
                                    Weight::Bold
                                } else {
                                    Weight::Regular
                                };
                                let sx = line_start_x + fonts::text_width(w, font_px, &pre);
                                let sw = fonts::text_width(w, font_px, &mid).max(4);
                                let srect = Rect::from_xywh(sx, ly + 1, sw, *line_h - 2).intersect(vp);
                                if srect.width() > 0 && srect.height() > 0 {
                                    surf.fill_rect(srect, pal.sel_bg);
                                }
                            }
                        }
                    }

                    // Render each run overlapping this wrapped line
                    let mut run_off = 0usize;
                    let mut caret_x = line_start_x;
                    let is_last_ln = ln_idx + 1 == lines.len();
                    let caret_on_this_line = is_active_block
                        && state.focus == FocusTarget::Editor
                        && !caret_drawn
                        && state.cursor.offset >= ln.byte_start
                        && (state.cursor.offset < ln.byte_end
                            || (is_last_ln && state.cursor.offset <= ln.byte_end));

                    for run in &p.runs {
                        let r_start = run_off;
                        let r_end = run_off + run.text.len();
                        run_off = r_end;

                        let seg_a = r_start.max(ln.byte_start);
                        let seg_b = r_end.min(ln.byte_end);
                        if seg_a >= seg_b {
                            continue;
                        }
                        let local_a = clamp_char_boundary(&run.text, seg_a - r_start);
                        let local_b = clamp_char_boundary(&run.text, seg_b - r_start);
                        let seg = expand_tabs(&run.text[local_a..local_b]);

                        let weight = if run.bold || p.style.default_bold() {
                            Weight::Bold
                        } else {
                            Weight::Regular
                        };
                        let ink = if let Some(c) = run.color_xrgb {
                            Color::from_xrgb_u32(c)
                        } else if run.italic {
                            // Subtle slate-indigo tint to visually distinguish italic runs cleanly
                            if state.theme == PaperTheme::PaperLight {
                                Color::rgb(55, 65, 115)
                            } else {
                                Color::rgb(165, 195, 250)
                            }
                        } else {
                            default_ink
                        };

                        if caret_on_this_line
                            && state.cursor.offset >= seg_a
                            && state.cursor.offset <= seg_b
                        {
                            let c_loc = clamp_char_boundary(&run.text, state.cursor.offset - r_start);
                            let before_caret = expand_tabs(&run.text[local_a..c_loc]);
                            caret_x = pen_x + fonts::text_width(weight, font_px, &before_caret);
                            caret_drawn = true;
                        }

                        let seg_start_x = pen_x;
                        pen_x = fonts::draw_text(
                            surf,
                            font,
                            weight,
                            font_px,
                            pen_x,
                            text_y,
                            &seg,
                            ink,
                            line_clip,
                        );
                        if run.underline && pen_x > seg_start_x {
                            let uy = (ly + *line_h - 3).clamp(vp.top, vp.bottom - 1);
                            surf.fill_rect(
                                Rect::from_xywh(seg_start_x, uy, pen_x - seg_start_x, 1)
                                    .intersect(line_clip),
                                ink,
                            );
                        }
                        if run.italic && pen_x > seg_start_x {
                            // Subtle dotted italic indicator beneath styled run
                            let iy = (ly + *line_h - 2).clamp(vp.top, vp.bottom - 1);
                            let mut dx = seg_start_x;
                            while dx < pen_x {
                                surf.fill_rect(
                                    Rect::from_xywh(dx, iy, 2, 1).intersect(line_clip),
                                    pal.accent,
                                );
                                dx += 5;
                            }
                        }
                    }

                    if caret_on_this_line {
                        if !caret_drawn {
                            caret_x = if state.cursor.offset <= ln.byte_start {
                                line_start_x
                            } else {
                                pen_x
                            };
                            caret_drawn = true;
                        }
                        let crect = Rect::from_xywh(caret_x, ly + 2, 2, (*line_h - 4).max(12))
                            .intersect(vp);
                        if crect.height() > 0 {
                            surf.fill_rect(crect, pal.caret);
                        }
                    }
                }

                // Heading 1 subtle rule
                if p.style == ParaStyle::Heading1 {
                    let rule_y = b_bot - 1;
                    if rule_y >= vp.top && rule_y < vp.bottom {
                        surf.fill_rect(
                            Rect::from_xywh(content_x, rule_y, PAPER_CONTENT_W, 1).intersect(vp),
                            pal.accent_soft,
                        );
                    }
                }
            }
            (
                DocBlock::Table(tbl),
                BlockLayoutKind::Table {
                    cols,
                    col_widths,
                    row_heights,
                    rows: _,
                },
            ) => {
                let mut ry = b_top;
                for (r_idx, row) in tbl.rows.iter().enumerate() {
                    let row_h = row_heights.get(r_idx).copied().unwrap_or(28);
                    if ry + row_h < vp.top || ry > vp.bottom {
                        ry += row_h;
                        continue;
                    }
                    let is_hdr = tbl.header_row && r_idx == 0;
                    let mut cx = content_x;
                    for c_idx in 0..*cols {
                        let cw = col_widths.get(c_idx).copied().unwrap_or(PAPER_CONTENT_W / (*cols as i32).max(1));
                        let cell_r = Rect::from_xywh(cx, ry, cw, row_h);
                        let cell_vis = cell_r.intersect(vp);
                        if cell_vis.width() > 0 && cell_vis.height() > 0 {
                            let is_active_cell = is_active_block
                                && state.cursor.cell_row == r_idx
                                && state.cursor.cell_col == c_idx;
                            let bg = if is_active_cell {
                                pal.tbl_active_cell
                            } else if is_hdr {
                                pal.tbl_hdr_bg
                            } else if r_idx % 2 == 0 {
                                pal.tbl_alt_bg
                            } else {
                                pal.paper_bg
                            };
                            surf.fill_rect(cell_vis, bg);
                            surf.draw_rect_outline(
                                cell_vis,
                                if is_active_cell {
                                    pal.accent
                                } else {
                                    pal.tbl_border
                                },
                                if is_active_cell { 2 } else { 1 },
                            );

                            let txt = row.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                            let tclip =
                                Rect::new(cx + 6, ry + 3, cx + cw - 5, ry + row_h - 3).intersect(vp);
                            if tclip.width() > 0 && tclip.height() > 0 {
                                let w = if is_hdr { Weight::Bold } else { Weight::Regular };
                                let ranges = wrap_cell_ranges(w, 12, txt, tclip.width());
                                let max_vis = ((row_h - 6) / 16).max(1) as usize;
                                let shown = ranges.len().min(max_vis);
                                let block_h = (shown as i32) * 16;
                                let start_y = ry + ((row_h - block_h) / 2).max(3);
                                let off = clamp_char_boundary(txt, state.cursor.offset);
                                let mut caret_drawn = false;

                                for (li, &(bs, be)) in ranges.iter().take(shown).enumerate() {
                                    let ly = start_y + (li as i32) * 16;
                                    let slice = txt[bs..be].trim_end();
                                    let is_last_truncated = li + 1 == shown && ranges.len() > shown;
                                    let disp = if is_last_truncated {
                                        ellipsize_to_width(w, 12, &txt[bs..], tclip.width())
                                    } else {
                                        ellipsize_to_width(w, 12, slice, tclip.width())
                                    };
                                    fonts::draw_text(
                                        surf,
                                        font,
                                        w,
                                        12,
                                        tclip.left,
                                        ly,
                                        &disp,
                                        pal.paper_text,
                                        tclip,
                                    );
                                    if is_active_cell
                                        && state.focus == FocusTarget::Editor
                                        && !caret_drawn
                                        && (off <= be || li + 1 == shown)
                                    {
                                        let clamped = off.clamp(bs, be);
                                        let cw_before =
                                            fonts::text_width(w, 12, &txt[bs..clamped]);
                                        let caret_x = (tclip.left + cw_before)
                                            .clamp(tclip.left, tclip.right - 2);
                                        surf.fill_rect(
                                            Rect::from_xywh(caret_x, ly, 2, 15).intersect(vp),
                                            pal.caret,
                                        );
                                        caret_drawn = true;
                                    }
                                }
                            }
                        }
                        cx += cw;
                    }
                    ry += row_h;
                }
            }
            (DocBlock::PageBreak, BlockLayoutKind::PageBreak) => {
                let mid_y = b_top + bl.height / 2;
                if mid_y >= vp.top && mid_y < vp.bottom {
                    let mut x = content_x;
                    while x < content_x + PAPER_CONTENT_W {
                        surf.fill_rect(
                            Rect::from_xywh(x, mid_y, 8, 1).intersect(vp),
                            if is_active_block {
                                pal.accent
                            } else {
                                pal.paper_border
                            },
                        );
                        x += 13;
                    }
                    let pill = Rect::from_xywh(
                        content_x + (PAPER_CONTENT_W - 110) / 2,
                        b_top + 4,
                        110,
                        18,
                    );
                    let pill_vis = pill.intersect(vp);
                    if pill_vis.height() > 0 {
                        surf.fill_rounded_rect(pill_vis, 9, pal.paper_bg);
                        surf.draw_rounded_outline(
                            pill_vis,
                            9,
                            if is_active_block {
                                pal.accent
                            } else {
                                pal.paper_border
                            },
                        );
                        fonts::draw_text(
                            surf,
                            font,
                            Weight::Bold,
                            12,
                            pill.left + 16,
                            pill.top + 1,
                            "Page Break",
                            if is_active_block {
                                pal.accent
                            } else {
                                pal.paper_muted
                            },
                            pill_vis,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    // Paper Footer
    let fy = paper_top + lay.total_height - 26;
    if fy + 18 >= vp.top && fy <= vp.bottom {
        let fclip = Rect::from_xywh(content_x, fy, PAPER_CONTENT_W, 18).intersect(vp);
        if fclip.height() > 0 {
            let line_y = fy - 4;
            if line_y >= vp.top && line_y < vp.bottom {
                surf.fill_rect(
                    Rect::from_xywh(content_x, line_y, PAPER_CONTENT_W, 1).intersect(vp),
                    pal.paper_border,
                );
            }
            if !state.doc.footer_text.trim().is_empty() {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    content_x,
                    fy,
                    &state.doc.footer_text,
                    pal.paper_muted,
                    fclip,
                );
            }
            let ptxt = format!("Page {} / {}", state.doc.page_of_block(state.cursor.block), state.doc.page_count());
            let pw = fonts::text_width(Weight::Regular, 12, &ptxt);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                content_x + PAPER_CONTENT_W - pw,
                fy,
                &ptxt,
                pal.paper_muted,
                fclip,
            );
        }
    }

    // Vertical Scrollbar
    let sb = Layout::scrollbar_rect(state.find_bar_open);
    surf.fill_rect(sb, pal.ribbon_bg);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.left + 1, sb.bottom), pal.panel_border);
    let total = (lay.total_height + PAPER_OUTER_PAD_Y * 2).max(1);
    let vp_h = vp.height().max(1);
    let thumb_h = ((sb.height() * vp_h) / total).clamp(26, sb.height());
    let max_scroll = (total - vp_h).max(1);
    let track_span = (sb.height() - thumb_h).max(0);
    let thumb_y = sb.top + ((state.scroll_y.clamp(0, max_scroll) * track_span) / max_scroll);
    surf.fill_rounded_rect(
        Rect::from_xywh(sb.left + 2, thumb_y + 1, sb.width() - 4, (thumb_h - 2).max(12)),
        4,
        pal.muted,
    );
}

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &WordStudioState,
    pal: &Palette,
) {
    let bar = Layout::statusbar_rect();
    surf.fill_rect(bar, pal.ribbon_bg);
    surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), pal.panel_border);

    let left_r = Layout::status_left_rect();
    let badge = if state.dirty { "Modified" } else { "Saved" };
    let msg = format!("{badge} | {}", state.status_msg);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        left_r.left,
        left_r.top + 2,
        &msg,
        if state.status_is_err {
            pal.err_fg
        } else if !state.dirty {
            pal.ok_fg
        } else {
            pal.text
        },
        left_r,
    );

    let style_lbl = match state.active_block() {
        DocBlock::Paragraph(p) => p.style.short_label(),
        DocBlock::Table(_) => "Table",
        DocBlock::PageBreak => "Break",
    };
    let right_r = Layout::status_right_rect();
    let stats = format!(
        "Page {}/{} | {}w {}c {}p | Style: {} | {}",
        state.doc.page_of_block(state.cursor.block),
        state.doc.page_count(),
        state.doc.word_count(),
        state.doc.char_count(),
        state.doc.paragraph_count(),
        style_lbl,
        state.theme.label()
    );
    let sw = fonts::text_width(Weight::Regular, 12, &stats);
    let sx = (right_r.right - sw).max(right_r.left);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sx,
        right_r.top + 2,
        &stats,
        pal.muted,
        right_r,
    );
}
