//! Crisp dark-glass developer UI renderer for GitDesk (`no_std + alloc`, zero float).

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{
    fonts::{self, Weight},
    widgets,
};

use crate::diff::{build_split_rows, build_unified_rows, diff_hunks, LineKind, SplitRow, UnifiedRow};
use crate::engine::{DiffMode, FilePane, FocusField, StatusBadge, Tab, Workbench};
use crate::layout::{self, HitTarget};
use crate::sha1::short_sha;

// Cohesive dark-glass developer palette
const BG_APP: Color = Color::rgb(15, 21, 35);
const BG_TOOLBAR: Color = Color::rgb(19, 27, 44);
const BG_PANEL: Color = Color::rgb(22, 31, 49);
const BG_PANEL_HDR: Color = Color::rgb(28, 40, 62);
const BG_CODE: Color = Color::rgb(11, 16, 28);
const BG_INPUT: Color = Color::rgb(10, 15, 26);
const BG_STATUSBAR: Color = Color::rgb(13, 19, 32);

const BORDER_DIM: Color = Color::rgb(42, 57, 84);
const BORDER_SUBTLE: Color = Color::rgb(33, 46, 70);
const BORDER_ACCENT: Color = Color::rgb(56, 189, 248);

const ROW_HOVER: Color = Color::rgb(31, 45, 70);
const ROW_SELECTED: Color = Color::rgb(29, 58, 96);
const BTN_IDLE: Color = Color::rgb(30, 42, 66);
const BTN_HOVER: Color = Color::rgb(40, 56, 86);
const BTN_PRIMARY_TOP: Color = Color::rgb(37, 114, 196);
const BTN_PRIMARY_BOT: Color = Color::rgb(27, 84, 156);
const BTN_PRIMARY_HOVER: Color = Color::rgb(50, 134, 218);

const INK_PRIMARY: Color = Color::rgb(241, 246, 252);
const INK_SECONDARY: Color = Color::rgb(203, 216, 232);
const INK_MUTED: Color = Color::rgb(138, 159, 188);
const INK_DIM: Color = Color::rgb(96, 116, 146);

const SKY: Color = Color::rgb(56, 189, 248);
const SKY_BG: Color = Color::rgb(20, 51, 82);
const EMERALD: Color = Color::rgb(52, 211, 153);
const EMERALD_TEXT: Color = Color::rgb(118, 238, 192);
const EMERALD_BG: Color = Color::rgb(16, 46, 39);
const EMERALD_PILL: Color = Color::rgb(18, 66, 52);
const ROSE: Color = Color::rgb(251, 113, 133);
const ROSE_TEXT: Color = Color::rgb(253, 164, 178);
const ROSE_BG: Color = Color::rgb(52, 21, 34);
const ROSE_PILL: Color = Color::rgb(78, 26, 44);
const AMBER: Color = Color::rgb(251, 191, 36);
const AMBER_PILL: Color = Color::rgb(68, 52, 18);
const VIOLET: Color = Color::rgb(167, 139, 250);
const VIOLET_PILL: Color = Color::rgb(46, 34, 82);
const HUNK_BG: Color = Color::rgb(23, 41, 68);
const HUNK_TEXT: Color = Color::rgb(125, 211, 252);

const LANE_COLORS: [Color; 4] = [SKY, VIOLET, EMERALD, AMBER];

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    active: bool,
    hover: Option<HitTarget>,
) {
    let title = wb.window_title();
    widgets::draw_window_frame(surf, font, &title, active, true);

    // Fill main client area dark-glass slate
    let client = Rect::new(1, layout::TITLEBAR_H, surf.width as i32 - 1, surf.height as i32 - 1);
    surf.fill_rect(client, BG_APP);

    draw_toolbar(surf, font, wb, hover);

    match wb.tab {
        Tab::Changes => draw_changes_tab(surf, font, wb, hover),
        Tab::Graph => draw_graph_tab(surf, font, wb, hover),
        Tab::Branches => draw_branches_tab(surf, font, wb, hover),
    }

    draw_statusbar(surf, font, wb);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let bar = layout::toolbar_rect();
    surf.fill_vgrad_rect(bar, Color::rgb(23, 33, 52), BG_TOOLBAR);
    surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), BORDER_DIM);

    let repo = wb.repo();

    // Repo selector pill
    let r_repo = layout::repo_btn_rect();
    let repo_hov = hover == Some(HitTarget::RepoCycle);
    draw_pill_btn(surf, r_repo, if repo_hov { BTN_HOVER } else { BTN_IDLE }, BORDER_DIM);
    surf.fill_circle(r_repo.left + 11, r_repo.top + 12, 4, SKY, r_repo);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        r_repo.left + 20,
        r_repo.top + 4,
        &repo.name,
        INK_PRIMARY,
        Rect::new(r_repo.left + 18, r_repo.top, r_repo.right - 14, r_repo.bottom),
    );
    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        r_repo.right - 13,
        r_repo.top + 4,
        "v",
        INK_MUTED,
        r_repo,
    );

    // Branch badge pill
    let r_br = layout::branch_badge_rect();
    let br_hov = hover == Some(HitTarget::BranchBadge);
    draw_pill_btn(surf, r_br, if br_hov { SKY_BG } else { Color::rgb(20, 38, 62) }, Color::rgb(46, 98, 146));
    draw_branch_glyph(surf, r_br.left + 9, r_br.top + 7, SKY);
    let br_label = if repo.detached_head.is_some() {
        format!("@{}", short_sha(&wb.head_sha()))
    } else {
        repo.current_branch.clone()
    };
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        r_br.left + 20,
        r_br.top + 4,
        &br_label,
        HUNK_TEXT,
        Rect::new(r_br.left + 18, r_br.top, r_br.right - 6, r_br.bottom),
    );

    // Navigation Tabs
    let dirty_n = wb.total_dirty_count();
    let commits_n = repo.commits.len();
    let branches_n = repo.branches.len();

    draw_nav_tab(
        surf,
        font,
        layout::tab_changes_rect(),
        &format!("Changes ({})", dirty_n),
        wb.tab == Tab::Changes,
        hover == Some(HitTarget::TabChanges),
    );
    draw_nav_tab(
        surf,
        font,
        layout::tab_graph_rect(),
        &format!("Graph ({})", commits_n),
        wb.tab == Tab::Graph,
        hover == Some(HitTarget::TabGraph),
    );
    draw_nav_tab(
        surf,
        font,
        layout::tab_branches_rect(),
        &format!("Branches ({})", branches_n),
        wb.tab == Tab::Branches,
        hover == Some(HitTarget::TabBranches),
    );

    // Diff mode button (Split / Unified)
    let r_diff = layout::diff_mode_btn_rect();
    let diff_hov = hover == Some(HitTarget::DiffModeToggle);
    draw_pill_btn(
        surf,
        r_diff,
        if diff_hov { BTN_HOVER } else { BTN_IDLE },
        if wb.diff_mode == DiffMode::Split { BORDER_ACCENT } else { BORDER_DIM },
    );
    let diff_lbl = match wb.diff_mode {
        DiffMode::Split => "Split Diff",
        DiffMode::Unified => "Unified",
    };
    draw_centered_text(surf, font, Weight::Bold, 12, r_diff, diff_lbl, INK_PRIMARY);

    // Quick Stash / Pop button
    let r_st = layout::quick_stash_btn_rect();
    let st_hov = hover == Some(HitTarget::QuickStash);
    draw_pill_btn(surf, r_st, if st_hov { BTN_HOVER } else { BTN_IDLE }, BORDER_DIM);
    let st_lbl = if dirty_n > 0 {
        "Stash"
    } else if !repo.stashes.is_empty() {
        "Pop"
    } else {
        "Clean"
    };
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        12,
        r_st,
        st_lbl,
        if dirty_n > 0 { AMBER } else { EMERALD },
    );
}

