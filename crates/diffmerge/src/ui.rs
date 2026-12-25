//! Crisp dark-glass violet & slate `uitk` renderer for DiffMerge Studio (`no_std`, zero float).

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::diff::{CharSpan, RowKind, SideRow, UnifiedRow, UnifiedRowKind};
use crate::engine::{DiffMergeApp, Preset, ViewMode};
use crate::layout::{self, HitTarget, DIFF_ROW_H, DIFF_VISIBLE_ROWS, LINE_NO_W};

// ---- Dark-glass DiffMerge Studio Palette (Violet brand accent + diff semantics) ----
const BG_APP: Color = Color::rgb(13, 18, 30);
const BG_TOOLBAR_TOP: Color = Color::rgb(24, 32, 54);
const BG_TOOLBAR_BOT: Color = Color::rgb(18, 25, 42);
const BG_SUBBAR: Color = Color::rgb(16, 22, 37);
const BG_PANEL: Color = Color::rgb(18, 25, 41);
const BG_PANE_HDR: Color = Color::rgb(25, 34, 56);
const BG_CODE: Color = Color::rgb(11, 15, 26);
const BG_GUTTER: Color = Color::rgb(15, 21, 35);
const BG_FILLER: Color = Color::rgb(16, 20, 32);
const BG_STATUS: Color = Color::rgb(12, 17, 29);

const BORDER_DIM: Color = Color::rgb(42, 54, 80);
const BORDER_SUBTLE: Color = Color::rgb(30, 41, 64);

const BTN_IDLE: Color = Color::rgb(28, 39, 62);
const BTN_HOVER: Color = Color::rgb(39, 53, 84);
const BTN_DISABLED: Color = Color::rgb(21, 28, 44);

const VIOLET: Color = Color::rgb(124, 58, 237);
const VIOLET_LIGHT: Color = Color::rgb(192, 132, 252);
const VIOLET_BG: Color = Color::rgb(42, 25, 82);
const VIOLET_HOVER: Color = Color::rgb(142, 78, 248);

const INK_PRIMARY: Color = Color::rgb(242, 246, 252);
const INK_CODE: Color = Color::rgb(206, 218, 236);
const INK_MUTED: Color = Color::rgb(138, 156, 186);
const INK_DIM: Color = Color::rgb(88, 105, 134);

// Diff semantic tones
const ADD_BG: Color = Color::rgb(14, 44, 35);
const ADD_BG_ACTIVE: Color = Color::rgb(18, 58, 46);
const ADD_GUTTER: Color = Color::rgb(16, 56, 44);
const ADD_TEXT: Color = Color::rgb(134, 239, 172);
const ADD_PILL: Color = Color::rgb(17, 62, 48);
const ADD_ACCENT: Color = Color::rgb(52, 211, 153);

const DEL_BG: Color = Color::rgb(52, 18, 31);
const DEL_BG_ACTIVE: Color = Color::rgb(68, 23, 40);
const DEL_GUTTER: Color = Color::rgb(64, 22, 37);
const DEL_TEXT: Color = Color::rgb(253, 164, 175);
const DEL_PILL: Color = Color::rgb(74, 24, 42);
const DEL_ACCENT: Color = Color::rgb(251, 113, 133);

const MOD_BG: Color = Color::rgb(46, 35, 16);
const MOD_BG_ACTIVE: Color = Color::rgb(60, 45, 20);
const MOD_GUTTER: Color = Color::rgb(58, 44, 19);
const MOD_TEXT: Color = Color::rgb(238, 226, 200);
const MOD_PILL: Color = Color::rgb(68, 50, 18);
const MOD_ACCENT: Color = Color::rgb(251, 191, 36);

// Intra-line char diff highlight fills
const INTRALINE_LEFT_BG: Color = Color::rgb(122, 40, 56);
const INTRALINE_LEFT_FG: Color = Color::rgb(255, 234, 238);
const INTRALINE_RIGHT_BG: Color = Color::rgb(24, 96, 66);
const INTRALINE_RIGHT_FG: Color = Color::rgb(224, 255, 238);

