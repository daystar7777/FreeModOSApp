//! Zero-float FreeModOS `uitk` renderer for NoteStudio Pro (`target_os = "none"`).
//!
//! Renders the dual-row ribbon, 3-level OneNote-style Notebooks -> Sections -> Pages
//! sidebar, dotted/ruled freeform 2D canvas & clean page view, all 6 rich interactive
//! block types (including live checklists & freehand vector ink sketches), inspector
//! quick-edit bar, and status bar in both Light Paper and Dark Studio themes.

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    coast::Icon,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    FocusTarget, HitTarget, Layout, NoteStudioState, RenameTarget, Ribbon1Btn, Ribbon2Btn,
    SidebarCrud, CARD_HDR_H, MAX_VIS_NOTEBOOKS, MAX_VIS_PAGES, MAX_VIS_SECTIONS,
};
use crate::model::{BlockKind, CanvasGrid, NoteBlock, ThemeMode, ViewMode, BUILTIN_TAGS, SKETCH_INKS};

#[derive(Clone, Copy)]
struct Palette {
    ribbon1_bg: Color,
    ribbon2_bg: Color,
    sidebar_bg: Color,
    sidebar_hdr_bg: Color,
    canvas_bg: Color,
    canvas_dot: Color,
    canvas_rule: Color,
    canvas_margin: Color,
    card_bg: Color,
    card_hdr_bg: Color,
    card_border: Color,
    card_sel_border: Color,
    card_shadow: Color,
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
    code_bg: Color,
    code_fg: Color,
    tbl_hdr: Color,
    tbl_alt: Color,
    tbl_active: Color,
    prog_track: Color,
    prog_fill: Color,
    sketch_bg: Color,
    caret: Color,
    err_fg: Color,
    ok_fg: Color,
    is_dark: bool,
}