fn draw_nav_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
) {
    let bg = if active {
        ROW_SELECTED
    } else if hovered {
        ROW_HOVER
    } else {
        Color::rgb(20, 29, 46)
    };
    let border = if active { BORDER_ACCENT } else { BORDER_SUBTLE };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    if active {
        surf.fill_rect(
            Rect::new(rect.left + 8, rect.bottom - 2, rect.right - 8, rect.bottom),
            SKY,
        );
    }
    draw_centered_text(
        surf,
        font,
        if active { Weight::Bold } else { Weight::Regular },
        12,
        rect,
        label,
        if active { INK_PRIMARY } else { INK_SECONDARY },
    );
}

// ============================================================================
// Tab 1: Changes (Staged + Unstaged + Commit Composer + Split/Unified Diff)
// ============================================================================

fn draw_changes_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    draw_staged_panel(surf, font, wb, hover);
    draw_unstaged_panel(surf, font, wb, hover);
    draw_commit_panel(surf, font, wb, hover);
    draw_diff_panel(surf, font, wb, hover);
}

fn draw_staged_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let panel = layout::staged_panel_rect();
    draw_panel_box(surf, panel, 24);

    let staged = wb.staged_indices();
    surf.fill_circle(panel.left + 12, panel.top + 12, 4, EMERALD, panel);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        panel.left + 21,
        panel.top + 4,
        &format!("STAGED ({})", staged.len()),
        EMERALD_TEXT,
        panel,
    );

    let r_unstage_all = layout::unstage_all_btn_rect();
    draw_mini_btn(
        surf,
        font,
        r_unstage_all,
        "Unstage All",
        hover == Some(HitTarget::UnstageAll),
        INK_SECONDARY,
    );

    if staged.is_empty() {
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            panel.left + 16,
            panel.top + 44,
            "No staged changes yet.",
            INK_DIM,
            panel,
        );
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            panel.left + 16,
            panel.top + 64,
            "Click '+' or Stage Hunk.",
            INK_DIM,
            panel,
        );
        return;
    }

    for vis in 0..layout::STAGED_VISIBLE_ROWS {
        let Some(&fi) = staged.get(wb.staged_scroll + vis) else {
            break;
        };
        let f = &wb.repo().files[fi];
        let row = layout::staged_row_rect(vis);
        let qbtn = layout::staged_quick_btn_rect(vis);
        let selected = wb.selected_pane == FilePane::Staged && wb.selected_path == f.path;
        let hovered = matches!(
            hover,
            Some(HitTarget::StagedRow(v)) | Some(HitTarget::StagedQuickAction(v)) if v == vis
        );
        draw_file_row(
            surf,
            font,
            row,
            qbtn,
            f.staged_badge().unwrap_or(StatusBadge::Modified),
            &f.path,
            f.staged_stats(),
            selected,
            hovered,
            hover == Some(HitTarget::StagedQuickAction(vis)),
            "-",
            AMBER,
        );
    }
}

fn draw_unstaged_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let panel = layout::unstaged_panel_rect();
    draw_panel_box(surf, panel, 24);

    let unstaged = wb.unstaged_indices();
    surf.fill_circle(panel.left + 12, panel.top + 12, 4, AMBER, panel);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        panel.left + 21,
        panel.top + 4,
        &format!("CHANGES ({})", unstaged.len()),
        AMBER,
        panel,
    );

    let r_stage_all = layout::stage_all_btn_rect();
    draw_mini_btn(
        surf,
        font,
        r_stage_all,
        "Stage All",
        hover == Some(HitTarget::StageAll),
        EMERALD_TEXT,
    );

    if unstaged.is_empty() {
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            panel.left + 16,
            panel.top + 52,
            "Working tree clean!",
            EMERALD,
            panel,
        );
        return;
    }

    for vis in 0..layout::UNSTAGED_VISIBLE_ROWS {
        let Some(&fi) = unstaged.get(wb.unstaged_scroll + vis) else {
            break;
        };
        let f = &wb.repo().files[fi];
        let row = layout::unstaged_row_rect(vis);
        let qbtn = layout::unstaged_quick_btn_rect(vis);
        let selected = wb.selected_pane == FilePane::Unstaged && wb.selected_path == f.path;
        let hovered = matches!(
            hover,
            Some(HitTarget::UnstagedRow(v)) | Some(HitTarget::UnstagedQuickAction(v)) if v == vis
        );
        draw_file_row(
            surf,
            font,
            row,
            qbtn,
            f.unstaged_badge().unwrap_or(StatusBadge::Modified),
            &f.path,
            f.unstaged_stats(),
            selected,
            hovered,
            hover == Some(HitTarget::UnstagedQuickAction(vis)),
            "+",
            EMERALD,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_file_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    row: Rect,
    qbtn: Rect,
    badge: StatusBadge,
    path: &str,
    stats: crate::diff::DiffStats,
    selected: bool,
    hovered: bool,
    qbtn_hovered: bool,
    quick_sym: &str,
    quick_ink: Color,
) {
    if selected {
        surf.fill_rounded_rect(row, 4, ROW_SELECTED);
        surf.fill_rect(Rect::from_xywh(row.left, row.top + 3, 3, row.height() - 6), SKY);
    } else if hovered {
        surf.fill_rounded_rect(row, 4, ROW_HOVER);
    }

    // Status letter pill
    let (b_bg, b_fg) = badge_colors(badge);
    let b_rect = Rect::from_xywh(row.left + 6, row.top + 4, 16, 16);
    surf.fill_rounded_rect(b_rect, 3, b_bg);
    draw_centered_text(surf, font, Weight::Bold, 12, b_rect, badge.letter(), b_fg);

    // Compact +N -M stat measured cleanly from left of quick button
    let add_str = if stats.added > 0 {
        format!("+{}", stats.added)
    } else {
        String::new()
    };
    let rem_str = if stats.removed > 0 {
        format!("-{}", stats.removed)
    } else {
        String::new()
    };
    let add_w = if add_str.is_empty() { 0 } else { fonts::text_width(Weight::Regular, 12, &add_str) };
    let rem_w = if rem_str.is_empty() { 0 } else { fonts::text_width(Weight::Regular, 12, &rem_str) };
    let gap = if !add_str.is_empty() && !rem_str.is_empty() { 5 } else { 0 };
    let stats_total_w = add_w + gap + rem_w;
    let stats_left = qbtn.left - 6 - stats_total_w;

    // Compact filename display truncated cleanly with ellipsis before stats
    let name_max_w = (stats_left - (row.left + 26) - 6).max(40);
    let compact = compact_path(path, 28);
    let disp_name = fit_text_ellipsis(
        if selected { Weight::Bold } else { Weight::Regular },
        12,
        &compact,
        name_max_w,
    );
    draw_text_clipped(
        surf,
        font,
        if selected { Weight::Bold } else { Weight::Regular },
        12,
        row.left + 26,
        row.top + 4,
        &disp_name,
        if selected { INK_PRIMARY } else { INK_SECONDARY },
        Rect::new(row.left + 26, row.top, stats_left - 4, row.bottom),
    );

    if !add_str.is_empty() {
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            stats_left,
            row.top + 4,
            &add_str,
            EMERALD,
            row,
        );
    }
    if !rem_str.is_empty() {
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            stats_left + add_w + gap,
            row.top + 4,
            &rem_str,
            ROSE,
            row,
        );
    }

    // Quick stage/unstage chip
    surf.fill_rounded_rect(
        qbtn,
        4,
        if qbtn_hovered {
            Color::rgb(46, 66, 98)
        } else {
            Color::rgb(26, 38, 58)
        },
    );
    surf.draw_rounded_outline(qbtn, 4, BORDER_DIM);
    draw_centered_text(surf, font, Weight::Bold, 12, qbtn, quick_sym, quick_ink);
}

