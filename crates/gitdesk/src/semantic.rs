//! OS-Native Semantic UI tree builder & direct `OP_SEMANTIC_ACT` dispatcher for GitDesk.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::diff::{
    build_split_rows, build_unified_rows, diff_hunks, diff_stats, LineKind, SplitRow, UnifiedRow,
};
use crate::engine::{DiffMode, FilePane, FocusField, StatusBadge, Tab, Workbench};
use crate::layout::{self, HitTarget};
use crate::sha1::short_sha;

/// Stable, globally unique non-zero semantic node IDs across all GitDesk views.
/// Keeping ID ranges disjoint per tab guarantees a stale node ID from an inactive
/// tab returns `SemanticOutcome::NotFound` rather than firing an unintended control.
pub mod node_id {
    // 10..29: Global toolbar controls & tabs (always active)
    pub const REPO_CYCLE: u32 = 10;
    pub const BRANCH_BADGE: u32 = 11;
    pub const TAB_CHANGES: u32 = 12;
    pub const TAB_GRAPH: u32 = 13;
    pub const TAB_BRANCHES: u32 = 14;
    pub const DIFF_MODE_TOGGLE: u32 = 15;
    pub const QUICK_STASH: u32 = 16;

    // 30..59: Tab::Changes buttons, checkbox & visible hunk actions
    pub const UNSTAGE_ALL: u32 = 30;
    pub const STAGE_ALL: u32 = 31;
    pub const PREFIX_FEAT: u32 = 32;
    pub const PREFIX_FIX: u32 = 33;
    pub const PREFIX_REFAC: u32 = 34;
    pub const AMEND_TOGGLE: u32 = 35;
    pub const COMMIT_SUBMIT: u32 = 36;
    pub const DISCARD_SELECTED: u32 = 37;
    pub const DIFF_STAGE_TOGGLE: u32 = 38;
    pub const DIFF_VIEW_TOGGLE: u32 = 39;
    pub const HUNK_ACTION_BASE: u32 = 40; // 40..47 (hunk_index 0..8)
    pub const HUNK_DISCARD_BASE: u32 = 48; // 48..55 (hunk_index 0..8)

    // 60..69: Textboxes / editable inputs
    pub const COMMIT_INPUT: u32 = 60; // Tab::Changes
    pub const GRAPH_SEARCH: u32 = 61; // Tab::Graph
    pub const BRANCH_INPUT: u32 = 62; // Tab::Branches

    // 70..79: Tab::Graph action buttons
    pub const GRAPH_FILTER_ALL: u32 = 70;
    pub const GRAPH_FILTER_BRANCH: u32 = 71;
    pub const GRAPH_SCROLL_UP: u32 = 72;
    pub const GRAPH_SCROLL_DOWN: u32 = 73;
    pub const COMMIT_COPY_SHA: u32 = 74;
    pub const COMMIT_CHERRY_PICK: u32 = 75;
    pub const COMMIT_CHECKOUT: u32 = 76;
    pub const GRAPH_SEARCH_CLEAR: u32 = 77;

    // 80..99: Tab::Changes visible file lists & quick stage/unstage buttons
    pub const STAGED_ROW_BASE: u32 = 80; // 80..83
    pub const STAGED_QUICK_BASE: u32 = 84; // 84..87
    pub const UNSTAGED_ROW_BASE: u32 = 90; // 90..94
    pub const UNSTAGED_QUICK_BASE: u32 = 95; // 95..99

    // 100..119: Tab::Graph visible commits & selected commit files
    pub const GRAPH_ROW_BASE: u32 = 100; // 100..107
    pub const COMMIT_FILE_BASE: u32 = 110; // 110..116

    // 120..159: Tab::Branches controls, branch rows, stashes & repo cards
    pub const BRANCH_CREATE: u32 = 120;
    pub const STASH_CREATE: u32 = 121;
    pub const SCAN_HOME: u32 = 122;
    pub const SAVE_STATE: u32 = 123;
    pub const RESET_DEMO: u32 = 124;
    pub const BRANCH_ROW_BASE: u32 = 125; // 125..130
    pub const BRANCH_CHECKOUT_BASE: u32 = 131; // 131..136
    pub const BRANCH_MERGE_BASE: u32 = 137; // 137..142
    pub const STASH_POP_BASE: u32 = 143; // 143..146
    pub const STASH_DROP_BASE: u32 = 147; // 147..150
    pub const REPO_CARD_BASE: u32 = 151; // 151..153

    // 160..179: Readable outputs, diff previews, telemetry & status bar
    pub const STAGED_SUMMARY: u32 = 160;
    pub const DIFF_HEADER_INFO: u32 = 161;
    pub const DIFF_PREVIEW: u32 = 162;
    pub const COMMIT_DETAIL_INFO: u32 = 163;
    pub const COMMIT_DIFF_PREVIEW: u32 = 164;
    pub const WORKSPACE_TELEMETRY: u32 = 165;
    pub const STATUS_BAR: u32 = 166;
}

/// Side effects returned by `handle_semantic_act` so the bare-metal event loop
/// can perform syscalls (clipboard, `/home` scan, persistence) outside pure engine logic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticActEffects {
    pub outcome: SemanticOutcome,
    pub scan_home: bool,
    pub save_now: bool,
    pub copied_sha: Option<String>,
}

impl SemanticActEffects {
    const fn ok() -> Self {
        Self {
            outcome: SemanticOutcome::Ok,
            scan_home: false,
            save_now: false,
            copied_sha: None,
        }
    }

    const fn unsupported() -> Self {
        Self {
            outcome: SemanticOutcome::Unsupported,
            scan_home: false,
            save_now: false,
            copied_sha: None,
        }
    }

    const fn not_found() -> Self {
        Self {
            outcome: SemanticOutcome::NotFound,
            scan_home: false,
            save_now: false,
            copied_sha: None,
        }
    }
}