impl Palette {
    fn for_theme(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::LightPaper => Self {
                ribbon1_bg: Color::rgb(245, 247, 252),
                ribbon2_bg: Color::rgb(238, 242, 249),
                sidebar_bg: Color::rgb(244, 246, 250),
                sidebar_hdr_bg: Color::rgb(233, 238, 247),
                canvas_bg: Color::rgb(252, 253, 255),
                canvas_dot: Color::rgb(203, 213, 225),
                canvas_rule: Color::rgb(226, 232, 240),
                canvas_margin: Color::rgb(252, 165, 165),
                card_bg: Color::rgb(255, 255, 255),
                card_hdr_bg: Color::rgb(241, 245, 249),
                card_border: Color::rgb(203, 213, 225),
                card_sel_border: Color::rgb(37, 99, 235),
                card_shadow: Color::rgb(218, 225, 236),
                panel_border: Color::rgb(203, 213, 225),
                btn_bg: Color::rgb(255, 255, 255),
                btn_hover: Color::rgb(224, 235, 252),
                btn_active: Color::rgb(37, 99, 235),
                btn_active_text: Color::rgb(255, 255, 255),
                input_bg: Color::rgb(255, 255, 255),
                input_focus: Color::rgb(37, 99, 235),
                accent: Color::rgb(37, 99, 235),
                accent_soft: Color::rgb(219, 234, 254),
                text: Color::rgb(15, 23, 42),
                muted: Color::rgb(100, 116, 139),
                code_bg: Color::rgb(15, 23, 42),
                code_fg: Color::rgb(226, 232, 240),
                tbl_hdr: Color::rgb(226, 232, 240),
                tbl_alt: Color::rgb(248, 250, 252),
                tbl_active: Color::rgb(219, 234, 254),
                prog_track: Color::rgb(226, 232, 240),
                prog_fill: Color::rgb(16, 185, 129),
                sketch_bg: Color::rgb(248, 250, 252),
                caret: Color::rgb(37, 99, 235),
                err_fg: Color::rgb(185, 28, 28),
                ok_fg: Color::rgb(21, 128, 61),
                is_dark: false,
            },
            ThemeMode::DarkStudio => Self {
                ribbon1_bg: Color::rgb(17, 23, 36),
                ribbon2_bg: Color::rgb(23, 31, 48),
                sidebar_bg: Color::rgb(16, 21, 34),
                sidebar_hdr_bg: Color::rgb(25, 34, 52),
                canvas_bg: Color::rgb(12, 17, 28),
                canvas_dot: Color::rgb(42, 55, 80),
                canvas_rule: Color::rgb(28, 39, 58),
                canvas_margin: Color::rgb(127, 45, 64),
                card_bg: Color::rgb(24, 32, 48),
                card_hdr_bg: Color::rgb(31, 42, 64),
                card_border: Color::rgb(52, 67, 96),
                card_sel_border: Color::rgb(96, 165, 250),
                card_shadow: Color::rgb(6, 9, 16),
                panel_border: Color::rgb(44, 58, 84),
                btn_bg: Color::rgb(32, 44, 66),
                btn_hover: Color::rgb(46, 62, 92),
                btn_active: Color::rgb(37, 99, 235),
                btn_active_text: Color::rgb(248, 250, 252),
                input_bg: Color::rgb(13, 18, 29),
                input_focus: Color::rgb(96, 165, 250),
                accent: Color::rgb(96, 165, 250),
                accent_soft: Color::rgb(30, 58, 108),
                text: Color::rgb(232, 240, 252),
                muted: Color::rgb(142, 160, 188),
                code_bg: Color::rgb(10, 14, 24),
                code_fg: Color::rgb(186, 230, 253),
                tbl_hdr: Color::rgb(36, 49, 74),
                tbl_alt: Color::rgb(28, 38, 56),
                tbl_active: Color::rgb(30, 64, 125),
                prog_track: Color::rgb(42, 56, 82),
                prog_fill: Color::rgb(52, 211, 153),
                sketch_bg: Color::rgb(16, 22, 35),
                caret: Color::rgb(147, 197, 253),
                err_fg: Color::rgb(251, 113, 133),
                ok_fg: Color::rgb(74, 222, 128),
                is_dark: true,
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
    state: &NoteStudioState,
    ptr: PointerUi,
) {
    let pal = Palette::for_theme(state.theme);
    widgets::draw_window_frame_with_icon(
        surf,
        font,
        "NoteStudio Pro",
        active,
        true,
        Icon::Notepad,
    );

    draw_ribbon1(surf, font, state, ptr, &pal);
    draw_ribbon2(surf, font, state, ptr, &pal);
    draw_sidebar(surf, font, state, ptr, &pal);
    draw_page_header(surf, font, state, ptr, &pal);
    draw_viewport(surf, font, state, ptr, &pal);
    draw_inspector(surf, font, state, ptr, &pal);
    draw_statusbar(surf, font, state, &pal);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
    enabled: bool,
    bold: bool,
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
    surf.draw_rounded_outline(
        rect,
        4,
        if selected {
            pal.btn_active
        } else {
            pal.panel_border
        },
    );
    let w = if bold || selected {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let tw = fonts::text_width(w, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + ((rect.height() - 16) / 2).max(1);
    fonts::draw_text(surf, font, w, 12, tx, ty, label, fg, rect);
}

fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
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

fn fit_middle_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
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
    let budget = max_w - ell_w;
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    if chars.len() <= 2 {
        return fit_text(weight, px, text, max_w);
    }
    // Favor keeping the filename suffix slightly longer while showing path prefix
    let prefix_budget = (budget * 38) / 100;
    let mut prefix = String::new();
    let mut prefix_chars = 0usize;
    for &ch in &chars {
        prefix.push(ch);
        if fonts::text_width(weight, px, &prefix) > prefix_budget {
            prefix.pop();
            break;
        }
        prefix_chars += 1;
    }
    let rem_budget = (budget - fonts::text_width(weight, px, &prefix)).max(0);
    let mut suffix_start = chars.len();
    for i in (prefix_chars..chars.len()).rev() {
        let cand: String = chars[i..].iter().collect();
        if fonts::text_width(weight, px, &cand) <= rem_budget {
            suffix_start = i;
        } else {
            break;
        }
    }
    let mut out = prefix;
    out.push_str(ell);
    for &ch in &chars[suffix_start..] {
        out.push(ch);
    }
    out
}

fn draw_input(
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
    let single = value.replace('\n', " ");
    if single.is_empty() {
        let ph = fit_text(Weight::Regular, 12, placeholder, inner.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            ty,
            &ph,
            pal.muted,
            inner,
        );
        if focused {
            surf.fill_rect(
                Rect::from_xywh(inner.left, rect.top + 4, 2, rect.height() - 8),
                pal.caret,
            );
        }
    } else if focused {
        let tw = fonts::text_width(Weight::Regular, 12, &single);
        let shift = (tw - inner.width() + 6).max(0);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left - shift,
            ty,
            &single,
            pal.text,
            inner,
        );
        let cx = (inner.left + tw - shift).clamp(inner.left, inner.right - 2);
        surf.fill_rect(
            Rect::from_xywh(cx, rect.top + 4, 2, rect.height() - 8),
            pal.caret,
        );
    } else {
        let disp = if single.starts_with('/') {
            fit_middle_ellipsis(Weight::Regular, 12, &single, inner.width())
        } else {
            fit_text(Weight::Regular, 12, &single, inner.width())
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            inner.left,
            ty,
            &disp,
            pal.text,
            inner,
        );
    }
}

fn draw_ribbon1(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::ribbon1_bar();
    surf.fill_rect(bar, pal.ribbon1_bg);
    surf.fill_rect(
        Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom),
        pal.panel_border,
    );

    let items = [
        (Ribbon1Btn::Save, "Save", false, true, true),
        (Ribbon1Btn::Load, "Load", false, true, false),
        (Ribbon1Btn::ImportMd, "ImpMD", false, true, false),
        (Ribbon1Btn::ExportMd, "ExpMD", false, true, false),
        (Ribbon1Btn::ExportHtml, "HTML", false, true, false),
        (Ribbon1Btn::ExportPdf, "PDF", false, true, false),
        (Ribbon1Btn::Undo, "Undo", false, state.can_undo(), false),
        (Ribbon1Btn::Redo, "Redo", false, state.can_redo(), false),
        (
            Ribbon1Btn::ViewMode,
            state.view_mode.short_label(),
            state.view_mode == ViewMode::CleanPage,
            true,
            true,
        ),
        (
            Ribbon1Btn::Grid,
            state.grid.short_label(),
            false,
            state.view_mode == ViewMode::Canvas,
            false,
        ),
        (
            Ribbon1Btn::Theme,
            state.theme.short_label(),
            state.theme == ThemeMode::DarkStudio,
            true,
            false,
        ),
    ];

    for (btn, lbl, sel, en, bold) in items {
        let r = Layout::ribbon1_btn(btn);
        let hov = ptr.hover == Some(HitTarget::Ribbon1(btn));
        draw_pill(surf, font, r, lbl, sel, hov, en, bold, pal);
    }

    for dx in [323, 424, 603] {
        surf.fill_rect(
            Rect::from_xywh(dx, bar.top + 6, 1, bar.height() - 12),
            pal.panel_border,
        );
    }

    draw_input(
        surf,
        font,
        Layout::path_input_rect(),
        &state.workspace_path,
        "/home/.appdata/notestudio/workspace.notestudio.json",
        state.focus == FocusTarget::PathInput,
        pal,
    );
}

fn draw_ribbon2(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::ribbon2_bar();
    surf.fill_rect(bar, pal.ribbon2_bg);
    surf.fill_rect(
        Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom),
        pal.panel_border,
    );