fn draw_commit_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let panel = layout::commit_panel_rect();
    draw_panel_box(surf, panel, 24);

    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        panel.left + 10,
        panel.top + 4,
        "COMMIT",
        INK_PRIMARY,
        panel,
    );

    let prefixes = ["feat:", "fix:", "refac:"];
    for (i, p) in prefixes.iter().enumerate() {
        draw_mini_btn(
            surf,
            font,
            layout::commit_prefix_rect(i),
            p,
            hover == Some(HitTarget::CommitPrefix(i)),
            SKY,
        );
    }

    // Amend toggle
    let r_amend = layout::amend_btn_rect();
    let amend_bg = if wb.amend_mode {
        AMBER_PILL
    } else if hover == Some(HitTarget::AmendToggle) {
        BTN_HOVER
    } else {
        BTN_IDLE
    };
    surf.fill_rounded_rect(r_amend, 4, amend_bg);
    surf.draw_rounded_outline(r_amend, 4, if wb.amend_mode { AMBER } else { BORDER_DIM });
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        12,
        r_amend,
        if wb.amend_mode { "*Amend" } else { "Amend" },
        if wb.amend_mode { AMBER } else { INK_MUTED },
    );

    // Commit message input box
    let r_in = layout::commit_input_rect();
    let focused = wb.focus == FocusField::CommitMessage;
    draw_dark_input(
        surf,
        font,
        r_in,
        &wb.commit_msg,
        "Commit summary (press c)...",
        focused,
    );

    // Staged summary line
    let (staged_n, stats) = wb.staged_totals();
    let info_text = if staged_n > 0 {
        format!(
            "{} staged  +{} -{}  on {}",
            staged_n,
            stats.added,
            stats.removed,
            wb.repo().current_branch
        )
    } else {
        String::from("0 staged - stage hunks to commit")
    };
    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        panel.left + 14,
        panel.top + 68,
        &info_text,
        if staged_n > 0 { EMERALD_TEXT } else { INK_MUTED },
        panel,
    );

    // Commit submit button
    let r_sub = layout::commit_submit_rect();
    let can_commit = (staged_n > 0 || wb.amend_mode) && !wb.commit_msg.trim().is_empty();
    let sub_hov = hover == Some(HitTarget::CommitSubmit);
    if can_commit {
        surf.fill_rounded_vgrad(
            r_sub,
            5,
            if sub_hov { BTN_PRIMARY_HOVER } else { BTN_PRIMARY_TOP },
            BTN_PRIMARY_BOT,
        );
        surf.draw_rounded_outline(r_sub, 5, SKY);
    } else {
        surf.fill_rounded_rect(
            r_sub,
            5,
            if sub_hov { BTN_HOVER } else { Color::rgb(26, 40, 62) },
        );
        surf.draw_rounded_outline(r_sub, 5, BORDER_DIM);
    }
    let commit_lbl = if wb.amend_mode {
        "Amend HEAD"
    } else {
        "Commit Staged"
    };
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        12,
        r_sub,
        commit_lbl,
        if can_commit { INK_PRIMARY } else { INK_SECONDARY },
    );

    // Discard button
    let r_disc = layout::discard_btn_rect();
    let disc_hov = hover == Some(HitTarget::DiscardSelected);
    surf.fill_rounded_rect(r_disc, 5, if disc_hov { ROSE_PILL } else { BTN_IDLE });
    surf.draw_rounded_outline(r_disc, 5, if disc_hov { ROSE } else { BORDER_DIM });
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        12,
        r_disc,
        "Discard",
        if disc_hov { ROSE_TEXT } else { ROSE },
    );
}

fn draw_diff_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let panel = layout::diff_panel_rect();
    surf.fill_rounded_rect(panel, 6, BG_CODE);
    surf.draw_rounded_outline(panel, 6, BORDER_DIM);

    // Header bar
    let hdr = layout::diff_header_rect();
    surf.fill_rounded_rect(Rect::new(hdr.left + 1, hdr.top + 1, hdr.right - 1, hdr.bottom), 5, BG_PANEL_HDR);
    surf.fill_rect(Rect::new(hdr.left + 1, hdr.bottom - 1, hdr.right - 1, hdr.bottom), BORDER_DIM);

    if wb.selected_path.is_empty() {
        draw_text_clipped(
            surf,
            font,
            Weight::Bold,
            12,
            hdr.left + 12,
            hdr.top + 9,
            "No modified file selected",
            INK_MUTED,
            hdr,
        );
        draw_centered_text(
            surf,
            font,
            Weight::Regular,
            14,
            layout::diff_viewport_rect(),
            "Working tree is clean. Switch to Graph or Branches.",
            INK_DIM,
        );
        return;
    }

    // Pane badge (STAGED / UNSTAGED)
    let (pane_lbl, pane_bg, pane_fg) = match wb.selected_pane {
        FilePane::Staged => ("STAGED", EMERALD_PILL, EMERALD_TEXT),
        FilePane::Unstaged => ("UNSTAGED", AMBER_PILL, AMBER),
    };
    let badge_r = Rect::from_xywh(hdr.left + 10, hdr.top + 8, 74, 18);
    surf.fill_rounded_rect(badge_r, 4, pane_bg);
    draw_centered_text(surf, font, Weight::Bold, 12, badge_r, pane_lbl, pane_fg);

    // Stats pill measured cleanly to the left of Stage/Unstage File button
    let (old_t, new_t) = wb.selected_diff_texts();
    let st = crate::diff::diff_stats(old_t, new_t);
    let add_s = format!("+{}", st.added);
    let rem_s = format!("-{}", st.removed);
    let add_w = fonts::text_width(Weight::Bold, 12, &add_s);
    let rem_w = fonts::text_width(Weight::Bold, 12, &rem_s);
    let stats_left = layout::diff_stage_toggle_rect().left - 10 - (add_w + 8 + rem_w);

    // Selected file path truncated cleanly with ellipsis before stats
    let path_max_w = (stats_left - (hdr.left + 92) - 8).max(40);
    let disp_path = fit_text_ellipsis(Weight::Bold, 12, &wb.selected_path, path_max_w);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        hdr.left + 92,
        hdr.top + 9,
        &disp_path,
        INK_PRIMARY,
        Rect::new(hdr.left + 92, hdr.top, stats_left - 4, hdr.bottom),
    );

    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        stats_left,
        hdr.top + 9,
        &add_s,
        EMERALD,
        hdr,
    );
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        stats_left + add_w + 8,
        hdr.top + 9,
        &rem_s,
        ROSE,
        hdr,
    );

    // Stage/Unstage File button
    let r_st = layout::diff_stage_toggle_rect();
    let st_hov = hover == Some(HitTarget::DiffStageToggle);
    let (st_lbl, st_bg, st_bd, st_fg) = match wb.selected_pane {
        FilePane::Unstaged => (
            "Stage File",
            if st_hov { Color::rgb(22, 84, 66) } else { EMERALD_PILL },
            EMERALD,
            EMERALD_TEXT,
        ),
        FilePane::Staged => (
            "Unstage File",
            if st_hov { Color::rgb(88, 66, 24) } else { AMBER_PILL },
            AMBER,
            AMBER,
        ),
    };
    draw_pill_btn(surf, r_st, st_bg, st_bd);
    draw_centered_text(surf, font, Weight::Bold, 12, r_st, st_lbl, st_fg);

    // Split / Unified toggle button (explicit target view label)
    let r_vw = layout::diff_view_toggle_rect();
    let vw_hov = hover == Some(HitTarget::DiffViewToggle);
    draw_pill_btn(surf, r_vw, if vw_hov { BTN_HOVER } else { BTN_IDLE }, BORDER_DIM);
    let vw_lbl = match wb.diff_mode {
        DiffMode::Split => "To Unified",
        DiffMode::Unified => "To Split",
    };
    draw_centered_text(surf, font, Weight::Bold, 12, r_vw, vw_lbl, SKY);

    // Diff viewport content
    let hunks = diff_hunks(old_t, new_t, 3);
    if hunks.is_empty() {
        draw_centered_text(
            surf,
            font,
            Weight::Regular,
            14,
            layout::diff_viewport_rect(),
            "No line differences in this view.",
            INK_DIM,
        );
        return;
    }

    match wb.diff_mode {
        DiffMode::Split => {
            let rows = build_split_rows(&hunks);
            let mid_x = 284 + 260;
            // Subtle center divider line
            surf.fill_rect(Rect::new(mid_x, 108, mid_x + 1, 520), BORDER_SUBTLE);
            for vis in 0..layout::DIFF_VISIBLE_ROWS {
                let Some(row) = rows.get(wb.diff_scroll + vis) else {
                    break;
                };
                let r = layout::diff_row_rect(vis);
                match row {
                    SplitRow::HunkHeader { hunk_index, header } => {
                        draw_hunk_header_row(surf, font, r, vis, *hunk_index, header, wb.selected_pane, hover);
                    }
                    SplitRow::Pair { left, right } => {
                        let left_rect = Rect::new(r.left, r.top, mid_x, r.bottom);
                        let right_rect = Rect::new(mid_x + 1, r.top, r.right, r.bottom);
                        draw_split_cell(surf, font, left_rect, left.as_ref());
                        draw_split_cell(surf, font, right_rect, right.as_ref());
                    }
                }
            }
            draw_scrollbar(surf, layout::diff_viewport_rect(), wb.diff_scroll, layout::DIFF_VISIBLE_ROWS, rows.len());
        }
        DiffMode::Unified => {
            let rows = build_unified_rows(&hunks);
            for vis in 0..layout::DIFF_VISIBLE_ROWS {
                let Some(row) = rows.get(wb.diff_scroll + vis) else {
                    break;
                };
                let r = layout::diff_row_rect(vis);
                match row {
                    UnifiedRow::HunkHeader { hunk_index, header } => {
                        draw_hunk_header_row(surf, font, r, vis, *hunk_index, header, wb.selected_pane, hover);
                    }
                    UnifiedRow::Line(line) => {
                        let (bg, sign, fg) = match line.kind {
                            LineKind::Added => (EMERALD_BG, "+", EMERALD_TEXT),
                            LineKind::Removed => (ROSE_BG, "-", ROSE_TEXT),
                            LineKind::Context => (BG_CODE, " ", INK_SECONDARY),
                        };
                        surf.fill_rect(r, bg);
                        let old_no = line
                            .old_lineno
                            .map(|n| format!("{:>3}", n))
                            .unwrap_or_else(|| String::from("   "));
                        let new_no = line
                            .new_lineno
                            .map(|n| format!("{:>3}", n))
                            .unwrap_or_else(|| String::from("   "));
                        draw_text_clipped(surf, font, Weight::Regular, 12, r.left + 4, r.top + 2, &old_no, INK_DIM, r);
                        draw_text_clipped(surf, font, Weight::Regular, 12, r.left + 32, r.top + 2, &new_no, INK_DIM, r);
                        surf.fill_rect(Rect::new(r.left + 60, r.top, r.left + 61, r.bottom), BORDER_SUBTLE);
                        draw_text_clipped(surf, font, Weight::Bold, 12, r.left + 65, r.top + 2, sign, fg, r);
                        draw_text_clipped(
                            surf,
                            font,
                            Weight::Regular,
                            12,
                            r.left + 78,
                            r.top + 2,
                            &line.text,
                            fg,
                            Rect::new(r.left + 78, r.top, r.right - 8, r.bottom),
                        );
                    }
                }
            }
            draw_scrollbar(surf, layout::diff_viewport_rect(), wb.diff_scroll, layout::DIFF_VISIBLE_ROWS, rows.len());
        }
    }
}