const HUNK_HDR_BG: Color = Color::rgb(26, 36, 66);
const HUNK_HDR_TEXT: Color = Color::rgb(196, 181, 253);

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    app: &DiffMergeApp,
    active: bool,
    hover: Option<HitTarget>,
) {
    let title = app.window_title();
    widgets::draw_window_frame(surf, font, &title, active, true);

    let client = Rect::new(1, layout::TITLEBAR_H, surf.width as i32 - 1, surf.height as i32 - 1);
    surf.fill_rect(client, BG_APP);

    draw_toolbar(surf, font, app, hover);
    draw_subbar(surf, font, app, hover);

    match app.view_mode {
        ViewMode::SideBySide => draw_side_by_side(surf, font, app, hover),
        ViewMode::UnifiedPatch => draw_unified_patch(surf, font, app),
    }

    draw_minimap(surf, app, hover == Some(HitTarget::Minimap));
    draw_hunk_bar(surf, font, app, hover);
    draw_statusbar(surf, font, app);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    app: &DiffMergeApp,
    hover: Option<HitTarget>,
) {
    let bar = layout::toolbar_rect();
    surf.fill_vgrad_rect(bar, BG_TOOLBAR_TOP, BG_TOOLBAR_BOT);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), BORDER_DIM);

    // View mode tabs
    draw_tab_btn(
        surf,
        font,
        layout::tab_side_by_side_rect(),
        "Side-by-Side",
        app.view_mode == ViewMode::SideBySide,
        hover == Some(HitTarget::TabSideBySide),
    );
    draw_tab_btn(
        surf,
        font,
        layout::tab_unified_rect(),
        "Unified Patch",
        app.view_mode == ViewMode::UnifiedPatch,
        hover == Some(HitTarget::TabUnified),
    );

    draw_vsep(surf, 203, 40, 60);

    // Hunk navigation
    let has_hunks = !app.diff.hunks.is_empty();
    draw_action_btn(
        surf,
        font,
        layout::btn_prev_hunk_rect(),
        "Prev Hunk",
        has_hunks,
        hover == Some(HitTarget::PrevHunk),
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_next_hunk_rect(),
        "Next Hunk",
        has_hunks,
        hover == Some(HitTarget::NextHunk),
        false,
    );

    draw_vsep(surf, 359, 40, 60);

    // Merge & Swap
    let has_active = app.active_hunk.is_some();
    draw_action_btn(
        surf,
        font,
        layout::btn_copy_l2r_rect(),
        "Copy L->R",
        has_active,
        hover == Some(HitTarget::CopyLeftToRight),
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_copy_r2l_rect(),
        "Copy R->L",
        has_active,
        hover == Some(HitTarget::CopyRightToLeft),
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_swap_rect(),
        "Swap",
        true,
        hover == Some(HitTarget::SwapSides),
        false,
    );

    draw_vsep(surf, 560, 40, 60);

    // Ignore Space checkbox
    draw_checkbox_pill(
        surf,
        font,
        layout::chk_ignore_ws_rect(),
        "Ignore Space",
        app.ignore_whitespace,
        hover == Some(HitTarget::ToggleIgnoreSpace),
    );

    // File I/O buttons
    draw_action_btn(
        surf,
        font,
        layout::btn_load_home_rect(),
        "Load /home",
        true,
        hover == Some(HitTarget::LoadHome),
        false,
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_save_right_rect(),
        "Save Right",
        true,
        hover == Some(HitTarget::SaveRight),
        true,
    );
}

fn draw_subbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    app: &DiffMergeApp,
    hover: Option<HitTarget>,
) {
    let bar = layout::subbar_rect();
    surf.fill_rect(bar, BG_SUBBAR);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), BORDER_SUBTLE);

    // Preset pills
    draw_preset_btn(
        surf,
        font,
        layout::preset_rust_rect(),
        "Rust Refactor",
        app.active_preset == Preset::RustRefactor,
        hover == Some(HitTarget::PresetRust),
    );
    draw_preset_btn(
        surf,
        font,
        layout::preset_config_rect(),
        "Config Diff",
        app.active_preset == Preset::ConfigDiff,
        hover == Some(HitTarget::PresetConfig),
    );
    draw_preset_btn(
        surf,
        font,
        layout::preset_home_rect(),
        "/home Samples",
        app.active_preset == Preset::HomeSamples,
        hover == Some(HitTarget::PresetHome),
    );
    draw_action_btn(
        surf,
        font,
        layout::btn_undo_rect(),
        "Undo",
        app.can_undo(),
        hover == Some(HitTarget::UndoMerge),
        false,
    );

    // Summary badges (+added, -removed, ~changed, =equal, Hunk X / Y)
    let st = app.diff.stats;
    draw_badge(
        surf,
        font,
        layout::badge_added_rect(),
        &format!("+{} add", st.added),
        ADD_PILL,
        ADD_ACCENT,
        ADD_TEXT,
    );
    draw_badge(
        surf,
        font,
        layout::badge_removed_rect(),
        &format!("-{} rem", st.removed),
        DEL_PILL,
        DEL_ACCENT,
        DEL_TEXT,
    );
    draw_badge(
        surf,
        font,
        layout::badge_changed_rect(),
        &format!("~{} chg", st.changed),
        MOD_PILL,
        MOD_ACCENT,
        Color::rgb(253, 224, 130),
    );
    draw_badge(
        surf,
        font,
        layout::badge_equal_rect(),
        &format!("={} eq", st.equal),
        Color::rgb(25, 34, 54),
        BORDER_DIM,
        INK_MUTED,
    );

    let hunk_bg = if app.diff.hunks.is_empty() { ADD_PILL } else { VIOLET_BG };
    let hunk_bd = if app.diff.hunks.is_empty() { ADD_ACCENT } else { VIOLET_LIGHT };
    let hunk_fg = if app.diff.hunks.is_empty() { ADD_TEXT } else { INK_PRIMARY };
    draw_badge(
        surf,
        font,
        layout::badge_hunk_rect(),
        &app.active_hunk_badge_text(),
        hunk_bg,
        hunk_bd,
        hunk_fg,
    );
}