    let btns = [
        (Ribbon2Btn::AddNote, "+Note", true),
        (Ribbon2Btn::AddChecklist, "+Check", true),
        (Ribbon2Btn::AddCode, "+Code", true),
        (Ribbon2Btn::AddSticky, "+Sticky", true),
        (Ribbon2Btn::AddTable, "+Table", true),
        (Ribbon2Btn::AddSketch, "+Sketch", true),
        (Ribbon2Btn::DeleteBlock, "DelBlk", state.selected_block.is_some()),
        (Ribbon2Btn::ClearSearch, "X", state.is_filtering()),
    ];
    for (btn, lbl, en) in btns {
        let r = Layout::ribbon2_btn(btn);
        let hov = ptr.hover == Some(HitTarget::Ribbon2(btn));
        draw_pill(surf, font, r, lbl, false, hov, en, false, pal);
    }

    surf.fill_rect(
        Rect::from_xywh(419, bar.top + 6, 1, bar.height() - 12),
        pal.panel_border,
    );

    draw_input(
        surf,
        font,
        Layout::search_input_rect(),
        &state.search_query,
        "Search all notes...",
        state.focus == FocusTarget::SearchInput,
        pal,
    );

    let tags = ["All", "#todo", "#idea", "#spec", "#meeting"];
    for (ti, &lbl) in tags.iter().enumerate() {
        let sel = if ti == 0 {
            state.tag_filter.is_none()
        } else {
            state.tag_filter.as_deref() == Some(BUILTIN_TAGS[ti - 1])
        };
        let hov = ptr.hover == Some(HitTarget::TagFilter(ti));
        draw_pill(surf, font, Layout::tag_filter_rect(ti), lbl, sel, hov, true, false, pal);
    }
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let sb = Layout::sidebar_rect();
    surf.fill_rect(sb, pal.sidebar_bg);
    surf.fill_rect(
        Rect::new(sb.right - 1, sb.top, sb.right, sb.bottom),
        pal.panel_border,
    );