fn draw_split_cell(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    cell: Option<&crate::diff::SideCell>,
) {
    let Some(c) = cell else {
        // Subtle empty alignment fill
        surf.fill_rect(rect, Color::rgb(14, 20, 33));
        return;
    };
    let (bg, sign, fg) = match c.kind {
        LineKind::Added => (EMERALD_BG, "+", EMERALD_TEXT),
        LineKind::Removed => (ROSE_BG, "-", ROSE_TEXT),
        LineKind::Context => (BG_CODE, " ", INK_SECONDARY),
    };
    surf.fill_rect(rect, bg);
    if let Some(ln) = c.lineno {
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            rect.left + 4,
            rect.top + 2,
            &format!("{:>2}", ln),
            INK_DIM,
            Rect::new(rect.left, rect.top, rect.left + 26, rect.bottom),
        );
    }
    surf.fill_rect(Rect::new(rect.left + 26, rect.top, rect.left + 27, rect.bottom), BORDER_SUBTLE);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        rect.left + 30,
        rect.top + 2,
        sign,
        fg,
        Rect::new(rect.left + 28, rect.top, rect.left + 40, rect.bottom),
    );
    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        rect.left + 40,
        rect.top + 2,
        &c.text,
        fg,
        Rect::new(rect.left + 40, rect.top, rect.right - 4, rect.bottom),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_hunk_header_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    vis_row: usize,
    hunk_index: usize,
    header: &str,
    pane: FilePane,
    hover: Option<HitTarget>,
) {
    surf.fill_rect(r, HUNK_BG);
    surf.fill_rect(Rect::new(r.left, r.top, r.right, r.top + 1), BORDER_DIM);
    let max_text_right = if pane == FilePane::Unstaged {
        layout::hunk_discard_btn_rect(vis_row).left - 10
    } else {
        layout::hunk_action_btn_rect(vis_row).left - 10
    };
    let max_w = (max_text_right - (r.left + 8)).max(24);
    let fitted_hdr = fit_text_ellipsis(Weight::Bold, 12, header, max_w);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        r.left + 8,
        r.top + 2,
        &fitted_hdr,
        HUNK_TEXT,
        Rect::new(r.left + 6, r.top, max_text_right, r.bottom),
    );

    if pane == FilePane::Unstaged {
        let d_btn = layout::hunk_discard_btn_rect(vis_row);
        let d_hov = hover == Some(HitTarget::HunkDiscard(hunk_index));
        surf.fill_rounded_rect(d_btn, 3, if d_hov { ROSE_PILL } else { Color::rgb(46, 24, 38) });
        surf.draw_rounded_outline(d_btn, 3, ROSE);
        draw_centered_text(surf, font, Weight::Bold, 12, d_btn, "Discard", ROSE_TEXT);
    }

    let a_btn = layout::hunk_action_btn_rect(vis_row);
    let a_hov = hover == Some(HitTarget::HunkAction(hunk_index));
    let (lbl, bg, bd, fg) = match pane {
        FilePane::Unstaged => (
            "+ Stage Hunk",
            if a_hov { Color::rgb(22, 88, 68) } else { EMERALD_PILL },
            EMERALD,
            EMERALD_TEXT,
        ),
        FilePane::Staged => (
            "- Unstage Hunk",
            if a_hov { Color::rgb(92, 70, 26) } else { AMBER_PILL },
            AMBER,
            AMBER,
        ),
    };
    surf.fill_rounded_rect(a_btn, 3, bg);
    surf.draw_rounded_outline(a_btn, 3, bd);
    draw_centered_text(surf, font, Weight::Bold, 12, a_btn, lbl, fg);
}

// ============================================================================
// Tab 2: Graph (Multi-Lane Visual Branch Graph + Commit Diff Inspector)
// ============================================================================