/// Build the deterministic window-local `SemanticTree` matching the exact layout painted by `ui.rs`.
pub fn build_semantic_tree(wb: &Workbench) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let repo = wb.repo();
    let dirty_n = wb.total_dirty_count();

    // ---- Global Toolbar (always visible) ----
    tree.button(
        node_id::REPO_CYCLE,
        layout::repo_btn_rect(),
        &format!("Repository: {} (Switch)", repo.name),
        wb.repos.len() > 1,
        false,
    );

    let br_label = if repo.detached_head.is_some() {
        format!("@{}", short_sha(&wb.head_sha()))
    } else {
        repo.current_branch.clone()
    };
    tree.button(
        node_id::BRANCH_BADGE,
        layout::branch_badge_rect(),
        &format!("Current Branch: {}", br_label),
        true,
        wb.tab == Tab::Branches,
    );

    tree.tab(
        node_id::TAB_CHANGES,
        layout::tab_changes_rect(),
        &format!("Changes ({})", dirty_n),
        wb.tab == Tab::Changes,
        false,
    );
    tree.tab(
        node_id::TAB_GRAPH,
        layout::tab_graph_rect(),
        &format!("Graph ({})", repo.commits.len()),
        wb.tab == Tab::Graph,
        false,
    );
    tree.tab(
        node_id::TAB_BRANCHES,
        layout::tab_branches_rect(),
        &format!("Branches ({})", repo.branches.len()),
        wb.tab == Tab::Branches,
        false,
    );

    let diff_mode_lbl = match wb.diff_mode {
        DiffMode::Split => "Diff Mode: Split",
        DiffMode::Unified => "Diff Mode: Unified",
    };
    tree.button(
        node_id::DIFF_MODE_TOGGLE,
        layout::diff_mode_btn_rect(),
        diff_mode_lbl,
        true,
        wb.diff_mode == DiffMode::Split,
    );

    let stash_lbl = if dirty_n > 0 {
        "Quick Stash Changes"
    } else if !repo.stashes.is_empty() {
        "Quick Pop Stash"
    } else {
        "Quick Stash (Clean)"
    };
    tree.button(
        node_id::QUICK_STASH,
        layout::quick_stash_btn_rect(),
        stash_lbl,
        dirty_n > 0 || !repo.stashes.is_empty(),
        false,
    );

    match wb.tab {
        Tab::Changes => build_changes_nodes(wb, &mut tree),
        Tab::Graph => build_graph_nodes(wb, &mut tree),
        Tab::Branches => build_branches_nodes(wb, &mut tree),
    }

    // ---- Global Status Bar Readout (always visible) ----
    tree.label_val(
        node_id::STATUS_BAR,
        layout::statusbar_rect(),
        "Status",
        &wb.status_msg,
    );

    tree
}