    // Zone 1: NOTEBOOKS
    let nz = Layout::notebook_zone();
    surf.fill_rect(Rect::from_xywh(nz.left, nz.top, nz.width() - 1, 24), pal.sidebar_hdr_bg);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        nz.left + 8,
        nz.top + 4,
        "NOTEBOOKS",
        pal.muted,
        nz,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::AddNotebook),
        "+",
        false,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::AddNotebook)),
        true,
        true,
        pal,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::RenameNotebook),
        "Ren",
        state.rename_target == RenameTarget::Notebook,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::RenameNotebook)),
        true,
        false,
        pal,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::DeleteNotebook),
        "-",
        false,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::DeleteNotebook)),
        state.workspace.notebooks.len() > 1,
        true,
        pal,
    );

    let nb_vis = state
        .workspace
        .notebooks
        .len()
        .saturating_sub(state.nb_scroll)
        .min(MAX_VIS_NOTEBOOKS);
    for slot in 0..nb_vis {
        let idx = state.nb_scroll + slot;
        let nb = &state.workspace.notebooks[idx];
        let r = Layout::notebook_row_rect(slot);
        let sel = idx == state.nb_idx;
        let hov = ptr.hover == Some(HitTarget::NotebookRow(idx));
        if sel {
            surf.fill_rounded_rect(r, 4, pal.accent_soft);
        } else if hov {
            surf.fill_rounded_rect(r, 4, pal.btn_hover);
        }
        let dot_col = Color::from_xrgb_u32(nb.color.xrgb());
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 5, r.top + 5, 10, 12), 3, dot_col);
        let tclip = Rect::new(r.left + 20, r.top + 2, r.right - 22, r.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            12,
            tclip.left,
            r.top + 3,
            &nb.name,
            if sel { pal.accent } else { pal.text },
            tclip,
        );
        let cnt = format!("{}", nb.sections.len());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.right - 18,
            r.top + 3,
            &cnt,
            pal.muted,
            r,
        );
    }

    // Zone 2: SECTIONS
    let sz = Layout::section_zone();
    surf.fill_rect(Rect::new(sz.left, sz.top, sz.right - 1, sz.top + 1), pal.panel_border);
    surf.fill_rect(Rect::from_xywh(sz.left, sz.top + 1, sz.width() - 1, 23), pal.sidebar_hdr_bg);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        sz.left + 8,
        sz.top + 4,
        "SECTIONS",
        pal.muted,
        sz,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::AddSection),
        "+",
        false,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::AddSection)),
        true,
        true,
        pal,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::RenameSection),
        "Ren",
        state.rename_target == RenameTarget::Section,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::RenameSection)),
        true,
        false,
        pal,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::DeleteSection),
        "-",
        false,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::DeleteSection)),
        state.active_notebook().sections.len() > 1,
        true,
        pal,
    );

    let sec_vis = state
        .active_notebook()
        .sections
        .len()
        .saturating_sub(state.sec_scroll)
        .min(MAX_VIS_SECTIONS);
    for slot in 0..sec_vis {
        let idx = state.sec_scroll + slot;
        let sec = &state.active_notebook().sections[idx];
        let r = Layout::section_row_rect(slot);
        let sel = idx == state.sec_idx;
        let hov = ptr.hover == Some(HitTarget::SectionRow(idx));
        let tab_col = Color::from_xrgb_u32(sec.color.xrgb());
        if sel {
            surf.fill_rounded_rect(r, 4, pal.accent_soft);
        } else if hov {
            surf.fill_rounded_rect(r, 4, pal.btn_hover);
        }
        surf.fill_rect(Rect::from_xywh(r.left + 2, r.top + 2, 4, r.height() - 4), tab_col);
        let tclip = Rect::new(r.left + 12, r.top + 2, r.right - 22, r.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            12,
            tclip.left,
            r.top + 3,
            &sec.name,
            if sel { pal.accent } else { pal.text },
            tclip,
        );
        let cnt = format!("{}", sec.pages.len());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            r.right - 18,
            r.top + 3,
            &cnt,
            pal.muted,
            r,
        );
    }

    // Zone 3: PAGES (or Global Search Matches)
    let pz = Layout::page_zone();
    surf.fill_rect(Rect::new(pz.left, pz.top, pz.right - 1, pz.top + 1), pal.panel_border);
    surf.fill_rect(Rect::from_xywh(pz.left, pz.top + 1, pz.width() - 1, 23), pal.sidebar_hdr_bg);
    let filtered = state.filtered_pages();
    let hdr_txt = if state.is_filtering() {
        format!("MATCHES ({})", filtered.len())
    } else {
        format!("PAGES ({})", filtered.len())
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        pz.left + 8,
        pz.top + 4,
        &hdr_txt,
        pal.muted,
        pz,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::AddPage),
        "+",
        false,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::AddPage)),
        true,
        true,
        pal,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::RenamePage),
        "Ren",
        state.rename_target == RenameTarget::Page && state.focus == FocusTarget::HeaderTitleInput,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::RenamePage)),
        true,
        false,
        pal,
    );
    draw_pill(
        surf,
        font,
        Layout::sidebar_crud_rect(SidebarCrud::DeletePage),
        "-",
        false,
        ptr.hover == Some(HitTarget::SidebarCrud(SidebarCrud::DeletePage)),
        state.active_section().pages.len() > 1,
        true,
        pal,
    );

    if filtered.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            pz.left + 10,
            pz.top + 36,
            "No matching pages",
            pal.muted,
            pz,
        );
    } else {
        let p_vis = filtered
            .len()
            .saturating_sub(state.page_scroll)
            .min(MAX_VIS_PAGES);
        for slot in 0..p_vis {
            let idx = state.page_scroll + slot;
            let pref = &filtered[idx];
            let nb = &state.workspace.notebooks[pref.nb_idx];
            let page = &nb.sections[pref.sec_idx].pages[pref.page_idx];
            let r = Layout::page_row_rect(slot);
            let sel = pref.nb_idx == state.nb_idx
                && pref.sec_idx == state.sec_idx
                && pref.page_idx == state.page_idx;
            let hov = ptr.hover == Some(HitTarget::PageRow(idx));
            if sel {
                surf.fill_rounded_rect(r, 4, pal.accent_soft);
                surf.draw_rounded_outline(r, 4, pal.accent);
            } else if hov {
                surf.fill_rounded_rect(r, 4, pal.btn_hover);
            }
            let title_w = if sel { Weight::Bold } else { Weight::Regular };
            let tclip = Rect::new(r.left + 6, r.top + 1, r.right - 6, r.top + 17);
            let title_disp = fit_text(title_w, 12, &page.title, tclip.width());
            fonts::draw_text(
                surf,
                font,
                title_w,
                12,
                tclip.left,
                r.top + 2,
                &title_disp,
                if sel { pal.accent } else { pal.text },
                tclip,
            );
            let sub = if pref.cross_notebook {
                format!("{} | {}", nb.name, page.tags.join(" "))
            } else if page.tags.is_empty() {
                page.created_at.clone()
            } else {
                format!("{} {}", &page.created_at[..10.min(page.created_at.len())], page.tags.join(" "))
            };
            let sclip = Rect::new(r.left + 6, r.top + 15, r.right - 6, r.bottom - 1);
            let sub_disp = fit_text(Weight::Regular, 10, &sub, sclip.width());
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                10,
                sclip.left,
                r.top + 15,
                &sub_disp,
                pal.muted,
                sclip,
            );
        }
    }
}