fn draw_graph_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let top = layout::graph_panel_rect();
    draw_panel_box(surf, top, 26);

    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        top.left + 12,
        top.top + 5,
        "COMMIT GRAPH",
        INK_PRIMARY,
        top,
    );

    // Filter pills
    let f_all = layout::graph_filter_all_rect();
    surf.fill_rounded_rect(
        f_all,
        4,
        if !wb.graph_filter_branch {
            ROW_SELECTED
        } else if hover == Some(HitTarget::GraphFilterAll) {
            BTN_HOVER
        } else {
            BTN_IDLE
        },
    );
    surf.draw_rounded_outline(f_all, 4, if !wb.graph_filter_branch { SKY } else { BORDER_DIM });
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        12,
        f_all,
        "All",
        if !wb.graph_filter_branch { INK_PRIMARY } else { INK_MUTED },
    );

    let f_br = layout::graph_filter_branch_rect();
    surf.fill_rounded_rect(
        f_br,
        4,
        if wb.graph_filter_branch {
            ROW_SELECTED
        } else if hover == Some(HitTarget::GraphFilterBranch) {
            BTN_HOVER
        } else {
            BTN_IDLE
        },
    );
    surf.draw_rounded_outline(f_br, 4, if wb.graph_filter_branch { SKY } else { BORDER_DIM });
    draw_centered_text(
        surf,
        font,
        Weight::Bold,
        12,
        f_br,
        "Active Branch",
        if wb.graph_filter_branch { INK_PRIMARY } else { INK_MUTED },
    );

    // Inline Commit Filter search box (Ctrl+F)
    draw_dark_input(
        surf,
        font,
        layout::graph_search_rect(),
        &wb.graph_search,
        "Filter commits (Ctrl+F)...",
        wb.focus == FocusField::GraphFilter,
    );
    if !wb.graph_search.is_empty() {
        draw_mini_btn(
            surf,
            font,
            layout::graph_search_clear_rect(),
            "Clear",
            hover == Some(HitTarget::GraphSearchClear),
            ROSE_TEXT,
        );
    }

    // Scroll buttons
    draw_mini_btn(surf, font, layout::graph_scroll_up_rect(), "^", hover == Some(HitTarget::GraphScrollUp), INK_SECONDARY);
    draw_mini_btn(surf, font, layout::graph_scroll_down_rect(), "v", hover == Some(HitTarget::GraphScrollDown), INK_SECONDARY);

    let rows = wb.compute_graph_rows();
    let commits = &wb.repo().commits;

    if rows.is_empty() {
        draw_centered_text(
            surf,
            font,
            Weight::Regular,
            12,
            Rect::new(top.left + 10, top.top + 40, top.right - 10, top.bottom - 10),
            "No commits match current filter — press Esc or Clear.",
            INK_MUTED,
        );
    }

    for vis in 0..layout::GRAPH_VISIBLE_ROWS {
        let Some(gr) = rows.get(wb.graph_scroll + vis) else {
            break;
        };
        let c = &commits[gr.commit_idx];
        let r = layout::graph_row_rect(vis);
        let selected = wb.selected_commit_idx == gr.commit_idx;
        let hovered = hover == Some(HitTarget::GraphRow(vis));

        if selected {
            surf.fill_rounded_rect(r, 4, ROW_SELECTED);
            surf.fill_rect(Rect::from_xywh(r.left, r.top + 3, 3, r.height() - 6), SKY);
        } else if hovered {
            surf.fill_rounded_rect(r, 4, ROW_HOVER);
        }

        // Draw multi-lane tracks & edges in left 82px
        let lane_x = |l: usize| r.left + 18 + (l.min(3) as i32) * 18;
        let cy = r.top + r.height() / 2;
        let node_x = lane_x(gr.lane);
        let node_color = LANE_COLORS[gr.lane % LANE_COLORS.len()];

        for &al in &gr.active_lanes {
            let lx = lane_x(al);
            let lc = LANE_COLORS[al % LANE_COLORS.len()];
            let top_y = if al == gr.lane && wb.graph_scroll + vis == 0 { cy } else { r.top };
            let bot_y = if al == gr.lane && c.parents.is_empty() { cy } else { r.bottom };
            surf.fill_rect(Rect::new(lx - 1, top_y, lx + 1, bot_y), lc);
        }
        for &pl in &gr.parent_lanes {
            if pl != gr.lane {
                let px = lane_x(pl);
                let pc = LANE_COLORS[pl % LANE_COLORS.len()];
                draw_thick_line(surf, node_x, cy, px, r.bottom, pc, r);
            }
        }
        if gr.is_head {
            surf.fill_circle(node_x, cy, 7, SKY, r);
            surf.fill_circle(node_x, cy, 5, BG_PANEL, r);
            surf.fill_circle(node_x, cy, 3, SKY, r);
        } else if gr.is_merge {
            surf.fill_circle(node_x, cy, 5, node_color, r);
            surf.fill_circle(node_x, cy, 2, BG_PANEL, r);
        } else {
            surf.fill_circle(node_x, cy, 4, node_color, r);
        }

        // Short SHA
        let mut pen_x = r.left + 88;
        draw_text_clipped(
            surf,
            font,
            Weight::Bold,
            12,
            pen_x,
            r.top + 4,
            short_sha(&c.sha),
            SKY,
            r,
        );
        pen_x += 62;

        // Ref badges (branch tips & tags)
        for (bname, blane) in &gr.branch_refs {
            let is_cur = *bname == wb.repo().current_branch && wb.repo().detached_head.is_none();
            let text = if is_cur {
                format!("HEAD->{}", bname)
            } else {
                bname.clone()
            };
            let w = (fonts::text_width(Weight::Bold, 12, &text) + 12).min(148);
            let pill = Rect::from_xywh(pen_x, r.top + 3, w, 18);
            let accent = LANE_COLORS[blane % LANE_COLORS.len()];
            let pill_bg = match blane % 4 {
                0 => SKY_BG,
                1 => VIOLET_PILL,
                2 => EMERALD_PILL,
                _ => AMBER_PILL,
            };
            surf.fill_rounded_rect(pill, 4, pill_bg);
            surf.draw_rounded_outline(pill, 4, accent);
            draw_centered_text(surf, font, Weight::Bold, 12, pill, &text, accent);
            pen_x += w + 5;
        }
        for tag in &gr.tag_refs {
            let w = (fonts::text_width(Weight::Bold, 12, tag) + 12).min(78);
            let pill = Rect::from_xywh(pen_x, r.top + 3, w, 18);
            surf.fill_rounded_rect(pill, 4, AMBER_PILL);
            surf.draw_rounded_outline(pill, 4, AMBER);
            draw_centered_text(surf, font, Weight::Bold, 12, pill, tag, AMBER);
            pen_x += w + 5;
        }

        // Subject (ellipsis-truncated before author column)
        let meta_left = r.right - 118;
        if pen_x < meta_left - 12 {
            let subj_w = (meta_left - 8 - pen_x).max(24);
            let subj = fit_text_ellipsis(
                if selected { Weight::Bold } else { Weight::Regular },
                12,
                &c.message,
                subj_w,
            );
            draw_text_clipped(
                surf,
                font,
                if selected { Weight::Bold } else { Weight::Regular },
                12,
                pen_x,
                r.top + 4,
                &subj,
                if selected { INK_PRIMARY } else { INK_SECONDARY },
                Rect::new(pen_x, r.top, meta_left - 6, r.bottom),
            );
        }

        // Author + time
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            meta_left,
            r.top + 4,
            &c.author,
            INK_MUTED,
            Rect::new(meta_left, r.top, r.right - 64, r.bottom),
        );
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            r.right - 62,
            r.top + 4,
            &c.time_label,
            INK_DIM,
            r,
        );
    }

    draw_scrollbar(
        surf,
        Rect::new(top.left + 2, top.top + 28, top.right - 2, top.bottom - 2),
        wb.graph_scroll,
        layout::GRAPH_VISIBLE_ROWS,
        rows.len(),
    );

    // Bottom commit detail & diff inspector
    draw_commit_detail_panel(surf, font, wb, hover);
}