fn build_changes_nodes(wb: &Workbench, tree: &mut SemanticTree) {
    let staged = wb.staged_indices();
    let unstaged = wb.unstaged_indices();

    tree.button(
        node_id::UNSTAGE_ALL,
        layout::unstage_all_btn_rect(),
        "Unstage All",
        !staged.is_empty(),
        false,
    );

    for vis in 0..layout::STAGED_VISIBLE_ROWS {
        let Some(&fi) = staged.get(wb.staged_scroll + vis) else {
            break;
        };
        let f = &wb.repo().files[fi];
        let row = layout::staged_row_rect(vis);
        let qbtn = layout::staged_quick_btn_rect(vis);
        let item_rect = Rect::new(row.left, row.top, qbtn.left - 2, row.bottom);
        let badge = f.staged_badge().unwrap_or(StatusBadge::Modified);
        let st = f.staged_stats();
        let selected = wb.selected_pane == FilePane::Staged && wb.selected_path == f.path;
        tree.list_item(
            node_id::STAGED_ROW_BASE + vis as u32,
            item_rect,
            &format!("Staged: {}", f.path),
            &format!("{} +{} -{}", badge.letter(), st.added, st.removed),
            selected,
        );
        tree.button(
            node_id::STAGED_QUICK_BASE + vis as u32,
            qbtn,
            &format!("Unstage {}", f.path),
            true,
            false,
        );
    }

    tree.button(
        node_id::STAGE_ALL,
        layout::stage_all_btn_rect(),
        "Stage All",
        !unstaged.is_empty(),
        false,
    );

    for vis in 0..layout::UNSTAGED_VISIBLE_ROWS {
        let Some(&fi) = unstaged.get(wb.unstaged_scroll + vis) else {
            break;
        };
        let f = &wb.repo().files[fi];
        let row = layout::unstaged_row_rect(vis);
        let qbtn = layout::unstaged_quick_btn_rect(vis);
        let item_rect = Rect::new(row.left, row.top, qbtn.left - 2, row.bottom);
        let badge = f.unstaged_badge().unwrap_or(StatusBadge::Modified);
        let st = f.unstaged_stats();
        let selected = wb.selected_pane == FilePane::Unstaged && wb.selected_path == f.path;
        tree.list_item(
            node_id::UNSTAGED_ROW_BASE + vis as u32,
            item_rect,
            &format!("Unstaged: {}", f.path),
            &format!("{} +{} -{}", badge.letter(), st.added, st.removed),
            selected,
        );
        tree.button(
            node_id::UNSTAGED_QUICK_BASE + vis as u32,
            qbtn,
            &format!("Stage {}", f.path),
            true,
            false,
        );
    }

    // Commit composer controls
    tree.button(
        node_id::PREFIX_FEAT,
        layout::commit_prefix_rect(0),
        "Prefix feat:",
        true,
        false,
    );
    tree.button(
        node_id::PREFIX_FIX,
        layout::commit_prefix_rect(1),
        "Prefix fix:",
        true,
        false,
    );
    tree.button(
        node_id::PREFIX_REFAC,
        layout::commit_prefix_rect(2),
        "Prefix refactor:",
        true,
        false,
    );
    tree.checkbox(
        node_id::AMEND_TOGGLE,
        layout::amend_btn_rect(),
        "Amend HEAD",
        wb.amend_mode,
        true,
    );
    tree.textbox(
        node_id::COMMIT_INPUT,
        layout::commit_input_rect(),
        "Commit Message",
        &wb.commit_msg,
        wb.focus == FocusField::CommitMessage,
    );

    let (staged_n, stats) = wb.staged_totals();
    let summary_rect = Rect::from_xywh(14, 460, 254, 20);
    let summary_val = format!(
        "{} staged (+{} -{}) on {}",
        staged_n,
        stats.added,
        stats.removed,
        wb.repo().current_branch
    );
    tree.label_val(
        node_id::STAGED_SUMMARY,
        summary_rect,
        "Staged Summary",
        &summary_val,
    );

    let can_commit = (staged_n > 0 || wb.amend_mode) && !wb.commit_msg.trim().is_empty();
    tree.button(
        node_id::COMMIT_SUBMIT,
        layout::commit_submit_rect(),
        if wb.amend_mode {
            "Amend HEAD Commit"
        } else {
            "Commit Staged"
        },
        can_commit,
        false,
    );
    tree.button(
        node_id::DISCARD_SELECTED,
        layout::discard_btn_rect(),
        if wb.selected_pane == FilePane::Staged {
            "Unstage Selected File"
        } else {
            "Discard Selected File"
        },
        !wb.selected_path.is_empty(),
        false,
    );

    // Right diff pane
    let hdr = layout::diff_header_rect();
    if wb.selected_path.is_empty() {
        tree.label_val(
            node_id::DIFF_HEADER_INFO,
            Rect::new(hdr.left + 8, hdr.top + 4, hdr.right - 8, hdr.bottom - 4),
            "Active Diff File",
            "Working tree clean",
        );
        tree.panel(
            node_id::DIFF_PREVIEW,
            layout::diff_viewport_rect(),
            "Diff Preview",
            "No modified files in working tree",
        );
        return;
    }

    let (old_t, new_t) = wb.selected_diff_texts();
    let st = diff_stats(old_t, new_t);
    let hunks = diff_hunks(old_t, new_t, 3);
    let pane_lbl = match wb.selected_pane {
        FilePane::Staged => "STAGED",
        FilePane::Unstaged => "UNSTAGED",
    };

    tree.label_val(
        node_id::DIFF_HEADER_INFO,
        Rect::new(
            hdr.left + 8,
            hdr.top + 4,
            layout::diff_stage_toggle_rect().left - 4,
            hdr.bottom - 4,
        ),
        "Active Diff File",
        &format!(
            "[{}] {} (+{} -{}, {} hunks)",
            pane_lbl,
            wb.selected_path,
            st.added,
            st.removed,
            hunks.len()
        ),
    );

    tree.button(
        node_id::DIFF_STAGE_TOGGLE,
        layout::diff_stage_toggle_rect(),
        match wb.selected_pane {
            FilePane::Unstaged => "Stage File",
            FilePane::Staged => "Unstage File",
        },
        true,
        false,
    );
    tree.button(
        node_id::DIFF_VIEW_TOGGLE,
        layout::diff_view_toggle_rect(),
        match wb.diff_mode {
            DiffMode::Split => "Switch to Unified Diff",
            DiffMode::Unified => "Switch to Split Diff",
        },
        true,
        false,
    );

    // Visible hunk header action buttons
    let visible_hunks = collect_visible_hunks(wb, &hunks);
    for (vis_row, hunk_index) in visible_hunks {
        if hunk_index >= 8 {
            continue;
        }
        if wb.selected_pane == FilePane::Unstaged {
            tree.button(
                node_id::HUNK_DISCARD_BASE + hunk_index as u32,
                layout::hunk_discard_btn_rect(vis_row),
                &format!("Discard Hunk {}", hunk_index + 1),
                true,
                false,
            );
        }
        tree.button(
            node_id::HUNK_ACTION_BASE + hunk_index as u32,
            layout::hunk_action_btn_rect(vis_row),
            &format!(
                "{} Hunk {}",
                if wb.selected_pane == FilePane::Unstaged {
                    "Stage"
                } else {
                    "Unstage"
                },
                hunk_index + 1
            ),
            true,
            false,
        );
    }

    // Readable diff preview summary for LLM inspection
    let preview = summarize_hunks_preview(&hunks);
    tree.panel(
        node_id::DIFF_PREVIEW,
        layout::diff_viewport_rect(),
        "Diff Preview",
        &preview,
    );
}