fn draw_page_header(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let hdr = Layout::page_header_bar();
    surf.fill_rect(hdr, pal.ribbon1_bg);
    surf.fill_rect(
        Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom),
        pal.panel_border,
    );
    // Active section color stripe along top of page header
    let sec_col = Color::from_xrgb_u32(state.active_section().color.xrgb());
    surf.fill_rect(Rect::from_xywh(hdr.left, hdr.top, hdr.width(), 3), sec_col);

    let ph = match state.rename_target {
        RenameTarget::Notebook => "Rename Notebook...",
        RenameTarget::Section => "Rename Section...",
        RenameTarget::Page => "Page title...",
    };
    draw_input(
        surf,
        font,
        Layout::header_title_input_rect(),
        state.header_input_text(),
        ph,
        state.focus == FocusTarget::HeaderTitleInput,
        pal,
    );

    let tsr = Layout::header_timestamp_rect();
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        10,
        tsr.left,
        tsr.top + 6,
        &state.active_page().created_at,
        pal.muted,
        tsr,
    );

    for (ti, &tag) in BUILTIN_TAGS.iter().enumerate() {
        let on = state.active_page().has_tag(tag);
        let hov = ptr.hover == Some(HitTarget::PageTagToggle(ti));
        draw_pill(
            surf,
            font,
            Layout::page_tag_toggle_rect(ti),
            tag,
            on,
            hov,
            true,
            false,
            pal,
        );
    }
}

fn draw_line_thick(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    col: Color,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..1024 {
        if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, col);
            if clip.contains_point(x0 + 1, y0) {
                surf.put_rgb(x0 + 1, y0, col);
            }
            if clip.contains_point(x0, y0 + 1) {
                surf.put_rgb(x0, y0 + 1, col);
            }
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
    }
}

fn draw_wrapped_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    fg: Color,
    line_h: i32,
    clip: Rect,
) {
    let eff = rect.intersect(clip);
    if eff.is_empty() {
        return;
    }
    let max_chars = ((rect.width() / 7).max(10)) as usize;
    let mut cy = rect.top;
    for raw_line in text.lines() {
        if cy + 12 > eff.bottom {
            break;
        }
        if raw_line.is_empty() {
            cy += line_h;
            continue;
        }
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else if cur.len() + 1 + word.len() <= max_chars {
                cur.push(' ');
                cur.push_str(word);
            } else {
                if cy + 12 > eff.bottom {
                    break;
                }
                fonts::draw_text(surf, font, Weight::Regular, 12, rect.left, cy, &cur, fg, eff);
                cy += line_h;
                cur.clear();
                cur.push_str(word);
            }
        }
        if !cur.is_empty() && cy + 12 <= eff.bottom {
            fonts::draw_text(surf, font, Weight::Regular, 12, rect.left, cy, &cur, fg, eff);
            cy += line_h;
        }
    }
}

fn draw_wrapped_code(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    code: &str,
    fg: Color,
    line_h: i32,
    clip: Rect,
) {
    let eff = rect.intersect(clip);
    if eff.is_empty() {
        return;
    }
    let max_w = (rect.width() - 4).max(24);
    let mut cy = rect.top;
    for raw_line in code.lines() {
        if cy + 12 > eff.bottom {
            break;
        }
        if raw_line.is_empty() {
            cy += line_h;
            continue;
        }
        if fonts::text_width(Weight::Regular, 10, raw_line) <= max_w {
            fonts::draw_text(surf, font, Weight::Regular, 10, rect.left + 2, cy, raw_line, fg, eff);
            cy += line_h;
            continue;
        }
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            let cand = if cur.is_empty() {
                String::from(word)
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && fonts::text_width(Weight::Regular, 10, &cand) > max_w {
                if cy + 12 > eff.bottom {
                    break;
                }
                let fitted = fit_text(Weight::Regular, 10, &cur, max_w);
                fonts::draw_text(surf, font, Weight::Regular, 10, rect.left + 2, cy, &fitted, fg, eff);
                cy += line_h;
                cur = format!("  {word}");
            } else {
                cur = cand;
            }
        }
        if !cur.is_empty() && cy + 12 <= eff.bottom {
            let fitted = fit_text(Weight::Regular, 10, &cur, max_w);
            fonts::draw_text(surf, font, Weight::Regular, 10, rect.left + 2, cy, &fitted, fg, eff);
            cy += line_h;
        }
    }
}