fn draw_commit_detail_panel(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let panel = layout::commit_detail_panel_rect();
    draw_panel_box(surf, panel, 32);

    let Some(c) = wb.repo().commits.get(wb.selected_commit_idx) else {
        return;
    };

    // Header info (clean ellipsis before Copy SHA)
    let hdr_text = format!("{}  {}  ({} | {})", short_sha(&c.sha), c.message, c.author, c.time_label);
    let hdr_max_w = (layout::commit_copy_sha_rect().left - 10 - (panel.left + 12)).max(60);
    let hdr_fit = fit_text_ellipsis(Weight::Bold, 12, &hdr_text, hdr_max_w);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        panel.left + 12,
        panel.top + 8,
        &hdr_fit,
        INK_PRIMARY,
        Rect::new(panel.left + 10, panel.top, layout::commit_copy_sha_rect().left - 8, panel.top + 32),
    );

    // Action buttons
    draw_pill_btn(
        surf,
        layout::commit_copy_sha_rect(),
        if hover == Some(HitTarget::CommitCopySha) { BTN_HOVER } else { BTN_IDLE },
        BORDER_DIM,
    );
    draw_centered_text(surf, font, Weight::Bold, 12, layout::commit_copy_sha_rect(), "Copy SHA", INK_SECONDARY);

    draw_pill_btn(
        surf,
        layout::commit_cherry_rect(),
        if hover == Some(HitTarget::CommitCherryPick) { VIOLET_PILL } else { BTN_IDLE },
        VIOLET,
    );
    draw_centered_text(surf, font, Weight::Bold, 12, layout::commit_cherry_rect(), "Cherry-Pick", VIOLET);

    draw_pill_btn(
        surf,
        layout::commit_checkout_rect(),
        if hover == Some(HitTarget::CommitCheckout) { SKY_BG } else { BTN_IDLE },
        SKY,
    );
    draw_centered_text(surf, font, Weight::Bold, 12, layout::commit_checkout_rect(), "Checkout", SKY);

    // Left files list
    let fpane = layout::commit_files_pane_rect();
    surf.fill_rect(fpane, BG_PANEL);
    surf.fill_rect(Rect::new(fpane.right, fpane.top, fpane.right + 1, fpane.bottom), BORDER_DIM);

    for (vis, cf) in c.files.iter().take(layout::COMMIT_FILES_VISIBLE).enumerate() {
        let rr = layout::commit_file_row_rect(vis);
        let sel = wb.selected_commit_file == vis;
        let hov = hover == Some(HitTarget::CommitFileRow(vis));
        if sel {
            surf.fill_rounded_rect(rr, 4, ROW_SELECTED);
        } else if hov {
            surf.fill_rounded_rect(rr, 4, ROW_HOVER);
        }
        let (bbg, bfg) = badge_colors(cf.badge);
        let br = Rect::from_xywh(rr.left + 4, rr.top + 3, 16, 16);
        surf.fill_rounded_rect(br, 3, bbg);
        draw_centered_text(surf, font, Weight::Bold, 12, br, cf.badge.letter(), bfg);
        let cf_stats = cf.stats();
        let add_s = format!("+{}", cf_stats.added);
        let rem_s = format!("-{}", cf_stats.removed);
        let add_w = fonts::text_width(Weight::Regular, 12, &add_s);
        let rem_w = fonts::text_width(Weight::Regular, 12, &rem_s);
        let stats_left = rr.right - 6 - (add_w + 5 + rem_w);
        let name_max_w = (stats_left - (rr.left + 24) - 6).max(36);
        let cf_name = fit_text_ellipsis(
            if sel { Weight::Bold } else { Weight::Regular },
            12,
            &compact_path(&cf.path, 22),
            name_max_w,
        );
        draw_text_clipped(
            surf,
            font,
            if sel { Weight::Bold } else { Weight::Regular },
            12,
            rr.left + 24,
            rr.top + 3,
            &cf_name,
            if sel { INK_PRIMARY } else { INK_SECONDARY },
            Rect::new(rr.left + 24, rr.top, stats_left - 4, rr.bottom),
        );
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            stats_left,
            rr.top + 3,
            &add_s,
            EMERALD,
            rr,
        );
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            stats_left + add_w + 5,
            rr.top + 3,
            &rem_s,
            ROSE,
            rr,
        );
    }

    // Right commit diff viewer
    let dpane = layout::commit_diff_pane_rect();
    surf.fill_rect(dpane, BG_CODE);
    let Some(cf) = c.files.get(wb.selected_commit_file).or_else(|| c.files.first()) else {
        draw_centered_text(surf, font, Weight::Regular, 12, dpane, "No file changes in commit", INK_DIM);
        return;
    };
    let hunks = diff_hunks(&cf.old_text, &cf.new_text, 2);
    let rows = build_unified_rows(&hunks);
    for vis in 0..layout::COMMIT_DIFF_VISIBLE {
        let Some(row) = rows.get(wb.commit_diff_scroll + vis) else {
            break;
        };
        let rr = Rect::from_xywh(dpane.left + 2, dpane.top + 4 + (vis as i32) * 19, dpane.width() - 4, 19);
        match row {
            UnifiedRow::HunkHeader { header, .. } => {
                surf.fill_rect(rr, HUNK_BG);
                draw_text_clipped(surf, font, Weight::Bold, 12, rr.left + 6, rr.top + 1, header, HUNK_TEXT, rr);
            }
            UnifiedRow::Line(line) => {
                let (bg, sign, fg) = match line.kind {
                    LineKind::Added => (EMERALD_BG, "+", EMERALD_TEXT),
                    LineKind::Removed => (ROSE_BG, "-", ROSE_TEXT),
                    LineKind::Context => (BG_CODE, " ", INK_SECONDARY),
                };
                surf.fill_rect(rr, bg);
                draw_text_clipped(surf, font, Weight::Bold, 12, rr.left + 8, rr.top + 1, sign, fg, rr);
                draw_text_clipped(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    rr.left + 22,
                    rr.top + 1,
                    &line.text,
                    fg,
                    Rect::new(rr.left + 22, rr.top, rr.right - 10, rr.bottom),
                );
            }
        }
    }
    draw_scrollbar(surf, dpane, wb.commit_diff_scroll, layout::COMMIT_DIFF_VISIBLE, rows.len());
}

// ============================================================================
// Tab 3: Branches, Stashes & /home Workspace Manager
// ============================================================================