fn build_graph_nodes(wb: &Workbench, tree: &mut SemanticTree) {
    let rows = wb.compute_graph_rows();
    let commits = &wb.repo().commits;

    tree.button(
        node_id::GRAPH_FILTER_ALL,
        layout::graph_filter_all_rect(),
        "Filter: All Branches",
        true,
        !wb.graph_filter_branch,
    );
    tree.button(
        node_id::GRAPH_FILTER_BRANCH,
        layout::graph_filter_branch_rect(),
        "Filter: Active Branch",
        true,
        wb.graph_filter_branch,
    );
    tree.textbox(
        node_id::GRAPH_SEARCH,
        layout::graph_search_rect(),
        "Filter Commits",
        &wb.graph_search,
        wb.focus == FocusField::GraphFilter,
    );
    if !wb.graph_search.is_empty() {
        tree.button(
            node_id::GRAPH_SEARCH_CLEAR,
            layout::graph_search_clear_rect(),
            "Clear Commit Filter",
            true,
            false,
        );
    }
    tree.button(
        node_id::GRAPH_SCROLL_UP,
        layout::graph_scroll_up_rect(),
        "Scroll Graph Up",
        wb.graph_scroll > 0,
        false,
    );
    tree.button(
        node_id::GRAPH_SCROLL_DOWN,
        layout::graph_scroll_down_rect(),
        "Scroll Graph Down",
        wb.graph_scroll + layout::GRAPH_VISIBLE_ROWS < rows.len(),
        false,
    );

    for vis in 0..layout::GRAPH_VISIBLE_ROWS {
        let Some(gr) = rows.get(wb.graph_scroll + vis) else {
            break;
        };
        let c = &commits[gr.commit_idx];
        let mut meta = format!("{} | {} | {} file(s)", c.author, c.time_label, c.files.len());
        if gr.is_head {
            meta = format!("HEAD | {}", meta);
        } else if let Some((bname, _)) = gr.branch_refs.first() {
            meta = format!("{} | {}", bname, meta);
        }
        tree.list_item(
            node_id::GRAPH_ROW_BASE + vis as u32,
            layout::graph_row_rect(vis),
            &format!("Commit {} {}", short_sha(&c.sha), c.message),
            &meta,
            wb.selected_commit_idx == gr.commit_idx,
        );
    }

    // Selected commit detail & diff inspector
    let panel = layout::commit_detail_panel_rect();
    if let Some(c) = commits.get(wb.selected_commit_idx) {
        tree.label_val(
            node_id::COMMIT_DETAIL_INFO,
            Rect::new(
                panel.left + 10,
                panel.top + 4,
                layout::commit_copy_sha_rect().left - 6,
                panel.top + 30,
            ),
            "Selected Commit",
            &format!(
                "{} {} ({} | {})",
                short_sha(&c.sha),
                c.message,
                c.author,
                c.time_label
            ),
        );
        tree.button(
            node_id::COMMIT_COPY_SHA,
            layout::commit_copy_sha_rect(),
            "Copy Commit SHA",
            true,
            false,
        );
        tree.button(
            node_id::COMMIT_CHERRY_PICK,
            layout::commit_cherry_rect(),
            "Cherry-Pick Commit",
            !c.files.is_empty(),
            false,
        );
        tree.button(
            node_id::COMMIT_CHECKOUT,
            layout::commit_checkout_rect(),
            "Checkout Commit",
            true,
            false,
        );

        for (vis, cf) in c.files.iter().take(layout::COMMIT_FILES_VISIBLE).enumerate() {
            let st = cf.stats();
            tree.list_item(
                node_id::COMMIT_FILE_BASE + vis as u32,
                layout::commit_file_row_rect(vis),
                &format!("Commit File: {}", cf.path),
                &format!("{} +{} -{}", cf.badge.letter(), st.added, st.removed),
                wb.selected_commit_file == vis,
            );
        }

        let diff_summary = if let Some(cf) = c
            .files
            .get(wb.selected_commit_file)
            .or_else(|| c.files.first())
        {
            let hunks = diff_hunks(&cf.old_text, &cf.new_text, 2);
            let st = cf.stats();
            format!(
                "{} (+{} -{}) | {}",
                cf.path,
                st.added,
                st.removed,
                summarize_hunks_preview(&hunks)
            )
        } else {
            String::from("No file changes in commit")
        };
        tree.panel(
            node_id::COMMIT_DIFF_PREVIEW,
            layout::commit_diff_pane_rect(),
            "Commit Diff",
            &diff_summary,
        );
    }
}

fn build_branches_nodes(wb: &Workbench, tree: &mut SemanticTree) {
    let repo = wb.repo();

    tree.textbox(
        node_id::BRANCH_INPUT,
        layout::branch_input_rect(),
        "New Branch Name",
        &wb.new_branch_input,
        wb.focus == FocusField::NewBranch,
    );
    tree.button(
        node_id::BRANCH_CREATE,
        layout::branch_create_rect(),
        "Create Branch",
        true,
        false,
    );

    for (vis, b) in repo
        .branches
        .iter()
        .take(layout::BRANCH_VISIBLE_ROWS)
        .enumerate()
    {
        let is_cur = b.name == repo.current_branch && repo.detached_head.is_none();
        let row = layout::branch_row_rect(vis);
        let r_co = layout::branch_checkout_rect(vis);
        let item_rect = Rect::new(row.left, row.top, r_co.left - 4, row.bottom);
        let val = if is_cur {
            format!("{} (active)", short_sha(&b.tip_sha))
        } else {
            String::from(short_sha(&b.tip_sha))
        };
        tree.list_item(
            node_id::BRANCH_ROW_BASE + vis as u32,
            item_rect,
            &format!("Branch: {}", b.name),
            &val,
            is_cur || wb.selected_branch_idx == vis,
        );
        tree.button(
            node_id::BRANCH_CHECKOUT_BASE + vis as u32,
            r_co,
            &if is_cur {
                format!("Active Branch: {}", b.name)
            } else {
                format!("Checkout {}", b.name)
            },
            !is_cur,
            is_cur,
        );
        tree.button(
            node_id::BRANCH_MERGE_BASE + vis as u32,
            layout::branch_merge_rect(vis),
            &format!("Merge {} into {}", b.name, repo.current_branch),
            !is_cur,
            false,
        );
    }

    tree.button(
        node_id::STASH_CREATE,
        layout::stash_create_rect(),
        "Stash WIP",
        wb.total_dirty_count() > 0,
        false,
    );

    for (vis, _st) in repo
        .stashes
        .iter()
        .take(layout::STASH_VISIBLE_ROWS)
        .enumerate()
    {
        tree.button(
            node_id::STASH_POP_BASE + vis as u32,
            layout::stash_pop_rect(vis),
            &format!("Pop stash@{{{}}}", vis),
            true,
            false,
        );
        tree.button(
            node_id::STASH_DROP_BASE + vis as u32,
            layout::stash_drop_rect(vis),
            &format!("Drop stash@{{{}}}", vis),
            true,
            false,
        );
    }

    for (idx, r) in wb.repos.iter().take(3).enumerate() {
        tree.list_item(
            node_id::REPO_CARD_BASE + idx as u32,
            layout::repo_card_rect(idx),
            &format!("Repo: {}", r.name),
            &format!(
                "{} | {} | {} commits",
                r.root_path,
                r.current_branch,
                r.commits.len()
            ),
            idx == wb.active_repo,
        );
    }

    tree.button(
        node_id::SCAN_HOME,
        layout::scan_home_rect(),
        "Scan /home",
        true,
        false,
    );
    tree.button(
        node_id::SAVE_STATE,
        layout::save_state_rect(),
        "Save State",
        true,
        false,
    );
    tree.button(
        node_id::RESET_DEMO,
        layout::reset_demo_rect(),
        "Reset Demo",
        true,
        false,
    );

    let telemetry = format!(
        "HEAD {} | {} ({}) | {} staged, {} unstaged, {} stashes",
        short_sha(&wb.head_sha()),
        repo.name,
        repo.current_branch,
        wb.staged_indices().len(),
        wb.unstaged_indices().len(),
        repo.stashes.len(),
    );
    tree.panel(
        node_id::WORKSPACE_TELEMETRY,
        layout::telemetry_box_rect(),
        "Workspace Telemetry",
        &telemetry,
    );
}