fn draw_side_by_side(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    app: &DiffMergeApp,
    hover: Option<HitTarget>,
) {
    let panel = layout::diff_panel_rect();
    surf.fill_rounded_rect(panel, 4, BG_CODE);
    surf.draw_rounded_outline(panel, 4, BORDER_DIM);

    // Left & Right Pane Headers
    let lhdr = layout::left_header_rect();
    let mhdr = layout::mid_gutter_header_rect();
    let rhdr = layout::right_header_rect();

    surf.fill_rect(Rect::new(lhdr.left + 1, lhdr.top + 1, rhdr.right - 1, lhdr.bottom), BG_PANE_HDR);
    surf.fill_rect(Rect::new(lhdr.left + 1, lhdr.bottom - 1, rhdr.right - 1, lhdr.bottom), BORDER_DIM);

    // Left file label
    surf.fill_circle(lhdr.left + 12, lhdr.top + 13, 4, DEL_ACCENT, lhdr);
    let l_title = format!("LEFT: {} ({} lines)", app.left_name, app.left_lines.len());
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        lhdr.left + 22,
        lhdr.top + 5,
        &l_title,
        INK_PRIMARY,
        Rect::new(lhdr.left + 20, lhdr.top, lhdr.right - 6, lhdr.bottom),
    );

    // Center header separator & icon
    surf.fill_rect(Rect::new(mhdr.left, mhdr.top + 1, mhdr.left + 1, panel.bottom - 1), BORDER_DIM);
    surf.fill_rect(Rect::new(mhdr.right - 1, mhdr.top + 1, mhdr.right, panel.bottom - 1), BORDER_DIM);
    draw_centered_text(surf, font, Weight::Bold, 12, mhdr, "<>", VIOLET_LIGHT);

    // Right file label
    surf.fill_circle(rhdr.left + 12, rhdr.top + 13, 4, ADD_ACCENT, rhdr);
    let dirty_mark = if app.right_dirty { " *" } else { "" };
    let r_title = format!(
        "RIGHT: {}{} ({} lines)",
        app.right_name,
        dirty_mark,
        app.right_lines.len()
    );
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        rhdr.left + 22,
        rhdr.top + 5,
        &r_title,
        INK_PRIMARY,
        Rect::new(rhdr.left + 20, rhdr.top, rhdr.right - 6, rhdr.bottom),
    );

    // Gutter backgrounds
    let ldoc = layout::left_doc_rect();
    let rdoc = layout::right_doc_rect();
    let mid = layout::mid_gutter_rect();
    surf.fill_rect(Rect::new(ldoc.left, ldoc.top, ldoc.left + LINE_NO_W, ldoc.bottom), BG_GUTTER);
    surf.fill_rect(Rect::new(rdoc.left, rdoc.top, rdoc.left + LINE_NO_W, rdoc.bottom), BG_GUTTER);
    surf.fill_rect(Rect::new(mid.left + 1, mid.top, mid.right - 1, mid.bottom), Color::rgb(14, 19, 32));

    // Line number divider hairlines
    surf.fill_rect(
        Rect::new(ldoc.left + LINE_NO_W, ldoc.top, ldoc.left + LINE_NO_W + 1, ldoc.bottom),
        BORDER_SUBTLE,
    );
    surf.fill_rect(
        Rect::new(rdoc.left + LINE_NO_W, rdoc.top, rdoc.left + LINE_NO_W + 1, rdoc.bottom),
        BORDER_SUBTLE,
    );

    // Draw visible rows
    let mut active_vis_start: Option<usize> = None;
    let mut active_vis_end: Option<usize> = None;

    for vis in 0..DIFF_VISIBLE_ROWS {
        let row_idx = app.scroll_row + vis;
        let Some(row) = app.diff.side_rows.get(row_idx) else {
            break;
        };
        let is_active_hunk = row.hunk_id.is_some() && row.hunk_id == app.active_hunk;
        if is_active_hunk {
            if active_vis_start.is_none() {
                active_vis_start = Some(vis);
            }
            active_vis_end = Some(vis);
        }

        let row_y = layout::DIFF_ROWS_TOP + (vis as i32) * DIFF_ROW_H;
        paint_side_row(surf, font, app, row, row_idx, vis, row_y, is_active_hunk, hover);
    }

    // Crisp violet frame around active hunk rows across both panes (respecting partial scroll)
    if let (Some(vs), Some(ve)) = (active_vis_start, active_vis_end) {
        let y0 = layout::DIFF_ROWS_TOP + (vs as i32) * DIFF_ROW_H;
        let y1 = layout::DIFF_ROWS_TOP + ((ve + 1) as i32) * DIFF_ROW_H;
        let frame = Rect::new(ldoc.left, y0, rdoc.right, y1);
        let first_abs = app.scroll_row + vs;
        let last_abs = app.scroll_row + ve;
        let (draw_top, draw_bot) = match app.active_hunk.and_then(|i| app.diff.hunks.get(i)) {
            Some(h) => (
                first_abs == h.first_side_row,
                last_abs + 1 == h.first_side_row + h.side_row_count,
            ),
            None => (true, true),
        };
        if draw_top {
            surf.fill_rect(Rect::new(frame.left, frame.top, frame.right, frame.top + 1), VIOLET_LIGHT);
        }
        if draw_bot {
            surf.fill_rect(Rect::new(frame.left, frame.bottom - 1, frame.right, frame.bottom), VIOLET_LIGHT);
        }
        surf.fill_rect(Rect::new(frame.left, frame.top, frame.left + 3, frame.bottom), VIOLET_LIGHT);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_side_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    app: &DiffMergeApp,
    row: &SideRow,
    row_idx: usize,
    vis: usize,
    row_y: i32,
    is_active: bool,
    hover: Option<HitTarget>,
) {
    let ldoc = layout::left_doc_rect();
    let rdoc = layout::right_doc_rect();
    let l_gutter = Rect::from_xywh(ldoc.left, row_y, LINE_NO_W, DIFF_ROW_H);
    let l_code = Rect::new(ldoc.left + LINE_NO_W + 1, row_y, ldoc.right, row_y + DIFF_ROW_H);
    let r_gutter = Rect::from_xywh(rdoc.left, row_y, LINE_NO_W, DIFF_ROW_H);
    let r_code = Rect::new(rdoc.left + LINE_NO_W + 1, row_y, rdoc.right, row_y + DIFF_ROW_H);

    let (lg_bg, lc_bg, rg_bg, rc_bg, l_fg, r_fg, mid_color) = match row.kind {
        RowKind::Equal => (BG_GUTTER, BG_CODE, BG_GUTTER, BG_CODE, INK_CODE, INK_CODE, None),
        RowKind::Delete => (
            DEL_GUTTER,
            if is_active { DEL_BG_ACTIVE } else { DEL_BG },
            BG_GUTTER,
            BG_FILLER,
            DEL_TEXT,
            INK_DIM,
            Some(DEL_ACCENT),
        ),
        RowKind::Insert => (
            BG_GUTTER,
            BG_FILLER,
            ADD_GUTTER,
            if is_active { ADD_BG_ACTIVE } else { ADD_BG },
            INK_DIM,
            ADD_TEXT,
            Some(ADD_ACCENT),
        ),
        RowKind::Modified => (
            MOD_GUTTER,
            if is_active { MOD_BG_ACTIVE } else { MOD_BG },
            MOD_GUTTER,
            if is_active { MOD_BG_ACTIVE } else { MOD_BG },
            MOD_TEXT,
            MOD_TEXT,
            Some(MOD_ACCENT),
        ),
    };

    surf.fill_rect(l_gutter, lg_bg);
    surf.fill_rect(l_code, lc_bg);
    surf.fill_rect(r_gutter, rg_bg);
    surf.fill_rect(r_code, rc_bg);

    // Subtle filler hatch line for blank half of pure Insert / Delete
    if row.kind == RowKind::Insert {
        let mid_y = row_y + DIFF_ROW_H / 2;
        let mut hx = l_code.left + 8;
        while hx + 8 < l_code.right {
            surf.fill_rect(Rect::from_xywh(hx, mid_y, 6, 1), Color::rgb(28, 36, 56));
            hx += 14;
        }
    } else if row.kind == RowKind::Delete {
        let mid_y = row_y + DIFF_ROW_H / 2;
        let mut hx = r_code.left + 8;
        while hx + 8 < r_code.right {
            surf.fill_rect(Rect::from_xywh(hx, mid_y, 6, 1), Color::rgb(28, 36, 56));
            hx += 14;
        }
    }

    // Center gutter hunk bar & clickable inline '>' merge button on first row of hunk
    if let Some(mc) = mid_color {
        let mg = layout::mid_gutter_row_rect(vis);
        surf.fill_rect(
            Rect::from_xywh(mg.left + 6, row_y, 4, DIFF_ROW_H),
            if is_active { VIOLET_LIGHT } else { mc },
        );
        if let Some(hid) = row.hunk_id {
            if let Some(h) = app.diff.hunks.get(hid) {
                if h.first_side_row == row_idx {
                    let hov = hover == Some(HitTarget::CenterMergeL2R(hid));
                    let btn = Rect::from_xywh(mg.left + 1, row_y + 2, mg.width() - 2, DIFF_ROW_H - 4);
                    surf.fill_rounded_rect(btn, 3, if hov { VIOLET_HOVER } else { VIOLET });
                    draw_centered_text(surf, font, Weight::Bold, 12, btn, ">", INK_PRIMARY);
                }
            }
        }
    }

    // Line numbers
    if let Some(lno) = row.left_line_no {
        let s = format!("{:>3}", lno);
        let c = if row.kind == RowKind::Equal { INK_DIM } else { INK_MUTED };
        draw_text_clipped(surf, font, Weight::Regular, 12, l_gutter.left + 5, row_y + 2, &s, c, l_gutter);
    }
    if let Some(rno) = row.right_line_no {
        let s = format!("{:>3}", rno);
        let c = if row.kind == RowKind::Equal { INK_DIM } else { INK_MUTED };
        draw_text_clipped(surf, font, Weight::Regular, 12, r_gutter.left + 5, row_y + 2, &s, c, r_gutter);
    }

    // Code text (with intra-line character highlights for Modified rows!)
    let l_clip = Rect::new(l_code.left + 4, l_code.top, l_code.right - 4, l_code.bottom);
    let r_clip = Rect::new(r_code.left + 4, r_code.top, r_code.right - 4, r_code.bottom);
    let shift_px = (app.hscroll_chars as i32) * 7;

    if row.kind == RowKind::Modified {
        draw_spanned_line(
            surf,
            font,
            &row.left_text,
            &row.left_spans,
            l_clip.left - shift_px,
            row_y,
            l_fg,
            INTRALINE_LEFT_BG,
            INTRALINE_LEFT_FG,
            l_clip,
        );
        draw_spanned_line(
            surf,
            font,
            &row.right_text,
            &row.right_spans,
            r_clip.left - shift_px,
            row_y,
            r_fg,
            INTRALINE_RIGHT_BG,
            INTRALINE_RIGHT_FG,
            r_clip,
        );
    } else {
        if !row.left_text.is_empty() {
            let expanded = expand_tabs(&row.left_text);
            draw_text_clipped(
                surf,
                font,
                Weight::Regular,
                12,
                l_clip.left - shift_px,
                row_y + 2,
                &expanded,
                l_fg,
                l_clip,
            );
        }
        if !row.right_text.is_empty() {
            let expanded = expand_tabs(&row.right_text);
            draw_text_clipped(
                surf,
                font,
                Weight::Regular,
                12,
                r_clip.left - shift_px,
                row_y + 2,
                &expanded,
                r_fg,
                r_clip,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_spanned_line(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    text: &str,
    spans: &[CharSpan],
    start_x: i32,
    row_y: i32,
    normal_fg: Color,
    chg_bg: Color,
    chg_fg: Color,
    clip: Rect,
) {
    if spans.is_empty() {
        let expanded = expand_tabs(text);
        draw_text_clipped(surf, font, Weight::Regular, 12, start_x, row_y + 2, &expanded, normal_fg, clip);
        return;
    }
    let mut cx = start_x;
    for sp in spans {
        if cx >= clip.right {
            break;
        }
        let Some(slice) = text.get(sp.start..sp.end) else {
            continue;
        };
        if slice.is_empty() {
            continue;
        }
        let expanded = expand_tabs(slice);
        let w = fonts::text_width(Weight::Regular, 12, &expanded);
        if sp.changed && cx + w > clip.left {
            let hl = Rect::from_xywh(cx, row_y + 2, w.max(3), DIFF_ROW_H - 4).intersect(clip);
            if !hl.is_empty() {
                surf.fill_rounded_rect(hl, 2, chg_bg);
            }
        }
        let fg = if sp.changed { chg_fg } else { normal_fg };
        let next_x = fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            cx,
            row_y + 2,
            &expanded,
            fg,
            clip,
        );
        cx = next_x;
    }
}

fn draw_unified_patch(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    app: &DiffMergeApp,
) {
    let panel = layout::diff_panel_rect();
    surf.fill_rounded_rect(panel, 4, BG_CODE);
    surf.draw_rounded_outline(panel, 4, BORDER_DIM);

    let hdr = layout::unified_header_rect();
    surf.fill_rect(Rect::new(hdr.left + 1, hdr.top + 1, hdr.right - 1, hdr.bottom), BG_PANE_HDR);
    surf.fill_rect(Rect::new(hdr.left + 1, hdr.bottom - 1, hdr.right - 1, hdr.bottom), BORDER_DIM);

    surf.fill_circle(hdr.left + 12, hdr.top + 13, 4, VIOLET_LIGHT, hdr);
    let hdr_txt = format!(
        "UNIFIED PATCH: a/{} -> b/{} ({} hunks, {} rows)",
        app.left_name,
        app.right_name,
        app.diff.hunks.len(),
        app.diff.unified_rows.len(),
    );
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        hdr.left + 22,
        hdr.top + 5,
        &hdr_txt,
        INK_PRIMARY,
        Rect::new(hdr.left + 20, hdr.top, hdr.right - 8, hdr.bottom),
    );

    let udoc = layout::unified_doc_rect();
    let g1_x = udoc.left;
    let g2_x = udoc.left + LINE_NO_W;
    let code_x = g2_x + LINE_NO_W + 2;

    surf.fill_rect(Rect::new(g1_x, udoc.top, code_x - 1, udoc.bottom), BG_GUTTER);
    surf.fill_rect(Rect::new(g2_x, udoc.top, g2_x + 1, udoc.bottom), BORDER_SUBTLE);
    surf.fill_rect(Rect::new(code_x - 2, udoc.top, code_x - 1, udoc.bottom), BORDER_DIM);

    if app.diff.hunks.is_empty() {
        draw_text_clipped(
            surf,
            font,
            Weight::Bold,
            14,
            code_x + 16,
            udoc.top + 48,
            "No differences — files are identical (empty unified patch).",
            ADD_TEXT,
            udoc,
        );
        return;
    }

    let shift_px = (app.hscroll_chars as i32) * 7;
    for vis in 0..DIFF_VISIBLE_ROWS {
        let row_idx = app.scroll_row + vis;
        let Some(row) = app.diff.unified_rows.get(row_idx) else {
            break;
        };
        let row_y = layout::DIFF_ROWS_TOP + (vis as i32) * DIFF_ROW_H;
        paint_unified_row(surf, font, row, row_y, udoc, g1_x, g2_x, code_x, shift_px, app.active_hunk);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_unified_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    row: &UnifiedRow,
    row_y: i32,
    udoc: Rect,
    g1_x: i32,
    g2_x: i32,
    code_x: i32,
    shift_px: i32,
    active_hunk: Option<usize>,
) {
    let is_active = row.hunk_id.is_some() && row.hunk_id == active_hunk;
    let full_row = Rect::new(code_x, row_y, udoc.right, row_y + DIFF_ROW_H);
    let g1_rect = Rect::from_xywh(g1_x, row_y, LINE_NO_W, DIFF_ROW_H);
    let g2_rect = Rect::from_xywh(g2_x + 1, row_y, LINE_NO_W - 1, DIFF_ROW_H);

    let (bg, fg, weight) = match row.kind {
        UnifiedRowKind::FileHeader => (Color::rgb(21, 29, 48), INK_PRIMARY, Weight::Bold),
        UnifiedRowKind::HunkHeader => (
            if is_active { VIOLET_BG } else { HUNK_HDR_BG },
            HUNK_HDR_TEXT,
            Weight::Bold,
        ),
        UnifiedRowKind::Context => (BG_CODE, INK_CODE, Weight::Regular),
        UnifiedRowKind::Delete => (
            if is_active { DEL_BG_ACTIVE } else { DEL_BG },
            DEL_TEXT,
            Weight::Regular,
        ),
        UnifiedRowKind::Insert => (
            if is_active { ADD_BG_ACTIVE } else { ADD_BG },
            ADD_TEXT,
            Weight::Regular,
        ),
    };

    surf.fill_rect(full_row, bg);
    if is_active {
        surf.fill_rect(Rect::from_xywh(udoc.left, row_y, 3, DIFF_ROW_H), VIOLET_LIGHT);
    }

    if let Some(lno) = row.left_line_no {
        let s = format!("{:>3}", lno);
        draw_text_clipped(surf, font, Weight::Regular, 12, g1_rect.left + 5, row_y + 2, &s, INK_DIM, g1_rect);
    }
    if let Some(rno) = row.right_line_no {
        let s = format!("{:>3}", rno);
        draw_text_clipped(surf, font, Weight::Regular, 12, g2_rect.left + 4, row_y + 2, &s, INK_DIM, g2_rect);
    }

    let code_clip = Rect::new(code_x + 6, row_y, udoc.right - 6, row_y + DIFF_ROW_H);
    let expanded = expand_tabs(&row.text);
    draw_text_clipped(
        surf,
        font,
        weight,
        12,
        code_clip.left - shift_px,
        row_y + 2,
        &expanded,
        fg,
        code_clip,
    );
}

fn draw_minimap(surf: &mut SurfaceMut<'_>, app: &DiffMergeApp, hovered: bool) {
    let mm = layout::minimap_rect();
    surf.fill_rounded_rect(mm, 4, Color::rgb(15, 21, 35));
    surf.draw_rounded_outline(mm, 4, if hovered { VIOLET_LIGHT } else { BORDER_DIM });

    let total = app.total_rows();
    if total == 0 {
        return;
    }
    let track_top = mm.top + 4;
    let track_h = (mm.height() - 8).max(1) as usize;

    // Paint colored markers for each changed row
    match app.view_mode {
        ViewMode::SideBySide => {
            for (idx, row) in app.diff.side_rows.iter().enumerate() {
                if row.kind == RowKind::Equal {
                    continue;
                }
                let y = track_top + ((idx * track_h) / total) as i32;
                let h = ((track_h / total).max(3) as i32).min(6);
                let col = if row.hunk_id == app.active_hunk && row.hunk_id.is_some() {
                    VIOLET_LIGHT
                } else {
                    match row.kind {
                        RowKind::Insert => ADD_ACCENT,
                        RowKind::Delete => DEL_ACCENT,
                        RowKind::Modified => MOD_ACCENT,
                        RowKind::Equal => INK_DIM,
                    }
                };
                surf.fill_rect(Rect::from_xywh(mm.left + 3, y, mm.width() - 6, h), col);
            }
        }
        ViewMode::UnifiedPatch => {
            for (idx, row) in app.diff.unified_rows.iter().enumerate() {
                let col = match row.kind {
                    UnifiedRowKind::Insert => ADD_ACCENT,
                    UnifiedRowKind::Delete => DEL_ACCENT,
                    UnifiedRowKind::HunkHeader => VIOLET_LIGHT,
                    _ => continue,
                };
                let y = track_top + ((idx * track_h) / total) as i32;
                let h = ((track_h / total).max(3) as i32).min(6);
                surf.fill_rect(Rect::from_xywh(mm.left + 3, y, mm.width() - 6, h), col);
            }
        }
    }

    // Viewport thumb overlay
    let thumb_y = track_top + ((app.scroll_row * track_h) / total) as i32;
    let vis_clamped = DIFF_VISIBLE_ROWS.min(total);
    let thumb_h = ((vis_clamped * track_h) / total).max(16) as i32;
    let thumb_bot = (thumb_y + thumb_h).min(mm.bottom - 3);
    let thumb = Rect::new(mm.left + 1, thumb_y, mm.right - 1, thumb_bot);
    surf.fill_rect_alpha(thumb, Color::rgb(192, 132, 252), 45);
    surf.draw_rect_outline(thumb, Color::rgb(167, 139, 250), 1);
}

fn draw_hunk_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    app: &DiffMergeApp,
    hover: Option<HitTarget>,
) {
    let bar = layout::hunk_bar_rect();
    surf.fill_rounded_rect(bar, 4, BG_PANEL);
    surf.draw_rounded_outline(bar, 4, BORDER_DIM);

    let lbl_r = layout::hunk_bar_label_rect();
    draw_text_clipped(surf, font, Weight::Bold, 12, lbl_r.left, lbl_r.top + 4, "Hunks:", INK_MUTED, lbl_r);

    if app.diff.hunks.is_empty() {
        let banner = layout::hunk_identical_banner_rect();
        surf.fill_rounded_rect(banner, 4, ADD_PILL);
        surf.draw_rounded_outline(banner, 4, ADD_ACCENT);
        draw_text_clipped(
            surf,
            font,
            Weight::Bold,
            12,
            banner.left + 12,
            banner.top + 6,
            "All hunks resolved — left and right files are identical",
            ADD_TEXT,
            banner,
        );
        return;
    }

    let (h_start, h_end) = app.visible_hunk_window();
    for (slot, hunk_idx) in (h_start..h_end).enumerate() {
        let Some(hunk) = app.diff.hunks.get(hunk_idx) else {
            continue;
        };
        let card = layout::hunk_card_rect(slot);
        let selected = app.active_hunk == Some(hunk_idx);
        let hovered = hover == Some(HitTarget::HunkCard(slot));
        let bg = if selected {
            VIOLET_BG
        } else if hovered {
            BTN_HOVER
        } else {
            BTN_IDLE
        };
        let bd = if selected { VIOLET_LIGHT } else { BORDER_DIM };
        surf.fill_rounded_rect(card, 4, bg);
        surf.draw_rounded_outline(card, 4, bd);

        let dot_col = if hunk.changed > 0 {
            MOD_ACCENT
        } else if hunk.added > 0 && hunk.removed == 0 {
            ADD_ACCENT
        } else {
            DEL_ACCENT
        };
        surf.fill_circle(card.left + 10, card.top + 14, 4, dot_col, card);
        draw_text_clipped(
            surf,
            font,
            if selected { Weight::Bold } else { Weight::Regular },
            12,
            card.left + 18,
            card.top + 6,
            &hunk.label,
            if selected { INK_PRIMARY } else { INK_CODE },
            Rect::new(card.left + 18, card.top, card.right - 6, card.bottom),
        );
    }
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

fn draw_statusbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, app: &DiffMergeApp) {
    let bar = layout::statusbar_rect();
    surf.fill_rect(bar, BG_STATUS);
    surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), BORDER_DIM);

    // Keyboard shortcuts hint on right (measure first so left clip adapts cleanly)
    let hints = "N/P Hunk | L/R Merge | Tab View | W Space | Ctrl+S Save";
    let w = fonts::text_width(Weight::Regular, 12, hints);
    let hx = (bar.right - w - 10).max(380);

    // Status message on left
    let left_clip = Rect::new(bar.left + 10, bar.top + 2, (hx - 12).max(bar.left + 80), bar.bottom - 2);
    surf.fill_circle(bar.left + 12, bar.top + 14, 3, VIOLET_LIGHT, bar);
    let status_txt = fit_text(
        Weight::Regular,
        12,
        &app.status_msg,
        (left_clip.right - (bar.left + 21)).max(0),
    );
    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        bar.left + 21,
        bar.top + 6,
        &status_txt,
        INK_CODE,
        left_clip,
    );

    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        hx,
        bar.top + 6,
        hints,
        INK_DIM,
        Rect::new(hx - 2, bar.top + 2, bar.right - 6, bar.bottom - 2),
    );
}