fn draw_branches_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    wb: &Workbench,
    hover: Option<HitTarget>,
) {
    let repo = wb.repo();

    // Branches panel
    let bp = layout::branches_panel_rect();
    draw_panel_box(surf, bp, 24);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        bp.left + 12,
        bp.top + 4,
        &format!("LOCAL BRANCHES ({})", repo.branches.len()),
        SKY,
        bp,
    );

    draw_dark_input(
        surf,
        font,
        layout::branch_input_rect(),
        &wb.new_branch_input,
        "New branch (e.g. feat/nvme)...",
        wb.focus == FocusField::NewBranch,
    );
    let r_cr = layout::branch_create_rect();
    surf.fill_rounded_vgrad(
        r_cr,
        5,
        if hover == Some(HitTarget::BranchCreate) { BTN_PRIMARY_HOVER } else { BTN_PRIMARY_TOP },
        BTN_PRIMARY_BOT,
    );
    surf.draw_rounded_outline(r_cr, 5, SKY);
    draw_centered_text(surf, font, Weight::Bold, 12, r_cr, "+ Branch", INK_PRIMARY);

    for (vis, b) in repo.branches.iter().take(layout::BRANCH_VISIBLE_ROWS).enumerate() {
        let rr = layout::branch_row_rect(vis);
        let is_cur = b.name == repo.current_branch && repo.detached_head.is_none();
        let is_sel = wb.selected_branch_idx == vis;
        let is_hov = hover == Some(HitTarget::BranchRow(vis));
        let row_bg = if is_cur || is_sel {
            ROW_SELECTED
        } else if is_hov {
            ROW_HOVER
        } else {
            BG_CODE
        };
        let row_bd = if is_cur {
            SKY
        } else if is_sel {
            BORDER_ACCENT
        } else {
            BORDER_SUBTLE
        };
        surf.fill_rounded_rect(rr, 5, row_bg);
        surf.draw_rounded_outline(rr, 5, row_bd);
        if is_sel {
            surf.fill_rect(Rect::from_xywh(rr.left, rr.top + 4, 3, rr.height() - 8), SKY);
        }

        let dot_c = LANE_COLORS[b.color_lane % LANE_COLORS.len()];
        surf.fill_circle(rr.left + 12, rr.top + 15, 4, dot_c, rr);
        let b_lbl = if is_cur {
            format!("* {}", b.name)
        } else {
            b.name.clone()
        };
        let b_fit = fit_text_ellipsis(Weight::Bold, 12, &b_lbl, 158);
        draw_text_clipped(
            surf,
            font,
            Weight::Bold,
            12,
            rr.left + 22,
            rr.top + 7,
            &b_fit,
            if is_cur || is_sel { INK_PRIMARY } else { INK_SECONDARY },
            Rect::new(rr.left + 22, rr.top, rr.left + 184, rr.bottom),
        );
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            rr.left + 186,
            rr.top + 7,
            short_sha(&b.tip_sha),
            INK_DIM,
            rr,
        );

        let r_co = layout::branch_checkout_rect(vis);
        draw_pill_btn(
            surf,
            r_co,
            if is_cur {
                EMERALD_PILL
            } else if hover == Some(HitTarget::BranchCheckout(vis)) {
                BTN_HOVER
            } else {
                BTN_IDLE
            },
            if is_cur { EMERALD } else { BORDER_DIM },
        );
        draw_centered_text(
            surf,
            font,
            Weight::Bold,
            12,
            r_co,
            if is_cur { "Active" } else { "Checkout" },
            if is_cur { EMERALD_TEXT } else { INK_PRIMARY },
        );

        let r_mg = layout::branch_merge_rect(vis);
        draw_pill_btn(
            surf,
            r_mg,
            if !is_cur && hover == Some(HitTarget::BranchMerge(vis)) {
                VIOLET_PILL
            } else {
                BTN_IDLE
            },
            if is_cur { BORDER_SUBTLE } else { VIOLET },
        );
        draw_centered_text(
            surf,
            font,
            Weight::Bold,
            12,
            r_mg,
            "Merge",
            if is_cur { INK_DIM } else { VIOLET },
        );
    }

    // Stashes panel
    let sp = layout::stashes_panel_rect();
    draw_panel_box(surf, sp, 24);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        sp.left + 12,
        sp.top + 4,
        &format!("STASH STACK ({})", repo.stashes.len()),
        AMBER,
        sp,
    );
    draw_mini_btn(
        surf,
        font,
        layout::stash_create_rect(),
        "+ Stash WIP",
        hover == Some(HitTarget::StashCreate),
        AMBER,
    );

    if repo.stashes.is_empty() {
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            sp.left + 14,
            sp.top + 52,
            "No stashed snapshots. Click '+ Stash WIP' to tuck local edits.",
            INK_DIM,
            sp,
        );
    } else {
        for (vis, st) in repo.stashes.iter().take(layout::STASH_VISIBLE_ROWS).enumerate() {
            let rr = layout::stash_row_rect(vis);
            surf.fill_rounded_rect(rr, 5, BG_CODE);
            surf.draw_rounded_outline(rr, 5, BORDER_SUBTLE);
            let raw_lbl = format!("stash@{{{}}} {}", vis, st.label);
            let max_st_w = (layout::stash_pop_rect(vis).left - 10 - (rr.left + 10)).max(40);
            let fitted_st = fit_text_ellipsis(Weight::Bold, 12, &raw_lbl, max_st_w);
            draw_text_clipped(
                surf,
                font,
                Weight::Bold,
                12,
                rr.left + 10,
                rr.top + 7,
                &fitted_st,
                INK_SECONDARY,
                Rect::new(rr.left + 8, rr.top, layout::stash_pop_rect(vis).left - 6, rr.bottom),
            );

            let r_pop = layout::stash_pop_rect(vis);
            draw_pill_btn(
                surf,
                r_pop,
                if hover == Some(HitTarget::StashPop(vis)) { EMERALD_PILL } else { BTN_IDLE },
                EMERALD,
            );
            draw_centered_text(surf, font, Weight::Bold, 12, r_pop, "Pop", EMERALD_TEXT);

            let r_drop = layout::stash_drop_rect(vis);
            draw_pill_btn(
                surf,
                r_drop,
                if hover == Some(HitTarget::StashDrop(vis)) { ROSE_PILL } else { BTN_IDLE },
                ROSE,
            );
            draw_centered_text(surf, font, Weight::Bold, 12, r_drop, "Drop", ROSE_TEXT);
        }
    }

    // Right column: Repositories & /home Workspace
    let wp = layout::workspace_panel_rect();
    draw_panel_box(surf, wp, 24);
    draw_text_clipped(
        surf,
        font,
        Weight::Bold,
        12,
        wp.left + 12,
        wp.top + 4,
        "REPOSITORIES & /HOME WORKSPACE",
        INK_PRIMARY,
        wp,
    );

    for (idx, r) in wb.repos.iter().take(3).enumerate() {
        let card = layout::repo_card_rect(idx);
        let active_r = idx == wb.active_repo;
        let hov = hover == Some(HitTarget::RepoCard(idx));
        surf.fill_rounded_rect(
            card,
            6,
            if active_r {
                ROW_SELECTED
            } else if hov {
                ROW_HOVER
            } else {
                BG_CODE
            },
        );
        surf.draw_rounded_outline(card, 6, if active_r { SKY } else { BORDER_DIM });
        surf.fill_circle(card.left + 16, card.top + 20, 5, if active_r { SKY } else { INK_DIM }, card);
        draw_text_clipped(
            surf,
            font,
            Weight::Bold,
            14,
            card.left + 28,
            card.top + 11,
            &r.name,
            INK_PRIMARY,
            card,
        );
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            card.left + 28,
            card.top + 33,
            &format!(
                "{} | {} | {} commits",
                r.root_path,
                r.current_branch,
                r.commits.len()
            ),
            INK_MUTED,
            card,
        );
    }

    // Action buttons
    let r_scan = layout::scan_home_rect();
    draw_pill_btn(
        surf,
        r_scan,
        if hover == Some(HitTarget::ScanHome) { SKY_BG } else { BTN_IDLE },
        SKY,
    );
    draw_centered_text(surf, font, Weight::Bold, 12, r_scan, "Scan /home", SKY);

    let r_save = layout::save_state_rect();
    draw_pill_btn(
        surf,
        r_save,
        if hover == Some(HitTarget::SaveState) { EMERALD_PILL } else { BTN_IDLE },
        EMERALD,
    );
    draw_centered_text(surf, font, Weight::Bold, 12, r_save, "Save State", EMERALD_TEXT);

    let r_rst = layout::reset_demo_rect();
    draw_pill_btn(
        surf,
        r_rst,
        if hover == Some(HitTarget::ResetDemo) { ROSE_PILL } else { BTN_IDLE },
        ROSE,
    );
    draw_centered_text(surf, font, Weight::Bold, 12, r_rst, "Reset Demo", ROSE_TEXT);

    // Telemetry box
    let tb = layout::telemetry_box_rect();
    surf.fill_rounded_rect(tb, 6, BG_CODE);
    surf.draw_rounded_outline(tb, 6, BORDER_SUBTLE);
    let lines = [
        format!("HEAD Commit : {}", short_sha(&wb.head_sha())),
        format!("Active Repo : {} ({})", repo.name, repo.current_branch),
        format!(
            "Working Tree: {} staged, {} unstaged, {} stashes",
            wb.staged_indices().len(),
            wb.unstaged_indices().len(),
            repo.stashes.len()
        ),
        String::from("Persistence : /home/.appdata/gitdesk/state.gds"),
        format!("/home Scan  : {} entries discovered", wb.home_entries.len()),
    ];
    for (i, line) in lines.iter().enumerate() {
        draw_text_clipped(
            surf,
            font,
            if i == 0 { Weight::Bold } else { Weight::Regular },
            12,
            tb.left + 12,
            tb.top + 10 + (i as i32) * 20,
            line,
            if i == 0 { SKY } else { INK_SECONDARY },
            tb,
        );
    }
    for (i, ent) in wb.home_entries.iter().take(3).enumerate() {
        let ey = tb.top + 114 + (i as i32) * 18;
        surf.fill_circle(tb.left + 16, ey + 8, 2, SKY, tb);
        draw_text_clipped(
            surf,
            font,
            Weight::Regular,
            12,
            tb.left + 24,
            ey,
            ent,
            INK_MUTED,
            tb,
        );
    }
}

// ============================================================================
// Status Bar & Drawing Helpers
// ============================================================================