fn collect_visible_hunks(wb: &Workbench, hunks: &[crate::diff::DiffHunk]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    match wb.diff_mode {
        DiffMode::Split => {
            let rows = build_split_rows(hunks);
            for vis in 0..layout::DIFF_VISIBLE_ROWS {
                let Some(row) = rows.get(wb.diff_scroll + vis) else {
                    break;
                };
                if let SplitRow::HunkHeader { hunk_index, .. } = row {
                    out.push((vis, *hunk_index));
                }
            }
        }
        DiffMode::Unified => {
            let rows = build_unified_rows(hunks);
            for vis in 0..layout::DIFF_VISIBLE_ROWS {
                let Some(row) = rows.get(wb.diff_scroll + vis) else {
                    break;
                };
                if let UnifiedRow::HunkHeader { hunk_index, .. } = row {
                    out.push((vis, *hunk_index));
                }
            }
        }
    }
    out
}

fn summarize_hunks_preview(hunks: &[crate::diff::DiffHunk]) -> String {
    if hunks.is_empty() {
        return String::from("No line differences");
    }
    let mut first_change = String::new();
    for h in hunks {
        for l in &h.lines {
            match l.kind {
                LineKind::Added => {
                    first_change = format!("+ {}", l.text.trim());
                    break;
                }
                LineKind::Removed => {
                    first_change = format!("- {}", l.text.trim());
                    break;
                }
                LineKind::Context => {}
            }
        }
        if !first_change.is_empty() {
            break;
        }
    }
    if first_change.is_empty() {
        format!("{} hunk(s)", hunks.len())
    } else {
        format!("{} hunk(s) | {}", hunks.len(), first_change)
    }
}

/// Dispatch a direct zero-coordinate semantic action (`OP_SEMANTIC_ACT`) against `Workbench`.
pub fn handle_semantic_act(
    wb: &mut Workbench,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticActEffects {
    use self::node_id as id;

    // ---- Global Toolbar ----
    match node_id {
        id::REPO_CYCLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.cycle_repo();
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::BRANCH_BADGE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Branches);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::TAB_CHANGES => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Changes);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::TAB_GRAPH => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Graph);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::TAB_BRANCHES => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Branches);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::DIFF_MODE_TOGGLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    wb.toggle_diff_mode();
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::QUICK_STASH => {
            return match action {
                SemanticAction::Invoke => {
                    let (_, scan_home, save_now, copied_sha) =
                        wb.handle_click(HitTarget::QuickStash);
                    SemanticActEffects {
                        outcome: SemanticOutcome::Ok,
                        scan_home,
                        save_now,
                        copied_sha,
                    }
                }
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::STATUS_BAR => return SemanticActEffects::unsupported(),
        _ => {}
    }

    // ---- Tab-specific Controls ----
    match wb.tab {
        Tab::Changes => handle_changes_act(wb, node_id, action),
        Tab::Graph => handle_graph_act(wb, node_id, action),
        Tab::Branches => handle_branches_act(wb, node_id, action),
    }
}

fn dispatch_click(wb: &mut Workbench, target: HitTarget) -> SemanticActEffects {
    let (_, scan_home, save_now, copied_sha) = wb.handle_click(target);
    SemanticActEffects {
        outcome: SemanticOutcome::Ok,
        scan_home,
        save_now,
        copied_sha,
    }
}