fn draw_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    bi: usize,
    blk: &NoteBlock,
    card: Rect,
    vp: Rect,
    ptr: PointerUi,
    pal: &Palette,
) {
    let vis = card.intersect(vp);
    if vis.is_empty() {
        return;
    }
    let selected = state.selected_block == Some(bi);

    // Soft drop shadow
    let sh = Rect::from_xywh(card.left + 3, card.top + 3, card.width(), card.height()).intersect(vp);
    if !sh.is_empty() {
        surf.fill_rounded_rect(sh, 6, pal.card_shadow);
    }

    // Card surface background (Sticky gets its pastel tint)
    let (body_bg, hdr_bg, accent_bar) = match &blk.kind {
        BlockKind::Sticky { color, .. } => {
            let (lbg, lacc, dbg, dacc) = color.palette_xrgb();
            if pal.is_dark {
                (Color::from_xrgb_u32(dbg), Color::from_xrgb_u32(dbg), Color::from_xrgb_u32(dacc))
            } else {
                (Color::from_xrgb_u32(lbg), Color::from_xrgb_u32(lbg), Color::from_xrgb_u32(lacc))
            }
        }
        BlockKind::Checklist { .. } => (pal.card_bg, pal.card_hdr_bg, pal.prog_fill),
        BlockKind::Code { .. } => (pal.code_bg, pal.card_hdr_bg, Color::rgb(124, 58, 237)),
        BlockKind::Table { .. } => (pal.card_bg, pal.card_hdr_bg, Color::rgb(13, 148, 136)),
        BlockKind::Sketch { .. } => (pal.card_bg, pal.card_hdr_bg, Color::rgb(225, 29, 72)),
        BlockKind::Note { .. } => (pal.card_bg, pal.card_hdr_bg, pal.accent),
    };

    surf.fill_rect(vis, body_bg);

    // Header bar
    let hdr = Rect::new(card.left, card.top, card.right, card.top + CARD_HDR_H).intersect(vp);
    if !hdr.is_empty() {
        surf.fill_rect(hdr, hdr_bg);
        surf.fill_rect(
            Rect::from_xywh(card.left, card.top, 4, CARD_HDR_H).intersect(vp),
            accent_bar,
        );
        surf.fill_rect(
            Rect::new(card.left, card.top + CARD_HDR_H - 1, card.right, card.top + CARD_HDR_H)
                .intersect(vp),
            pal.card_border,
        );
        let badge = match &blk.kind {
            BlockKind::Code { language, .. } => language.as_str(),
            BlockKind::Sticky { color, .. } => color.label(),
            _ => blk.kind.kind_name(),
        };
        let bw = fonts::text_width(Weight::Regular, 10, badge);
        let bx = (card.right - bw - 8).max(card.left + 10);
        let title_clip = Rect::new(
            card.left + 10,
            card.top + 3,
            (card.right - bw - 14).max(card.left + 10),
            card.top + CARD_HDR_H - 2,
        )
        .intersect(vp);
        if !title_clip.is_empty() {
            let title_disp = fit_text(Weight::Bold, 12, &blk.title, title_clip.width());
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                card.left + 10,
                card.top + 5,
                &title_disp,
                pal.text,
                title_clip,
            );
        }
        let bclip = Rect::new(bx - 2, card.top + 4, card.right - 6, card.top + CARD_HDR_H - 2)
            .intersect(vp);
        if !bclip.is_empty() {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                10,
                bx,
                card.top + 6,
                badge,
                pal.muted,
                bclip,
            );
        }
    }

    // Body content by BlockKind
    let body_r = Rect::new(card.left + 8, card.top + CARD_HDR_H + 6, card.right - 8, card.bottom - 8);
    let body_clip = body_r.intersect(vp);
    if !body_clip.is_empty() {
        match &blk.kind {
            BlockKind::Note { body } | BlockKind::Sticky { body, .. } => {
                draw_wrapped_text(surf, font, body_r, body, pal.text, 16, vp);
            }
            BlockKind::Checklist { items } => {
                let done = items.iter().filter(|it| it.checked).count();
                let pct = if items.is_empty() {
                    0
                } else {
                    (done * 100) / items.len()
                };
                // Live completion progress bar
                let track = Rect::from_xywh(body_r.left, body_r.top, (body_r.width() - 48).max(20), 8)
                    .intersect(vp);
                if !track.is_empty() {
                    surf.fill_rounded_rect(track, 3, pal.prog_track);
                    let fw = (track.width() * pct as i32) / 100;
                    if fw > 0 {
                        surf.fill_rounded_rect(
                            Rect::from_xywh(track.left, track.top, fw, track.height()),
                            3,
                            pal.prog_fill,
                        );
                    }
                }
                let ptxt = format!("{pct}%");
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    10,
                    body_r.right - 40,
                    body_r.top - 2,
                    &ptxt,
                    pal.ok_fg,
                    body_clip,
                );

                for (ii, it) in items.iter().enumerate() {
                    let ir = NoteStudioState::checklist_item_rect_for_card(card, ii);
                    if ir.top + 12 > body_clip.bottom {
                        break;
                    }
                    let ir_vis = ir.intersect(body_clip);
                    if ir_vis.is_empty() {
                        continue;
                    }
                    let hov = ptr.hover == Some(HitTarget::ChecklistRow(bi, ii));
                    let sel_it = selected && state.selected_checklist_item == ii;
                    if hov || sel_it {
                        surf.fill_rounded_rect(ir_vis, 3, pal.btn_hover);
                    }
                    let box_r = Rect::from_xywh(ir.left + 2, ir.top + 3, 12, 12).intersect(vp);
                    if !box_r.is_empty() {
                        if it.checked {
                            surf.fill_rounded_rect(box_r, 2, pal.prog_fill);
                            fonts::draw_text(
                                surf,
                                font,
                                Weight::Bold,
                                10,
                                box_r.left + 3,
                                box_r.top - 1,
                                "x",
                                Color::rgb(255, 255, 255),
                                box_r,
                            );
                        } else {
                            surf.draw_rounded_outline(box_r, 2, pal.muted);
                        }
                    }
                    let tclip = Rect::new(ir.left + 20, ir.top, ir.right - 2, ir.bottom).intersect(vp);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Regular,
                        12,
                        ir.left + 20,
                        ir.top + 1,
                        &it.text,
                        if it.checked { pal.muted } else { pal.text },
                        tclip,
                    );
                    if it.checked {
                        let tw = fonts::text_width(Weight::Regular, 12, &it.text).min(tclip.width());
                        let strike = Rect::from_xywh(ir.left + 20, ir.top + 8, tw, 1).intersect(vp);
                        if !strike.is_empty() {
                            surf.fill_rect(strike, pal.muted);
                        }
                    }
                }
            }
            BlockKind::Code { code, .. } => {
                draw_wrapped_code(surf, font, body_r, code, pal.code_fg, 15, vp);
            }
            BlockKind::Table { rows } => {
                let cols = rows.first().map(|r| r.len()).unwrap_or(1).max(1) as i32;
                let cw = (body_r.width() / cols).max(20);
                let row_h = 22;
                for (ri, row) in rows.iter().enumerate() {
                    let ry = body_r.top + (ri as i32) * row_h;
                    if ry + 10 > body_clip.bottom {
                        break;
                    }
                    for (ci, cell) in row.iter().enumerate() {
                        let cr = Rect::from_xywh(body_r.left + (ci as i32) * cw, ry, cw, row_h);
                        let cvis = cr.intersect(body_clip);
                        if cvis.is_empty() {
                            continue;
                        }
                        let is_sel_cell = selected && state.selected_table_cell == (ri, ci);
                        let bg = if is_sel_cell {
                            pal.tbl_active
                        } else if ri == 0 {
                            pal.tbl_hdr
                        } else if ri % 2 == 1 {
                            pal.card_bg
                        } else {
                            pal.tbl_alt
                        };
                        surf.fill_rect(cvis, bg);
                        surf.draw_rect_outline(cvis, pal.card_border, 1);
                        let txt_clip = Rect::new(cr.left + 4, cr.top + 2, cr.right - 3, cr.bottom - 2)
                            .intersect(body_clip);
                        fonts::draw_text(
                            surf,
                            font,
                            if ri == 0 { Weight::Bold } else { Weight::Regular },
                            12,
                            cr.left + 4,
                            cr.top + 3,
                            cell,
                            pal.text,
                            txt_clip,
                        );
                    }
                }
            }
            BlockKind::Sketch { strokes } => {
                let pad = NoteStudioState::sketch_pad_rect_for_card(card);
                let pvis = pad.intersect(vp);
                if !pvis.is_empty() {
                    surf.fill_rect(pvis, pal.sketch_bg);
                    surf.draw_rect_outline(pvis, pal.card_border, 1);
                    if strokes.is_empty() {
                        fonts::draw_text(
                            surf,
                            font,
                            Weight::Regular,
                            10,
                            pad.left + 8,
                            pad.top + 8,
                            "Drag mouse here to draw ink diagram...",
                            pal.muted,
                            pvis,
                        );
                    } else {
                        for st in strokes {
                            let col = Color::from_xrgb_u32(st.color_xrgb);
                            for pair in st.points.windows(2) {
                                let x0 = pad.left + ((pair[0].0 as i32) * pad.width()) / 296;
                                let y0 = pad.top + ((pair[0].1 as i32) * pad.height()) / 116;
                                let x1 = pad.left + ((pair[1].0 as i32) * pad.width()) / 296;
                                let y1 = pad.top + ((pair[1].1 as i32) * pad.height()) / 116;
                                draw_line_thick(surf, x0, y0, x1, y1, col, pvis);
                            }
                        }
                    }
                    // Active ink swatch indicator in top-right corner of pad
                    let (_, ink_x) = SKETCH_INKS[state.sketch_ink_idx];
                    let sw = Rect::from_xywh(pad.right - 14, pad.top + 4, 10, 10).intersect(pvis);
                    if !sw.is_empty() {
                        surf.fill_rounded_rect(sw, 3, Color::from_xrgb_u32(ink_x));
                    }
                }
            }
        }
    }

    // Border & Selection Highlight + Resize Grip in Canvas Mode
    surf.draw_rect_outline(
        vis,
        if selected {
            pal.card_sel_border
        } else {
            pal.card_border
        },
        if selected { 2 } else { 1 },
    );
    if state.view_mode == ViewMode::Canvas {
        let grip = Rect::from_xywh(card.right - 9, card.bottom - 9, 7, 7).intersect(vp);
        if !grip.is_empty() {
            surf.fill_rect(grip, if selected { pal.card_sel_border } else { pal.muted });
        }
    }
}