// ---- Reusable Crisp UI Primitives ----

fn draw_vsep(surf: &mut SurfaceMut<'_>, x: i32, y0: i32, y1: i32) {
    surf.fill_rect(Rect::new(x, y0, x + 1, y1), BORDER_DIM);
}

fn draw_tab_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
) {
    let bg = if selected {
        VIOLET
    } else if hovered {
        BTN_HOVER
    } else {
        BTN_IDLE
    };
    let bd = if selected { VIOLET_LIGHT } else { BORDER_DIM };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, bd);
    draw_centered_text(
        surf,
        font,
        if selected { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        if selected { INK_PRIMARY } else { INK_CODE },
    );
}

fn draw_action_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    enabled: bool,
    hovered: bool,
    primary: bool,
) {
    let (bg, bd, fg) = if !enabled {
        (BTN_DISABLED, BORDER_SUBTLE, INK_DIM)
    } else if primary {
        (
            if hovered { VIOLET_HOVER } else { VIOLET },
            VIOLET_LIGHT,
            INK_PRIMARY,
        )
    } else {
        (
            if hovered { BTN_HOVER } else { BTN_IDLE },
            if hovered { VIOLET_LIGHT } else { BORDER_DIM },
            INK_PRIMARY,
        )
    };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, bd);
    draw_centered_text(
        surf,
        font,
        if primary { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        fg,
    );
}