fn handle_changes_act(
    wb: &mut Workbench,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticActEffects {
    use self::node_id as id;

    match node_id {
        id::UNSTAGE_ALL => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::UnstageAll),
            _ => SemanticActEffects::unsupported(),
        },
        id::STAGE_ALL => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::StageAll),
            _ => SemanticActEffects::unsupported(),
        },
        id::PREFIX_FEAT => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitPrefix(0)),
            _ => SemanticActEffects::unsupported(),
        },
        id::PREFIX_FIX => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitPrefix(1)),
            _ => SemanticActEffects::unsupported(),
        },
        id::PREFIX_REFAC => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitPrefix(2)),
            _ => SemanticActEffects::unsupported(),
        },
        id::AMEND_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                dispatch_click(wb, HitTarget::AmendToggle)
            }
            _ => SemanticActEffects::unsupported(),
        },
        id::COMMIT_INPUT => match action {
            SemanticAction::SetValue(text) => {
                wb.set_commit_msg(text);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                dispatch_click(wb, HitTarget::CommitInput)
            }
            _ => SemanticActEffects::unsupported(),
        },
        id::COMMIT_SUBMIT => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitSubmit),
            _ => SemanticActEffects::unsupported(),
        },
        id::DISCARD_SELECTED => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::DiscardSelected),
            _ => SemanticActEffects::unsupported(),
        },
        id::DIFF_STAGE_TOGGLE => {
            if wb.selected_path.is_empty() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::DiffStageToggle),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::DIFF_VIEW_TOGGLE => {
            if wb.selected_path.is_empty() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    dispatch_click(wb, HitTarget::DiffViewToggle)
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::HUNK_ACTION_BASE..id::HUNK_ACTION_BASE + 8).contains(&n) => {
            let hi = (n - id::HUNK_ACTION_BASE) as usize;
            if wb.selected_path.is_empty() || hi >= wb.selected_hunks().len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::HunkAction(hi)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::HUNK_DISCARD_BASE..id::HUNK_DISCARD_BASE + 8).contains(&n) => {
            let hi = (n - id::HUNK_DISCARD_BASE) as usize;
            if wb.selected_path.is_empty()
                || wb.selected_pane != FilePane::Unstaged
                || hi >= wb.selected_hunks().len()
            {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::HunkDiscard(hi)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::STAGED_ROW_BASE..id::STAGED_ROW_BASE + layout::STAGED_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::STAGED_ROW_BASE) as usize;
            if wb.staged_scroll + vis >= wb.staged_indices().len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    dispatch_click(wb, HitTarget::StagedRow(vis))
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::STAGED_QUICK_BASE..id::STAGED_QUICK_BASE + layout::STAGED_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::STAGED_QUICK_BASE) as usize;
            if wb.staged_scroll + vis >= wb.staged_indices().len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::StagedQuickAction(vis)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::UNSTAGED_ROW_BASE
            ..id::UNSTAGED_ROW_BASE + layout::UNSTAGED_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::UNSTAGED_ROW_BASE) as usize;
            if wb.unstaged_scroll + vis >= wb.unstaged_indices().len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    dispatch_click(wb, HitTarget::UnstagedRow(vis))
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::UNSTAGED_QUICK_BASE
            ..id::UNSTAGED_QUICK_BASE + layout::UNSTAGED_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::UNSTAGED_QUICK_BASE) as usize;
            if wb.unstaged_scroll + vis >= wb.unstaged_indices().len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::UnstagedQuickAction(vis)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::STAGED_SUMMARY | id::DIFF_HEADER_INFO | id::DIFF_PREVIEW => {
            SemanticActEffects::unsupported()
        }
        _ => SemanticActEffects::not_found(),
    }
}

fn handle_graph_act(
    wb: &mut Workbench,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticActEffects {
    use self::node_id as id;

    match node_id {
        id::GRAPH_FILTER_ALL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                dispatch_click(wb, HitTarget::GraphFilterAll)
            }
            _ => SemanticActEffects::unsupported(),
        },
        id::GRAPH_FILTER_BRANCH => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                dispatch_click(wb, HitTarget::GraphFilterBranch)
            }
            _ => SemanticActEffects::unsupported(),
        },
        id::GRAPH_SEARCH => match action {
            SemanticAction::SetValue(text) => {
                wb.focus = FocusField::GraphFilter;
                wb.set_graph_search(text);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                dispatch_click(wb, HitTarget::GraphSearch)
            }
            _ => SemanticActEffects::unsupported(),
        },
        id::GRAPH_SEARCH_CLEAR => {
            if wb.graph_search.is_empty() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::GraphSearchClear),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::GRAPH_SCROLL_UP => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::GraphScrollUp),
            _ => SemanticActEffects::unsupported(),
        },
        id::GRAPH_SCROLL_DOWN => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::GraphScrollDown),
            _ => SemanticActEffects::unsupported(),
        },
        id::COMMIT_COPY_SHA => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitCopySha),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::COMMIT_CHERRY_PICK => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitCherryPick),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::COMMIT_CHECKOUT => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitCheckout),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::GRAPH_ROW_BASE..id::GRAPH_ROW_BASE + layout::GRAPH_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::GRAPH_ROW_BASE) as usize;
            if wb.graph_scroll + vis >= wb.compute_graph_rows().len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    dispatch_click(wb, HitTarget::GraphRow(vis))
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::COMMIT_FILE_BASE..id::COMMIT_FILE_BASE + layout::COMMIT_FILES_VISIBLE as u32)
            .contains(&n) =>
        {
            let vis = (n - id::COMMIT_FILE_BASE) as usize;
            let file_count = wb
                .repo()
                .commits
                .get(wb.selected_commit_idx)
                .map(|c| c.files.len())
                .unwrap_or(0);
            if vis >= file_count {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    dispatch_click(wb, HitTarget::CommitFileRow(vis))
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::COMMIT_DETAIL_INFO | id::COMMIT_DIFF_PREVIEW => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_some() {
                SemanticActEffects::unsupported()
            } else {
                SemanticActEffects::not_found()
            }
        }
        _ => SemanticActEffects::not_found(),
    }
}