fn draw_viewport(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let vp = Layout::viewport_rect();
    surf.fill_rect(vp, pal.canvas_bg);

    // Dotted or Ruled paper background in Canvas Mode
    if state.view_mode == ViewMode::Canvas {
        match state.grid {
            CanvasGrid::Dots => {
                let mut y = vp.top + 12 - (state.scroll_y % 16);
                while y < vp.bottom {
                    if y >= vp.top {
                        let mut x = vp.left + 12 - (state.scroll_x % 16);
                        while x < vp.right {
                            if x >= vp.left {
                                surf.put_rgb(x, y, pal.canvas_dot);
                            }
                            x += 16;
                        }
                    }
                    y += 16;
                }
            }
            CanvasGrid::Ruled => {
                let mut y = vp.top + 20 - (state.scroll_y % 24);
                while y < vp.bottom {
                    if y >= vp.top {
                        surf.fill_rect(Rect::from_xywh(vp.left, y, vp.width(), 1), pal.canvas_rule);
                    }
                    y += 24;
                }
                let mx = vp.left + 32 - state.scroll_x;
                if mx >= vp.left && mx < vp.right {
                    surf.fill_rect(Rect::from_xywh(mx, vp.top, 1, vp.height()), pal.canvas_margin);
                }
            }
            CanvasGrid::Blank => {}
        }
    }

    // Draw every block card
    let page = state.active_page();
    for (bi, blk) in page.blocks.iter().enumerate() {
        if let Some(card) = state.card_screen_rect(bi) {
            draw_card(surf, font, state, bi, blk, card, vp, ptr, pal);
        }
    }

    // Vertical Scrollbar
    let sb = Layout::scrollbar_rect();
    surf.fill_rect(sb, pal.sidebar_bg);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.left + 1, sb.bottom), pal.panel_border);
    let total_h = state.total_content_height().max(vp.height());
    let thumb_h = ((sb.height() * vp.height()) / total_h).clamp(24, sb.height());
    let max_s = (total_h - vp.height()).max(1);
    let thumb_y = sb.top + ((sb.height() - thumb_h) * state.scroll_y.clamp(0, max_s)) / max_s;
    surf.fill_rounded_rect(
        Rect::from_xywh(sb.left + 2, thumb_y, sb.width() - 4, thumb_h),
        3,
        pal.muted,
    );
}