fn draw_preset_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
) {
    let bg = if selected {
        VIOLET_BG
    } else if hovered {
        BTN_HOVER
    } else {
        BTN_IDLE
    };
    let bd = if selected { VIOLET_LIGHT } else { BORDER_DIM };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, bd);
    draw_centered_text(
        surf,
        font,
        if selected { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        if selected { INK_PRIMARY } else { INK_MUTED },
    );
}

fn draw_checkbox_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    checked: bool,
    hovered: bool,
) {
    let bg = if checked {
        VIOLET_BG
    } else if hovered {
        BTN_HOVER
    } else {
        BTN_IDLE
    };
    let bd = if checked { VIOLET_LIGHT } else { BORDER_DIM };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, bd);

    let box_r = Rect::from_xywh(rect.left + 6, rect.top + 6, 12, 12);
    surf.fill_rounded_rect(box_r, 2, if checked { VIOLET } else { BG_CODE });
    surf.draw_rounded_outline(box_r, 2, if checked { VIOLET_LIGHT } else { INK_MUTED });
    if checked {
        // Crisp integer checkmark inside 12x12 box
        surf.fill_rect(Rect::from_xywh(box_r.left + 3, box_r.top + 6, 2, 2), INK_PRIMARY);
        surf.fill_rect(Rect::from_xywh(box_r.left + 4, box_r.top + 7, 2, 2), INK_PRIMARY);
        surf.fill_rect(Rect::from_xywh(box_r.left + 6, box_r.top + 5, 2, 2), INK_PRIMARY);
        surf.fill_rect(Rect::from_xywh(box_r.left + 7, box_r.top + 3, 2, 2), INK_PRIMARY);
    }

    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        rect.left + 22,
        rect.top + 4,
        label,
        if checked { INK_PRIMARY } else { INK_CODE },
        Rect::new(rect.left + 21, rect.top, rect.right - 4, rect.bottom),
    );
}

fn draw_badge(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    bg: Color,
    border: Color,
    fg: Color,
) {
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);
    draw_centered_text(surf, font, Weight::Bold, 12, rect, label, fg);
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    color: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - w) / 2).max(2);
    let y = rect.top + ((rect.height() - FONT_H) / 2);
    fonts::draw_text(surf, font, weight, px, x, y, text, color, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_text_clipped(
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

fn expand_tabs(s: &str) -> String {
    if !s.contains('\t') {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        if ch == '\t' {
            out.push_str("    ");
        } else {
            out.push(ch);
        }
    }
    out
}