fn handle_branches_act(
    wb: &mut Workbench,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticActEffects {
    use self::node_id as id;

    match node_id {
        id::BRANCH_INPUT => match action {
            SemanticAction::SetValue(text) => {
                wb.set_new_branch_input(text);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                dispatch_click(wb, HitTarget::BranchInput)
            }
            _ => SemanticActEffects::unsupported(),
        },
        id::BRANCH_CREATE => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::BranchCreate),
            _ => SemanticActEffects::unsupported(),
        },
        id::STASH_CREATE => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::StashCreate),
            _ => SemanticActEffects::unsupported(),
        },
        id::SCAN_HOME => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::ScanHome),
            _ => SemanticActEffects::unsupported(),
        },
        id::SAVE_STATE => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::SaveState),
            _ => SemanticActEffects::unsupported(),
        },
        id::RESET_DEMO => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::ResetDemo),
            _ => SemanticActEffects::unsupported(),
        },
        n if (id::BRANCH_ROW_BASE..id::BRANCH_ROW_BASE + layout::BRANCH_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::BRANCH_ROW_BASE) as usize;
            if vis >= wb.repo().branches.len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    dispatch_click(wb, HitTarget::BranchRow(vis))
                }
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::BranchCheckout(vis)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::BRANCH_CHECKOUT_BASE
            ..id::BRANCH_CHECKOUT_BASE + layout::BRANCH_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::BRANCH_CHECKOUT_BASE) as usize;
            if vis >= wb.repo().branches.len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::BranchCheckout(vis)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::BRANCH_MERGE_BASE..id::BRANCH_MERGE_BASE + layout::BRANCH_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::BRANCH_MERGE_BASE) as usize;
            if vis >= wb.repo().branches.len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::BranchMerge(vis)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::STASH_POP_BASE..id::STASH_POP_BASE + layout::STASH_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::STASH_POP_BASE) as usize;
            if vis >= wb.repo().stashes.len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::StashPop(vis)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::STASH_DROP_BASE..id::STASH_DROP_BASE + layout::STASH_VISIBLE_ROWS as u32)
            .contains(&n) =>
        {
            let vis = (n - id::STASH_DROP_BASE) as usize;
            if vis >= wb.repo().stashes.len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::StashDrop(vis)),
                _ => SemanticActEffects::unsupported(),
            }
        }
        n if (id::REPO_CARD_BASE..id::REPO_CARD_BASE + 3).contains(&n) => {
            let idx = (n - id::REPO_CARD_BASE) as usize;
            if idx >= wb.repos.len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    dispatch_click(wb, HitTarget::RepoCard(idx))
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::WORKSPACE_TELEMETRY => SemanticActEffects::unsupported(),
        _ => SemanticActEffects::not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{is_alt_f4, MOD_ALT_BIT, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, VK_F4};

    const WIN_W: i32 = layout::WIDTH as i32;
    const WIN_H: i32 = layout::HEIGHT as i32;

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive semantic label '{}' (node {})",
                    n.label,
                    n.id
                );
                labels.push(&n.label);
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_tabs_and_alternate_states() {
        let mut wb = Workbench::new();

        // 1. Default Changes tab (Split diff, 2 staged, 3 unstaged)
        let t_changes = build_semantic_tree(&wb);
        t_changes.assert_valid(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_changes);
        assert!(t_changes.find(node_id::STATUS_BAR).is_some());
        assert!(t_changes.find(node_id::DIFF_PREVIEW).is_some());
        assert!(t_changes.find(node_id::HUNK_ACTION_BASE).is_some());

        // 2. Alternate Changes state: Unified diff + Amend ON + Staged file selected
        wb.toggle_diff_mode();
        wb.amend_mode = true;
        wb.select_staged_visible(0);
        let t_changes_alt = build_semantic_tree(&wb);
        t_changes_alt.assert_valid(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_changes_alt);
        assert_ne!(
            t_changes_alt.find(node_id::AMEND_TOGGLE).unwrap().states & ST_CHECKED,
            0
        );

        // 3. Clean working tree state (after stashing everything)
        wb.stash_push();
        let t_clean = build_semantic_tree(&wb);
        t_clean.assert_valid(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_clean);
        assert!(t_clean.find(node_id::DIFF_STAGE_TOGGLE).is_none());
        wb.stash_pop(0);

        // 4. Graph tab (default + search filter active)
        wb.set_tab(Tab::Graph);
        let t_graph = build_semantic_tree(&wb);
        t_graph.assert_valid(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_graph);
        assert!(t_graph.find(node_id::GRAPH_ROW_BASE).is_some());
        assert!(t_graph.find(node_id::COMMIT_DIFF_PREVIEW).is_some());

        wb.set_graph_search("gpu");
        let t_graph_filtered = build_semantic_tree(&wb);
        t_graph_filtered.assert_valid(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_graph_filtered);
        assert!(t_graph_filtered.find(node_id::GRAPH_SEARCH_CLEAR).is_some());

        // 5. Branches tab
        wb.set_tab(Tab::Branches);
        let t_branches = build_semantic_tree(&wb);
        t_branches.assert_valid(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_branches);
        assert!(t_branches.find(node_id::WORKSPACE_TELEMETRY).is_some());
        assert!(t_branches.find(node_id::BRANCH_INPUT).is_some());
    }

    #[test]
    fn semantic_act_supports_invoke_select_toggle_setvalue_focus_and_notfound() {
        let mut wb = Workbench::new();

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut wb, 999_999, SemanticAction::Invoke).outcome,
            SemanticOutcome::NotFound
        );

        // Inactive tab ID while on Changes -> NotFound (no cross-tab collision!)
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::BRANCH_CREATE, SemanticAction::Invoke).outcome,
            SemanticOutcome::NotFound
        );

        // Toggle Amend checkbox
        assert!(!wb.amend_mode);
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::AMEND_TOGGLE, SemanticAction::Toggle).outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.amend_mode);
        // Toggle back off
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::AMEND_TOGGLE, SemanticAction::Toggle).outcome,
            SemanticOutcome::Ok
        );
        assert!(!wb.amend_mode);

        // Focus + SetValue on Commit Message textbox
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::COMMIT_INPUT, SemanticAction::Focus).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.focus, FocusField::CommitMessage);
        let tree_focused = build_semantic_tree(&wb);
        assert_ne!(
            tree_focused.find(node_id::COMMIT_INPUT).unwrap().states & ST_FOCUSED,
            0
        );

        assert_eq!(
            handle_semantic_act(
                &mut wb,
                node_id::COMMIT_INPUT,
                SemanticAction::SetValue("feat(mm): semantic commit test"),
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.commit_msg, "feat(mm): semantic commit test");

        // Invoke Commit Staged button
        let commits_before = wb.repo().commits.len();
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::COMMIT_SUBMIT, SemanticAction::Invoke).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().commits.len(), commits_before + 1);

        // Select Graph tab, SetValue on Filter Commits, Select commit row, Invoke Copy SHA
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::TAB_GRAPH, SemanticAction::Select).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.tab, Tab::Graph);
        let tree_g = build_semantic_tree(&wb);
        assert_ne!(
            tree_g.find(node_id::TAB_GRAPH).unwrap().states & ST_SELECTED,
            0
        );

        assert_eq!(
            handle_semantic_act(
                &mut wb,
                node_id::GRAPH_SEARCH,
                SemanticAction::SetValue("vfs"),
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert!(!wb.compute_graph_rows().is_empty());
        assert!(wb.compute_graph_rows().len() < wb.repo().commits.len());

        assert_eq!(
            handle_semantic_act(&mut wb, node_id::GRAPH_ROW_BASE, SemanticAction::Select).outcome,
            SemanticOutcome::Ok
        );
        let copy_eff =
            handle_semantic_act(&mut wb, node_id::COMMIT_COPY_SHA, SemanticAction::Invoke);
        assert_eq!(copy_eff.outcome, SemanticOutcome::Ok);
        assert!(copy_eff.copied_sha.is_some());

        // Clear search filter via button
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::GRAPH_SEARCH_CLEAR, SemanticAction::Invoke)
                .outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.graph_search.is_empty());

        // Switch to Branches tab, SetValue branch name, Invoke Create Branch
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::TAB_BRANCHES, SemanticAction::Invoke).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.tab, Tab::Branches);
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                node_id::BRANCH_INPUT,
                SemanticAction::SetValue("feat/semantic-qa"),
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::BRANCH_CREATE, SemanticAction::Invoke).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().current_branch, "feat/semantic-qa");

        // Unsupported action on a valid button -> Unsupported
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                node_id::SAVE_STATE,
                SemanticAction::SetValue("nope"),
            )
            .outcome,
            SemanticOutcome::Unsupported
        );
    }

    #[test]
    fn keyboard_usability_tab_ctrl_f_ctrl_s_esc_and_alt_f4() {
        let mut wb = Workbench::new();

        // Tab focuses CommitMessage on Changes tab, Tab again unfocuses
        assert!(wb.handle_tab_key(false, false));
        assert_eq!(wb.focus, FocusField::CommitMessage);
        assert!(wb.handle_tab_key(false, false));
        assert_eq!(wb.focus, FocusField::None);

        // Ctrl+F jumps to Graph filter search
        assert!(wb.handle_ascii(b'f', true));
        assert_eq!(wb.tab, Tab::Graph);
        assert_eq!(wb.focus, FocusField::GraphFilter);
        assert!(wb.handle_ascii(b'g', false));
        assert!(wb.handle_ascii(b'p', false));
        assert!(wb.handle_ascii(b'u', false));
        assert_eq!(wb.graph_search, "gpu");

        // First Esc unfocuses, second Esc clears filter
        assert!(wb.handle_escape());
        assert_eq!(wb.focus, FocusField::None);
        assert!(wb.handle_escape());
        assert!(wb.graph_search.is_empty());

        // Ctrl+S queues save with clear status
        wb.dirty_persist = false;
        assert!(wb.handle_ascii(b's', true));
        assert!(wb.dirty_persist);
        assert!(wb.status_msg.contains("Saved state"));

        // Branches arrow navigation + Enter checkout
        wb.set_tab(Tab::Branches);
        wb.move_selection(1);
        assert_eq!(wb.selected_branch_idx, 1);
        assert!(wb.handle_ascii(b'\r', false));
        assert_eq!(wb.repo().current_branch, "feat/gpu-compositor");

        // Alt+F4 helper sanity check
        assert!(is_alt_f4(VK_F4, MOD_ALT_BIT));
        assert!(!is_alt_f4(VK_F4, 0));
    }

    #[test]
    fn semantic_interactive_rects_align_with_hit_test_and_scroll_clamps() {
        let mut wb = Workbench::new();

        for tab in [Tab::Changes, Tab::Graph, Tab::Branches] {
            wb.set_tab(tab);
            if tab == Tab::Graph {
                wb.set_graph_search("feat");
            }
            let tree = build_semantic_tree(&wb);
            tree.assert_valid(WIN_W, WIN_H);
            for n in tree.nodes() {
                if (n.states & ST_INTERACTIVE) != 0 {
                    let cx = (n.rect.left + n.rect.right) / 2;
                    let cy = (n.rect.top + n.rect.bottom) / 2;
                    assert!(
                        wb.hit_test(cx, cy).is_some(),
                        "interactive node {} ('{}') center ({}, {}) missed hit_test on {:?}",
                        n.id,
                        n.label,
                        cx,
                        cy,
                        tab
                    );
                }
            }
        }

        // Verify hunk action via semantic act on Changes tab
        wb.set_tab(Tab::Changes);
        let hunks_before = wb.selected_hunks().len();
        assert!(hunks_before >= 2);
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::HUNK_ACTION_BASE, SemanticAction::Invoke).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.selected_hunks().len(), hunks_before - 1);

        // Verify commit diff scroll clamping and wheel scroll_at on Graph tab
        wb.set_tab(Tab::Graph);
        wb.set_graph_search("");
        wb.scroll_diff(999);
        let max_cd = wb
            .commit_diff_row_count()
            .saturating_sub(layout::COMMIT_DIFF_VISIBLE);
        assert_eq!(wb.commit_diff_scroll, max_cd);
        let gp = layout::graph_panel_rect();
        wb.scroll_at(gp.left + 40, gp.top + 60, 3);
        assert_eq!(wb.graph_scroll, 1);
    }
}