fn draw_inspector(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::inspector_bar();
    surf.fill_rect(bar, pal.ribbon2_bg);
    surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), pal.panel_border);

    draw_input(
        surf,
        font,
        Layout::block_title_input_rect(),
        &state.active_block_title(),
        "Card title...",
        state.focus == FocusTarget::BlockTitleInput,
        pal,
    );
    draw_input(
        surf,
        font,
        Layout::block_body_input_rect(),
        &state.active_block_body_preview(),
        "Edit active block / task / cell...",
        state.focus == FocusTarget::BlockBodyInput,
        pal,
    );

    let labels = state.inspector_action_labels();
    let has_blk = state.selected_block.is_some();
    for (ai, &lbl) in labels.iter().enumerate() {
        let r = Layout::inspector_action_rect(ai);
        let hov = ptr.hover == Some(HitTarget::InspectorAction(ai));
        draw_pill(surf, font, r, lbl, false, hov, has_blk, false, pal);
    }
}

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &NoteStudioState,
    pal: &Palette,
) {
    let bar = Layout::status_bar();
    surf.fill_rect(bar, pal.ribbon1_bg);
    surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), pal.panel_border);

    let dirty_lbl = if state.dirty { "Modified" } else { "Saved" };
    let left_txt = format!("{dirty_lbl} | {}", state.status_msg);
    let lrect = Layout::status_left_rect();
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        lrect.left,
        lrect.top + 2,
        &left_txt,
        if state.status_is_err { pal.err_fg } else { pal.text },
        lrect,
    );

    let (done, total) = state.active_page().checklist_totals();
    let right_txt = format!(
        "{} > {} | {} cards | {}/{} tasks | {} | {}",
        state.active_notebook().name,
        state.active_section().name,
        state.active_page().blocks.len(),
        done,
        total,
        state.view_mode.short_label(),
        state.theme.short_label()
    );
    let rrect = Layout::status_right_rect();
    let tw = fonts::text_width(Weight::Regular, 12, &right_txt);
    let rx = (rrect.right - tw).max(rrect.left);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        rx,
        rrect.top + 2,
        &right_txt,
        pal.muted,
        rrect,
    );
}