fn draw_statusbar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, wb: &Workbench) {
    let sb = layout::statusbar_rect();
    surf.fill_rect(sb, BG_STATUSBAR);
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), BORDER_DIM);

    let dot_color = if wb.focus != FocusField::None { SKY } else { EMERALD };
    surf.fill_circle(sb.left + 12, sb.top + 14, 3, dot_color, sb);

    let hints = if wb.focus != FocusField::None {
        "Enter Submit | Tab Unfocus | Esc Cancel | Ctrl+S Save"
    } else {
        match wb.tab {
            Tab::Changes => "1-3 Tabs | Tab Input | Space Stage | v Diff | Ctrl+F Search",
            Tab::Graph => "1-3 Tabs | Ctrl+F Filter | j/k Nav | Esc Clear | Ctrl+S Save",
            Tab::Branches => "1-3 Tabs | n New | j/k Select | Enter Checkout | Ctrl+S Save",
        }
    };
    let hints_w = fonts::text_width(Weight::Regular, 12, hints);
    let hints_x = (sb.right - hints_w - 10).max(sb.left + 260);
    let msg_max_w = (hints_x - (sb.left + 22) - 12).max(80);
    let fitted_msg = fit_text_ellipsis(Weight::Regular, 12, &wb.status_msg, msg_max_w);

    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        sb.left + 22,
        sb.top + 6,
        &fitted_msg,
        INK_SECONDARY,
        Rect::new(sb.left + 20, sb.top, hints_x - 8, sb.bottom),
    );

    draw_text_clipped(
        surf,
        font,
        Weight::Regular,
        12,
        hints_x,
        sb.top + 6,
        hints,
        INK_DIM,
        sb,
    );
}

fn draw_panel_box(surf: &mut SurfaceMut<'_>, panel: Rect, header_h: i32) {
    surf.fill_rounded_rect(panel, 6, BG_PANEL);
    surf.fill_rounded_rect(
        Rect::new(panel.left + 1, panel.top + 1, panel.right - 1, panel.top + header_h),
        5,
        BG_PANEL_HDR,
    );
    surf.fill_rect(
        Rect::new(panel.left + 1, panel.top + header_h - 1, panel.right - 1, panel.top + header_h),
        BORDER_SUBTLE,
    );
    surf.draw_rounded_outline(panel, 6, BORDER_DIM);
}

fn draw_pill_btn(surf: &mut SurfaceMut<'_>, rect: Rect, bg: Color, border: Color) {
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
}

fn draw_mini_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    hovered: bool,
    ink: Color,
) {
    surf.fill_rounded_rect(rect, 4, if hovered { BTN_HOVER } else { BTN_IDLE });
    surf.draw_rounded_outline(rect, 4, if hovered { SKY } else { BORDER_DIM });
    draw_centered_text(surf, font, Weight::Bold, 12, rect, label, ink);
}

fn draw_dark_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
) {
    let bg = if focused { Color::rgb(13, 23, 40) } else { BG_INPUT };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, if focused { SKY } else { BORDER_DIM });
    if focused && rect.width() > 6 && rect.height() > 6 {
        let inner_ring = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 3, Color::rgb(42, 128, 178));
    }
    let inner = Rect::new(rect.left + 7, rect.top + 1, rect.right - 7, rect.bottom - 1);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    let caret_pad = if rect.height() <= 22 { 3 } else { 6 };
    if text.is_empty() {
        if focused {
            surf.fill_rect(
                Rect::from_xywh(inner.left, rect.top + caret_pad, 2, (rect.height() - caret_pad * 2).max(8)),
                SKY,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                inner.left + 5,
                ty,
                placeholder,
                INK_DIM,
                inner,
            );
        } else {
            fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, placeholder, INK_DIM, inner);
        }
    } else {
        // Horizontally scroll tail into view when text exceeds input box width
        let avail_w = (inner.width() - 4).max(16);
        let visible = tail_text_fitting(Weight::Regular, 12, text, avail_w);
        fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, ty, visible, INK_PRIMARY, inner);
        if focused {
            let tw = fonts::text_width(Weight::Regular, 12, visible);
            let cx = (inner.left + tw + 1).min(inner.right - 2);
            surf.fill_rect(
                Rect::from_xywh(cx, rect.top + caret_pad, 2, (rect.height() - caret_pad * 2).max(8)),
                SKY,
            );
        }
    }
}

fn tail_text_fitting(weight: Weight, px: u16, text: &str, max_w: i32) -> &str {
    if fonts::text_width(weight, px, text) <= max_w {
        return text;
    }
    for (idx, _) in text.char_indices() {
        let slice = &text[idx..];
        if fonts::text_width(weight, px, slice) <= max_w {
            return slice;
        }
    }
    ""
}

fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell_w = fonts::text_width(weight, px, "...");
    if ell_w >= max_w {
        return String::from("...");
    }
    let budget = max_w - ell_w;
    let mut best_end = 0usize;
    for (idx, ch) in text.char_indices() {
        let end = idx + ch.len_utf8();
        if fonts::text_width(weight, px, &text[..end]) <= budget {
            best_end = end;
        } else {
            break;
        }
    }
    format!("{}...", &text[..best_end])
}

fn draw_scrollbar(
    surf: &mut SurfaceMut<'_>,
    viewport: Rect,
    scroll: usize,
    visible: usize,
    total: usize,
) {
    if total <= visible || viewport.height() <= 16 {
        return;
    }
    let track = Rect::new(viewport.right - 6, viewport.top + 4, viewport.right - 2, viewport.bottom - 4);
    surf.fill_rounded_rect(track, 2, Color::rgb(18, 26, 42));
    let track_h = track.height();
    let thumb_h = ((track_h * visible as i32) / total as i32).max(20).min(track_h);
    let max_scroll = (total - visible).max(1) as i32;
    let thumb_y = track.top + ((track_h - thumb_h) * (scroll as i32).min(max_scroll)) / max_scroll;
    surf.fill_rounded_rect(Rect::from_xywh(track.left, thumb_y, track.width(), thumb_h), 2, BORDER_DIM);
}

fn draw_branch_glyph(surf: &mut SurfaceMut<'_>, x: i32, y: i32, color: Color) {
    surf.fill_rect(Rect::from_xywh(x, y, 2, 10), color);
    surf.fill_rect(Rect::from_xywh(x + 5, y + 1, 2, 5), color);
    surf.fill_rect(Rect::from_xywh(x + 1, y + 5, 5, 2), color);
    surf.put_rgb(x + 1, y - 1, color);
    surf.put_rgb(x + 6, y, color);
}

fn draw_thick_line(
    surf: &mut SurfaceMut<'_>,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let x = x0 + ((x1 - x0) * i) / steps;
        let y = y0 + ((y1 - y0) * i) / steps;
        if clip.contains_point(x, y) {
            surf.put_rgb(x, y, color);
            if clip.contains_point(x + 1, y) {
                surf.put_rgb(x + 1, y, color);
            }
        }
    }
}

fn badge_colors(badge: StatusBadge) -> (Color, Color) {
    match badge {
        StatusBadge::Modified => (AMBER_PILL, AMBER),
        StatusBadge::Added => (EMERALD_PILL, EMERALD_TEXT),
        StatusBadge::Deleted => (ROSE_PILL, ROSE_TEXT),
        StatusBadge::Untracked => (SKY_BG, SKY),
    }
}

fn compact_path(path: &str, max_chars: usize) -> String {
    if path.len() <= max_chars {
        return String::from(path);
    }
    if let Some((_, file)) = path.rsplit_once('/') {
        if file.len() + 3 <= max_chars {
            return format!("../{}", file);
        }
    }
    let start = path.len().saturating_sub(max_chars.saturating_sub(2));
    // Ensure UTF-8 char boundary safety
    let mut safe_start = start;
    while safe_start < path.len() && !path.is_char_boundary(safe_start) {
        safe_start += 1;
    }
    format!("..{}", &path[safe_start..])
}

#[allow(clippy::too_many_arguments)]
fn draw_text_clipped(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    x: i32,
    cell_top: i32,
    text: &str,
    ink: Color,
    clip: Rect,
) {
    fonts::draw_text(surf, font, weight, px, x, cell_top, text, ink, clip);
}

fn draw_centered_text(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    ink: Color,
) {
    let tw = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - tw) / 2).max(2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, px, x, y, text, ink, rect);
}
