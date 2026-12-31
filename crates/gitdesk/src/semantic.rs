//! OS-Native Semantic Control v3 tree builder, declarative command schema, and
//! direct `OP_SEMANTIC_ACT` dispatcher for GitDesk.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_INVOKE, CAP_TOGGLE, ST_ENABLED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::diff::{
    build_split_rows, build_unified_rows, diff_hunks, diff_stats, LineKind, SplitRow, UnifiedRow,
};
use crate::engine::{now_ms, DiffMode, FilePane, FocusField, StatusBadge, Tab, Workbench};
use crate::layout::{self, HitTarget};
use crate::sha1::short_sha;

/// Stable, globally unique non-zero semantic node IDs across all GitDesk views.
/// `NID_APP_CTL = 1` is reserved for the root Command/Action Controller.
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

    // 160..179: Containers, ScrollAreas, Canvas, readouts & status bar
    pub const STAGED_SUMMARY: u32 = 160;
    pub const DIFF_HEADER_INFO: u32 = 161;
    pub const DIFF_PREVIEW: u32 = 162; // Role::ScrollArea on Tab::Changes
    pub const COMMIT_DETAIL_INFO: u32 = 163;
    pub const COMMIT_DIFF_PREVIEW: u32 = 164; // Role::ScrollArea on Tab::Graph
    pub const WORKSPACE_TELEMETRY: u32 = 165;
    pub const STATUS_BAR: u32 = 166;
    pub const STAGED_LIST: u32 = 170; // Role::ScrollArea (parent of STAGED_ROW_BASE)
    pub const UNSTAGED_LIST: u32 = 171; // Role::ScrollArea (parent of UNSTAGED_ROW_BASE)
    pub const GRAPH_CANVAS: u32 = 172; // Role::Canvas (parent of GRAPH_ROW_BASE)
    pub const COMMIT_FILES_LIST: u32 = 173; // Role::List (parent of COMMIT_FILE_BASE)
    pub const BRANCH_LIST: u32 = 174; // Role::List (parent of BRANCH_ROW_BASE)
    pub const REPO_LIST: u32 = 175; // Role::List (parent of REPO_CARD_BASE)
}

/// Complete declarative Semantic Control v3 command surface for GitDesk.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<changes|graph|branches>",
        summary: "Switch active GitDesk workbench tab",
    },
    CommandSpec {
        verb: "repo",
        args: "<next|0..2|name>",
        summary: "Switch active git repository",
    },
    CommandSpec {
        verb: "stage",
        args: "<all|selected|path=<FILE>|hunk=<N>>",
        summary: "Stage all files, selected file, path, or hunk",
    },
    CommandSpec {
        verb: "unstage",
        args: "<all|selected|path=<FILE>|hunk=<N>>",
        summary: "Unstage all files, selected file, path, or hunk",
    },
    CommandSpec {
        verb: "discard",
        args: "<selected|hunk=<N>>",
        summary: "Discard unstaged working file or hunk",
    },
    CommandSpec {
        verb: "commit",
        args: "msg=<TEXT> [amend=<on|off>]",
        summary: "Commit staged changes or amend HEAD",
    },
    CommandSpec {
        verb: "commit.prefix",
        args: "<feat|fix|refactor>",
        summary: "Apply conventional commit message prefix",
    },
    CommandSpec {
        verb: "amend",
        args: "<on|off|toggle>",
        summary: "Toggle amend HEAD commit mode",
    },
    CommandSpec {
        verb: "diff.mode",
        args: "<split|unified|toggle>",
        summary: "Switch split or unified diff view",
    },
    CommandSpec {
        verb: "diff.scroll",
        args: "<up|down|pgup|pgdn|top|bottom|+N|-N>",
        summary: "Scroll active diff or commit diff viewport",
    },
    CommandSpec {
        verb: "file.select",
        args: "<path=<FILE>|next|prev|staged|unstaged>",
        summary: "Select modified file in Changes view",
    },
    CommandSpec {
        verb: "branch.create",
        args: "name=<BRANCH>",
        summary: "Create and checkout a new local branch",
    },
    CommandSpec {
        verb: "branch.checkout",
        args: "<NAME|idx>",
        summary: "Checkout local branch by name or index",
    },
    CommandSpec {
        verb: "branch.merge",
        args: "<NAME|idx>",
        summary: "Merge local branch into active branch",
    },
    CommandSpec {
        verb: "graph.filter",
        args: "<all|branch>",
        summary: "Show all branches or active branch in graph",
    },
    CommandSpec {
        verb: "graph.search",
        args: "[query=<TEXT>|clear]",
        summary: "Filter commit graph by SHA, text, or branch",
    },
    CommandSpec {
        verb: "graph.select",
        args: "<sha=<HEX>|row=<N>|next|prev>",
        summary: "Select commit in graph by SHA or row",
    },
    CommandSpec {
        verb: "graph.scroll",
        args: "<up|down|pgup|pgdn|top|bottom|+N|-N>",
        summary: "Scroll commit graph rows",
    },
    CommandSpec {
        verb: "commit.checkout",
        args: "[sha=<HEX>]",
        summary: "Checkout selected or specified commit",
    },
    CommandSpec {
        verb: "commit.cherry_pick",
        args: "[sha=<HEX>]",
        summary: "Cherry-pick commit into working tree",
    },
    CommandSpec {
        verb: "commit.copy_sha",
        args: "",
        summary: "Copy selected commit SHA to clipboard",
    },
    CommandSpec {
        verb: "stash.push",
        args: "",
        summary: "Stash working tree and index changes",
    },
    CommandSpec {
        verb: "stash.pop",
        args: "[idx=<N>]",
        summary: "Pop stash entry back to working tree",
    },
    CommandSpec {
        verb: "stash.drop",
        args: "[idx=<N>]",
        summary: "Drop stash entry permanently",
    },
    CommandSpec {
        verb: "scan_home",
        args: "",
        summary: "Scan /home directory into workspace repo",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Persist workbench state to state.gds",
    },
    CommandSpec {
        verb: "reset_demo",
        args: "",
        summary: "Reset demo repositories to default state",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Report repo, branch, staged & unstaged status",
    },
];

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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for GitDesk.
pub fn schema_json(wb: &Workbench) -> String {
    let tree = build_semantic_tree(wb);
    app_semantic::format_schema_json("gitdesk", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the deterministic window-local Semantic v3 `SemanticTree` matching the exact layout painted by `ui.rs`.
pub fn build_semantic_tree(wb: &Workbench) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let repo = wb.repo();
    let dirty_n = wb.total_dirty_count();

    // ---- 0. Root Command/Action Controller (NID_APP_CTL = 1) ----
    let br_short = if let Some(d) = &repo.detached_head {
        format!("@{}", short_sha(d))
    } else {
        repo.current_branch.clone()
    };
    let ctl_summary = format!(
        "{} ({}) | {} staged, {} unstaged | {} commits | {} stashes",
        repo.name,
        br_short,
        wb.staged_indices().len(),
        wb.unstaged_indices().len(),
        repo.commits.len(),
        repo.stashes.len(),
    );
    tree.app_control(layout::app_control_rect(), "GitDesk Control", &ctl_summary);

    // ---- Global Toolbar (always visible) ----
    tree.button(
        node_id::REPO_CYCLE,
        layout::repo_btn_rect(),
        &format!("Repository: {} (Switch)", repo.name),
        wb.repos.len() > 1,
        false,
    );

    tree.button(
        node_id::BRANCH_BADGE,
        layout::branch_badge_rect(),
        &format!("Current Branch: {}", br_short),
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
    let mut dm_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if wb.diff_mode == DiffMode::Split {
        dm_st |= ST_SELECTED;
    }
    tree.push(
        node_id::DIFF_MODE_TOGGLE,
        Role::Button,
        dm_st,
        layout::diff_mode_btn_rect(),
        diff_mode_lbl,
        "",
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

    tree.scrollarea(
        node_id::STAGED_LIST,
        layout::staged_panel_rect(),
        "Staged Files",
        &format!("{} staged (off={})", staged.len(), wb.staged_scroll),
    );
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
        tree.list_item_in(
            node_id::STAGED_ROW_BASE + vis as u32,
            node_id::STAGED_LIST,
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

    tree.scrollarea(
        node_id::UNSTAGED_LIST,
        layout::unstaged_panel_rect(),
        "Unstaged Files",
        &format!("{} unstaged (off={})", unstaged.len(), wb.unstaged_scroll),
    );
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
        tree.list_item_in(
            node_id::UNSTAGED_ROW_BASE + vis as u32,
            node_id::UNSTAGED_LIST,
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
        tree.scrollarea(
            node_id::DIFF_PREVIEW,
            layout::diff_viewport_rect(),
            "Diff Viewport",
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
    tree.push(
        node_id::DIFF_VIEW_TOGGLE,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE,
        layout::diff_view_toggle_rect(),
        match wb.diff_mode {
            DiffMode::Split => "Switch to Unified Diff",
            DiffMode::Unified => "Switch to Split Diff",
        },
        "",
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

    // Readable scrollable diff viewport for LLM inspection & scroll control
    let preview = format!(
        "line={} | {}",
        wb.diff_scroll,
        summarize_hunks_preview(&hunks)
    );
    tree.scrollarea(
        node_id::DIFF_PREVIEW,
        layout::diff_viewport_rect(),
        "Diff Viewport",
        &preview,
    );
}

fn build_graph_nodes(wb: &Workbench, tree: &mut SemanticTree) {
    let rows = wb.compute_graph_rows();
    let commits = &wb.repo().commits;

    let graph_summary = format!(
        "{} commits (off={}) | filter={}",
        rows.len(),
        wb.graph_scroll,
        if wb.graph_filter_branch {
            wb.repo().current_branch.as_str()
        } else {
            "all"
        }
    );
    tree.canvas(
        node_id::GRAPH_CANVAS,
        layout::graph_panel_rect(),
        "Commit Graph",
        &graph_summary,
        false,
    );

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
        tree.list_item_in(
            node_id::GRAPH_ROW_BASE + vis as u32,
            node_id::GRAPH_CANVAS,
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

        tree.list(
            node_id::COMMIT_FILES_LIST,
            layout::commit_files_pane_rect(),
            "Commit Files",
            &format!("{} file(s)", c.files.len()),
        );
        for (vis, cf) in c.files.iter().take(layout::COMMIT_FILES_VISIBLE).enumerate() {
            let st = cf.stats();
            tree.list_item_in(
                node_id::COMMIT_FILE_BASE + vis as u32,
                node_id::COMMIT_FILES_LIST,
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
                "{} (+{} -{}, line={}) | {}",
                cf.path,
                st.added,
                st.removed,
                wb.commit_diff_scroll,
                summarize_hunks_preview(&hunks)
            )
        } else {
            String::from("No file changes in commit")
        };
        tree.scrollarea(
            node_id::COMMIT_DIFF_PREVIEW,
            layout::commit_diff_pane_rect(),
            "Commit Diff Viewport",
            &diff_summary,
        );
    }
}

fn build_branches_nodes(wb: &Workbench, tree: &mut SemanticTree) {
    let repo = wb.repo();

    tree.list(
        node_id::BRANCH_LIST,
        layout::branches_panel_rect(),
        "Local Branches",
        &format!("{} branches", repo.branches.len()),
    );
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
        tree.list_item_in(
            node_id::BRANCH_ROW_BASE + vis as u32,
            node_id::BRANCH_LIST,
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

    tree.list(
        node_id::REPO_LIST,
        layout::workspace_panel_rect(),
        "Workspaces",
        &format!("{} repos", wb.repos.len()),
    );
    for (idx, r) in wb.repos.iter().take(3).enumerate() {
        tree.list_item_in(
            node_id::REPO_CARD_BASE + idx as u32,
            node_id::REPO_LIST,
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

fn apply_scroll_offset(cur: &mut usize, max_scroll: usize, page: usize, raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return false;
    }
    match s.as_str() {
        "up" | "prev" => {
            *cur = cur.saturating_sub(1);
            true
        }
        "down" | "next" => {
            *cur = cur.saturating_add(1).min(max_scroll);
            true
        }
        "pgup" | "page_up" | "pageup" => {
            *cur = cur.saturating_sub(page.max(1));
            true
        }
        "pgdn" | "page_down" | "pagedown" => {
            *cur = cur.saturating_add(page.max(1)).min(max_scroll);
            true
        }
        "top" | "home" | "min" => {
            *cur = 0;
            true
        }
        "bottom" | "end" | "max" => {
            *cur = max_scroll;
            true
        }
        _ => {
            let Some(next) = parse_adjust_delta(&s, *cur as i32, 2, 0, max_scroll as i32) else {
                return false;
            };
            *cur = next.max(0) as usize;
            true
        }
    }
}

fn apply_diff_scroll(wb: &mut Workbench, raw: &str) -> bool {
    match wb.tab {
        Tab::Changes => {
            let max_d = wb.diff_row_count().saturating_sub(layout::DIFF_VISIBLE_ROWS);
            apply_scroll_offset(&mut wb.diff_scroll, max_d, 6, raw)
        }
        Tab::Graph => {
            let max_cd = wb
                .commit_diff_row_count()
                .saturating_sub(layout::COMMIT_DIFF_VISIBLE);
            apply_scroll_offset(&mut wb.commit_diff_scroll, max_cd, 4, raw)
        }
        Tab::Branches => false,
    }
}

fn apply_graph_scroll(wb: &mut Workbench, raw: &str) -> bool {
    let max_g = wb
        .compute_graph_rows()
        .len()
        .saturating_sub(layout::GRAPH_VISIBLE_ROWS);
    apply_scroll_offset(&mut wb.graph_scroll, max_g, 4, raw)
}

fn execute_command(wb: &mut Workbench, raw: &str) -> SemanticActEffects {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticActEffects::unsupported();
    }
    let ts = now_ms();

    if verb_eq(verb, "tab") {
        let tab = match args.to_ascii_lowercase().as_str() {
            "changes" | "status" | "diff" | "0" => Some(Tab::Changes),
            "graph" | "log" | "commits" | "1" => Some(Tab::Graph),
            "branches" | "stash" | "stashes" | "repos" | "2" => Some(Tab::Branches),
            _ => None,
        };
        let Some(t) = tab else {
            return SemanticActEffects::unsupported();
        };
        wb.set_tab(t);
        wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", args, "switched");
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "repo") {
        if args.is_empty() || args.eq_ignore_ascii_case("next") {
            wb.cycle_repo();
            let rn = wb.repo().name.clone();
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "repo", &rn, "cycled");
            return SemanticActEffects::ok();
        }
        if let Ok(idx) = args.parse::<usize>() {
            if idx >= wb.repos.len() {
                return SemanticActEffects::unsupported();
            }
            wb.switch_repo(idx);
            let rn = wb.repo().name.clone();
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "repo", &rn, "switched");
            return SemanticActEffects::ok();
        }
        if wb.switch_repo_by_name(args) {
            let rn = wb.repo().name.clone();
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "repo", &rn, "switched");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "stage") {
        if args.eq_ignore_ascii_case("all") {
            wb.stage_all();
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage", "all", "ok");
            return SemanticActEffects::ok();
        }
        if args.is_empty() || args.eq_ignore_ascii_case("selected") {
            let p = wb.selected_path.clone();
            if p.is_empty() {
                return SemanticActEffects::unsupported();
            }
            if wb.stage_file(&p) {
                wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage", &p, "ok");
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        if let Some(h_str) = parse_kv_arg(args, "hunk") {
            let Ok(hi) = h_str.parse::<usize>() else {
                return SemanticActEffects::unsupported();
            };
            if wb.selected_pane != FilePane::Unstaged {
                return SemanticActEffects::unsupported();
            }
            if wb.toggle_hunk(hi) {
                wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage", &format!("hunk={hi}"), "ok");
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        let path = parse_kv_arg(args, "path")
            .unwrap_or_else(|| args.trim().trim_matches('"').trim_matches('\''));
        if wb.stage_file(path) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage", path, "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "unstage") {
        if args.eq_ignore_ascii_case("all") {
            wb.unstage_all();
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "unstage", "all", "ok");
            return SemanticActEffects::ok();
        }
        if args.is_empty() || args.eq_ignore_ascii_case("selected") {
            let p = wb.selected_path.clone();
            if p.is_empty() {
                return SemanticActEffects::unsupported();
            }
            if wb.unstage_file(&p) {
                wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "unstage", &p, "ok");
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        if let Some(h_str) = parse_kv_arg(args, "hunk") {
            let Ok(hi) = h_str.parse::<usize>() else {
                return SemanticActEffects::unsupported();
            };
            if wb.selected_pane != FilePane::Staged {
                return SemanticActEffects::unsupported();
            }
            if wb.toggle_hunk(hi) {
                wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "unstage", &format!("hunk={hi}"), "ok");
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        let path = parse_kv_arg(args, "path")
            .unwrap_or_else(|| args.trim().trim_matches('"').trim_matches('\''));
        if wb.unstage_file(path) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "unstage", path, "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "discard") {
        if let Some(h_str) = parse_kv_arg(args, "hunk") {
            let Ok(hi) = h_str.parse::<usize>() else {
                return SemanticActEffects::unsupported();
            };
            if wb.discard_hunk(hi) {
                wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "discard", &format!("hunk={hi}"), "ok");
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        if args.is_empty() || args.eq_ignore_ascii_case("selected") {
            if wb.discard_selected_file() {
                wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "discard", "selected", "ok");
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "commit") {
        if let Some(am) = parse_kv_arg(args, "amend") {
            match am.to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => wb.amend_mode = true,
                "off" | "false" | "0" => wb.amend_mode = false,
                _ => return SemanticActEffects::unsupported(),
            }
        }
        if let Some(m) = parse_kv_arg(args, "msg") {
            wb.set_commit_msg(m);
        } else if !args.is_empty() && parse_kv_arg(args, "amend").is_none() {
            wb.set_commit_msg(args.trim().trim_matches('"').trim_matches('\''));
        }
        if let Some(sha) = wb.commit_staged() {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "commit", short_sha(&sha), "committed");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "commit.prefix") {
        let idx = match args.to_ascii_lowercase().as_str() {
            "feat" | "feat:" | "0" => Some(0),
            "fix" | "fix:" | "1" => Some(1),
            "refactor" | "refactor:" | "2" => Some(2),
            _ => None,
        };
        let Some(i) = idx else {
            return SemanticActEffects::unsupported();
        };
        wb.apply_commit_prefix(i);
        wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "commit.prefix", args, "applied");
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "amend") {
        match args.to_ascii_lowercase().as_str() {
            "" | "toggle" => wb.amend_mode = !wb.amend_mode,
            "on" | "true" | "1" => wb.amend_mode = true,
            "off" | "false" | "0" => wb.amend_mode = false,
            _ => return SemanticActEffects::unsupported(),
        }
        if wb.amend_mode && wb.commit_msg.is_empty() {
            if let Some(c) = wb.repo().commits.first() {
                wb.commit_msg = c.message.clone();
            }
        }
        wb.status_msg = if wb.amend_mode {
            String::from("Amend mode ON — next commit amends HEAD")
        } else {
            String::from("Amend mode OFF")
        };
        wb.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "amend",
            "mode",
            if wb.amend_mode { "on" } else { "off" },
        );
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "diff.mode") {
        match args.to_ascii_lowercase().as_str() {
            "" | "toggle" => wb.toggle_diff_mode(),
            "split" | "side" => {
                wb.diff_mode = DiffMode::Split;
                wb.diff_scroll = 0;
                wb.status_msg = String::from("Diff view: Side-by-Side (Split)");
            }
            "unified" => {
                wb.diff_mode = DiffMode::Unified;
                wb.diff_scroll = 0;
                wb.status_msg = String::from("Diff view: Unified");
            }
            _ => return SemanticActEffects::unsupported(),
        }
        wb.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "diff.mode",
            "view",
            if wb.diff_mode == DiffMode::Split { "split" } else { "unified" },
        );
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "diff.scroll") {
        if apply_diff_scroll(wb, args) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "diff.scroll", "diff", args);
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "file.select") {
        if let Some(p) = parse_kv_arg(args, "path") {
            let pane = parse_kv_arg(args, "pane").and_then(|s| match s.to_ascii_lowercase().as_str() {
                "staged" => Some(FilePane::Staged),
                "unstaged" => Some(FilePane::Unstaged),
                _ => None,
            });
            wb.tab = Tab::Changes;
            if wb.select_file_by_path(p, pane) {
                wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.select", p, "ok");
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        match args.to_ascii_lowercase().as_str() {
            "next" | "down" => {
                wb.tab = Tab::Changes;
                wb.move_selection(1);
                return SemanticActEffects::ok();
            }
            "prev" | "up" => {
                wb.tab = Tab::Changes;
                wb.move_selection(-1);
                return SemanticActEffects::ok();
            }
            "staged" => {
                wb.tab = Tab::Changes;
                if wb.switch_pane_horizontal(-1) {
                    return SemanticActEffects::ok();
                }
                return SemanticActEffects::unsupported();
            }
            "unstaged" => {
                wb.tab = Tab::Changes;
                if wb.switch_pane_horizontal(1) {
                    return SemanticActEffects::ok();
                }
                return SemanticActEffects::unsupported();
            }
            _ => {
                let p = args.trim().trim_matches('"').trim_matches('\'');
                wb.tab = Tab::Changes;
                if wb.select_file_by_path(p, None) {
                    return SemanticActEffects::ok();
                }
                return SemanticActEffects::unsupported();
            }
        }
    }

    if verb_eq(verb, "branch.create") {
        let name = parse_kv_arg(args, "name")
            .unwrap_or_else(|| args.trim().trim_matches('"').trim_matches('\''));
        if name.is_empty() {
            return SemanticActEffects::unsupported();
        }
        if wb.create_branch(name) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "branch.create", name, "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "branch.checkout") {
        let target = parse_kv_arg(args, "name").unwrap_or(args.trim());
        if target.is_empty() {
            return SemanticActEffects::unsupported();
        }
        let ok = if let Ok(idx) = target.parse::<usize>() {
            wb.checkout_branch(idx)
        } else {
            wb.checkout_branch_by_name(target)
        };
        if ok {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "branch.checkout", target, "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "branch.merge") {
        let target = parse_kv_arg(args, "name").unwrap_or(args.trim());
        if target.is_empty() {
            return SemanticActEffects::unsupported();
        }
        let ok = if let Ok(idx) = target.parse::<usize>() {
            wb.merge_branch(idx)
        } else {
            wb.merge_branch_by_name(target)
        };
        if ok {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "branch.merge", target, "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "graph.filter") {
        match args.to_ascii_lowercase().as_str() {
            "all" => {
                wb.set_tab(Tab::Graph);
                return dispatch_click(wb, HitTarget::GraphFilterAll);
            }
            "branch" | "active" => {
                wb.set_tab(Tab::Graph);
                return dispatch_click(wb, HitTarget::GraphFilterBranch);
            }
            _ => return SemanticActEffects::unsupported(),
        }
    }

    if verb_eq(verb, "graph.search") {
        wb.set_tab(Tab::Graph);
        if args.is_empty() || args.eq_ignore_ascii_case("clear") {
            wb.set_graph_search("");
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "graph.search", "clear", "ok");
            return SemanticActEffects::ok();
        }
        let q = parse_kv_arg(args, "query")
            .unwrap_or_else(|| args.trim().trim_matches('"').trim_matches('\''));
        wb.set_graph_search(q);
        wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "graph.search", q, "ok");
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "graph.select") {
        wb.set_tab(Tab::Graph);
        if let Some(sha) = parse_kv_arg(args, "sha") {
            if wb.select_commit_by_sha(sha) {
                return SemanticActEffects::ok();
            }
            return SemanticActEffects::unsupported();
        }
        if let Some(row_s) = parse_kv_arg(args, "row") {
            let Ok(row) = row_s.parse::<usize>() else {
                return SemanticActEffects::unsupported();
            };
            if wb.graph_scroll + row >= wb.compute_graph_rows().len() {
                return SemanticActEffects::unsupported();
            }
            return dispatch_click(wb, HitTarget::GraphRow(row));
        }
        match args.to_ascii_lowercase().as_str() {
            "next" | "down" => {
                wb.move_selection(1);
                return SemanticActEffects::ok();
            }
            "prev" | "up" => {
                wb.move_selection(-1);
                return SemanticActEffects::ok();
            }
            _ => {
                if wb.select_commit_by_sha(args) {
                    return SemanticActEffects::ok();
                }
                return SemanticActEffects::unsupported();
            }
        }
    }

    if verb_eq(verb, "graph.scroll") {
        wb.set_tab(Tab::Graph);
        if apply_graph_scroll(wb, args) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "graph.scroll", "graph", args);
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "commit.checkout") {
        if let Some(sha) = parse_kv_arg(args, "sha").or_else(|| {
            if !args.is_empty() {
                Some(args.trim())
            } else {
                None
            }
        }) {
            if !wb.select_commit_by_sha(sha) {
                return SemanticActEffects::unsupported();
            }
        }
        let Some(sha) = wb
            .repo()
            .commits
            .get(wb.selected_commit_idx)
            .map(|c| c.sha.clone())
        else {
            return SemanticActEffects::unsupported();
        };
        if wb.checkout_commit_sha(&sha, None) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "commit.checkout", short_sha(&sha), "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "commit.cherry_pick") {
        if let Some(sha) = parse_kv_arg(args, "sha").or_else(|| {
            if !args.is_empty() {
                Some(args.trim())
            } else {
                None
            }
        }) {
            if !wb.select_commit_by_sha(sha) {
                return SemanticActEffects::unsupported();
            }
        }
        if wb.cherry_pick_selected_commit() {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "commit.cherry_pick", "commit", "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "commit.copy_sha") {
        if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
            return SemanticActEffects::unsupported();
        }
        return dispatch_click(wb, HitTarget::CommitCopySha);
    }

    if verb_eq(verb, "stash.push") {
        if wb.stash_push() {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "stash.push", "wip", "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "stash.pop") {
        let idx = if args.is_empty() {
            0usize
        } else {
            let s = parse_kv_arg(args, "idx").unwrap_or(args.trim());
            let Ok(i) = s.parse::<usize>() else {
                return SemanticActEffects::unsupported();
            };
            i
        };
        if wb.stash_pop(idx) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "stash.pop", &format!("stash@{{{idx}}}"), "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "stash.drop") {
        let idx = if args.is_empty() {
            0usize
        } else {
            let s = parse_kv_arg(args, "idx").unwrap_or(args.trim());
            let Ok(i) = s.parse::<usize>() else {
                return SemanticActEffects::unsupported();
            };
            i
        };
        if wb.stash_drop(idx) {
            wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "stash.drop", &format!("stash@{{{idx}}}"), "ok");
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "scan_home") {
        wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "scan_home", "/home", "requested");
        return SemanticActEffects {
            outcome: SemanticOutcome::Ok,
            scan_home: true,
            save_now: false,
            copied_sha: None,
        };
    }

    if verb_eq(verb, "save") {
        wb.status_msg = String::from("Saved workspace state to /home/.appdata/gitdesk/state.gds");
        wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "save", "state.gds", "requested");
        return SemanticActEffects {
            outcome: SemanticOutcome::Ok,
            scan_home: false,
            save_now: true,
            copied_sha: None,
        };
    }

    if verb_eq(verb, "reset_demo") {
        return dispatch_click(wb, HitTarget::ResetDemo);
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        wb.status_msg = format!("Commands ({}): {}", COMMANDS.len(), verbs);
        wb.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "help",
            "commands",
            &format!("{} verbs", COMMANDS.len()),
        );
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(wb);
        wb.status_msg = format!(
            "Schema v3: gitdesk v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            s.len()
        );
        wb.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "v3",
            &format!("{} bytes", s.len()),
        );
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "status") {
        let repo = wb.repo();
        wb.status_msg = format!(
            "{} ({} @{}) | {} staged, {} unstaged, {} commits, {} stashes",
            repo.name,
            repo.current_branch,
            short_sha(&wb.head_sha()),
            wb.staged_indices().len(),
            wb.unstaged_indices().len(),
            repo.commits.len(),
            repo.stashes.len(),
        );
        wb.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", &wb.repo().name.clone(), "ok");
        return SemanticActEffects::ok();
    }

    wb.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown verb");
    SemanticActEffects::unsupported()
}

/// Dispatch a direct zero-coordinate semantic action (`OP_SEMANTIC_ACT`) against `Workbench`.
pub fn handle_semantic_act(
    wb: &mut Workbench,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticActEffects {
    use self::node_id as id;

    // ---- 0. Root Command/Action Controller (NID_APP_CTL = 1) ----
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(wb, cmd)
            }
            SemanticAction::Invoke => execute_command(wb, "status"),
            SemanticAction::Focus => SemanticActEffects::ok(),
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let ok = match wb.tab {
                    Tab::Changes => apply_diff_scroll(wb, arg),
                    Tab::Graph => apply_graph_scroll(wb, arg),
                    Tab::Branches => {
                        let low = arg.trim().to_ascii_lowercase();
                        match low.as_str() {
                            "up" | "prev" | "dec" | "-1" => {
                                wb.move_selection(-1);
                                true
                            }
                            "down" | "next" | "inc" | "+1" => {
                                wb.move_selection(1);
                                true
                            }
                            _ => false,
                        }
                    }
                };
                if ok {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Toggle | SemanticAction::Select => SemanticActEffects::unsupported(),
        };
    }

    // ---- Global Toolbar ----
    match node_id {
        id::REPO_CYCLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.cycle_repo();
                    SemanticActEffects::ok()
                }
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::BRANCH_BADGE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Branches);
                    SemanticActEffects::ok()
                }
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::TAB_CHANGES => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Changes);
                    SemanticActEffects::ok()
                }
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::TAB_GRAPH => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Graph);
                    SemanticActEffects::ok()
                }
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::TAB_BRANCHES => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    wb.set_tab(Tab::Branches);
                    SemanticActEffects::ok()
                }
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::DIFF_MODE_TOGGLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    wb.toggle_diff_mode();
                    SemanticActEffects::ok()
                }
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            };
        }
        id::QUICK_STASH => {
            return match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::QuickStash),
                SemanticAction::Focus => SemanticActEffects::ok(),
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
        id::STAGED_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let max_s = wb
                    .staged_indices()
                    .len()
                    .saturating_sub(layout::STAGED_VISIBLE_ROWS);
                if apply_scroll_offset(&mut wb.staged_scroll, max_s, 2, arg) {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::UNSTAGED_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let max_u = wb
                    .unstaged_indices()
                    .len()
                    .saturating_sub(layout::UNSTAGED_VISIBLE_ROWS);
                if apply_scroll_offset(&mut wb.unstaged_scroll, max_u, 2, arg) {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::UNSTAGE_ALL => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::UnstageAll),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::STAGE_ALL => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::StageAll),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::PREFIX_FEAT => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitPrefix(0)),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::PREFIX_FIX => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitPrefix(1)),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::PREFIX_REFAC => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitPrefix(2)),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::AMEND_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                dispatch_click(wb, HitTarget::AmendToggle)
            }
            SemanticAction::Focus => SemanticActEffects::ok(),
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
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::DISCARD_SELECTED => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::DiscardSelected),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::DIFF_STAGE_TOGGLE => {
            if wb.selected_path.is_empty() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::DiffStageToggle),
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::DIFF_PREVIEW => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if apply_diff_scroll(wb, arg) {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => {
                wb.focus = FocusField::None;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        n if (id::HUNK_ACTION_BASE..id::HUNK_ACTION_BASE + 8).contains(&n) => {
            let hi = (n - id::HUNK_ACTION_BASE) as usize;
            if wb.selected_path.is_empty() || hi >= wb.selected_hunks().len() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::HunkAction(hi)),
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Scroll(arg) => {
                    let max_s = wb
                        .staged_indices()
                        .len()
                        .saturating_sub(layout::STAGED_VISIBLE_ROWS);
                    if apply_scroll_offset(&mut wb.staged_scroll, max_s, 2, arg) {
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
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
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Scroll(arg) => {
                    let max_u = wb
                        .unstaged_indices()
                        .len()
                        .saturating_sub(layout::UNSTAGED_VISIBLE_ROWS);
                    if apply_scroll_offset(&mut wb.unstaged_scroll, max_u, 2, arg) {
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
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
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::STAGED_SUMMARY | id::DIFF_HEADER_INFO => SemanticActEffects::unsupported(),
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
        id::GRAPH_CANVAS => match action {
            SemanticAction::Command(cmd) => execute_command(wb, cmd),
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if apply_graph_scroll(wb, arg) {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::GRAPH_FILTER_ALL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                dispatch_click(wb, HitTarget::GraphFilterAll)
            }
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::GRAPH_FILTER_BRANCH => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                dispatch_click(wb, HitTarget::GraphFilterBranch)
            }
            SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::GRAPH_SCROLL_UP => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::GraphScrollUp),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::GRAPH_SCROLL_DOWN => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::GraphScrollDown),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::COMMIT_COPY_SHA => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitCopySha),
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::COMMIT_CHERRY_PICK => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitCherryPick),
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::COMMIT_CHECKOUT => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Invoke => dispatch_click(wb, HitTarget::CommitCheckout),
                SemanticAction::Focus => SemanticActEffects::ok(),
                _ => SemanticActEffects::unsupported(),
            }
        }
        id::COMMIT_DIFF_PREVIEW => {
            if wb.repo().commits.get(wb.selected_commit_idx).is_none() {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    if apply_diff_scroll(wb, arg) {
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
                }
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Scroll(arg) => {
                    if apply_graph_scroll(wb, arg) {
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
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
        id::COMMIT_DETAIL_INFO | id::COMMIT_FILES_LIST => {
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
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::STASH_CREATE => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::StashCreate),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::SCAN_HOME => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::ScanHome),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::SAVE_STATE => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::SaveState),
            SemanticAction::Focus => SemanticActEffects::ok(),
            _ => SemanticActEffects::unsupported(),
        },
        id::RESET_DEMO => match action {
            SemanticAction::Invoke => dispatch_click(wb, HitTarget::ResetDemo),
            SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Focus => SemanticActEffects::ok(),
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
                SemanticAction::Focus => SemanticActEffects::ok(),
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
        id::WORKSPACE_TELEMETRY | id::BRANCH_LIST | id::REPO_LIST => {
            SemanticActEffects::unsupported()
        }
        _ => SemanticActEffects::not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, is_alt_f4, LogKind,
        SemanticLogger, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, MOD_ALT_BIT, SCHEMA_JSON_MAX,
        ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, VK_F4,
    };

    const WIN_W: i32 = layout::WIDTH as i32;
    const WIN_H: i32 = layout::HEIGHT as i32;

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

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
    fn semantic_tree_v3_valid_across_all_tabs_and_alternate_states() {
        let mut wb = Workbench::new();

        // 1. Default Changes tab (Split diff, 2 staged, 3 unstaged)
        let t_changes = build_semantic_tree(&wb);
        t_changes.assert_valid_v3(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_changes);

        let ctl = t_changes.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "GitDesk Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let staged_sa = t_changes.find(node_id::STAGED_LIST).unwrap();
        assert_eq!(staged_sa.role, Role::ScrollArea);
        assert_ne!(staged_sa.states & CAP_SCROLL, 0);
        assert_eq!(
            t_changes.find(node_id::STAGED_ROW_BASE).unwrap().parent_id,
            node_id::STAGED_LIST
        );

        let unstaged_sa = t_changes.find(node_id::UNSTAGED_LIST).unwrap();
        assert_eq!(unstaged_sa.role, Role::ScrollArea);
        assert_eq!(
            t_changes.find(node_id::UNSTAGED_ROW_BASE).unwrap().parent_id,
            node_id::UNSTAGED_LIST
        );

        let diff_sa = t_changes.find(node_id::DIFF_PREVIEW).unwrap();
        assert_eq!(diff_sa.role, Role::ScrollArea);
        assert_ne!(diff_sa.states & CAP_SCROLL, 0);
        assert!(t_changes.find(node_id::STATUS_BAR).is_some());
        assert!(t_changes.find(node_id::HUNK_ACTION_BASE).is_some());

        // 2. Alternate Changes state: Unified diff + Amend ON + Staged file selected
        wb.toggle_diff_mode();
        wb.amend_mode = true;
        wb.select_staged_visible(0);
        let t_changes_alt = build_semantic_tree(&wb);
        t_changes_alt.assert_valid_v3(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_changes_alt);
        assert_ne!(
            t_changes_alt.find(node_id::AMEND_TOGGLE).unwrap().states & ST_CHECKED,
            0
        );

        // 3. Clean working tree state (after stashing everything)
        wb.stash_push();
        let t_clean = build_semantic_tree(&wb);
        t_clean.assert_valid_v3(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_clean);
        assert!(t_clean.find(node_id::DIFF_STAGE_TOGGLE).is_none());
        wb.stash_pop(0);

        // 4. Graph tab (default + search filter active)
        wb.set_tab(Tab::Graph);
        let t_graph = build_semantic_tree(&wb);
        t_graph.assert_valid_v3(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_graph);
        let graph_canvas = t_graph.find(node_id::GRAPH_CANVAS).unwrap();
        assert_eq!(graph_canvas.role, Role::Canvas);
        assert_ne!(graph_canvas.states & CAP_COMMAND, 0);
        assert_eq!(
            t_graph.find(node_id::GRAPH_ROW_BASE).unwrap().parent_id,
            node_id::GRAPH_CANVAS
        );
        assert_eq!(
            t_graph.find(node_id::COMMIT_DIFF_PREVIEW).unwrap().role,
            Role::ScrollArea
        );

        wb.set_graph_search("gpu");
        let t_graph_filtered = build_semantic_tree(&wb);
        t_graph_filtered.assert_valid_v3(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_graph_filtered);
        assert!(t_graph_filtered.find(node_id::GRAPH_SEARCH_CLEAR).is_some());

        // 5. Branches tab
        wb.set_tab(Tab::Branches);
        let t_branches = build_semantic_tree(&wb);
        t_branches.assert_valid_v3(WIN_W, WIN_H);
        assert_unique_interactive_labels(&t_branches);
        assert_eq!(
            t_branches.find(node_id::BRANCH_ROW_BASE).unwrap().parent_id,
            node_id::BRANCH_LIST
        );
        assert_eq!(
            t_branches.find(node_id::REPO_CARD_BASE).unwrap().parent_id,
            node_id::REPO_LIST
        );
        assert!(t_branches.find(node_id::WORKSPACE_TELEMETRY).is_some());
        assert!(t_branches.find(node_id::BRANCH_INPUT).is_some());
    }

    #[test]
    fn semantic_act_all_8_variants_scroll_adjust_and_notfound() {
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

        // Scroll & Adjust on DIFF_PREVIEW
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::DIFF_PREVIEW, SemanticAction::Scroll("bottom"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::DIFF_PREVIEW, SemanticAction::Adjust("top"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.diff_scroll, 0);

        // Toggle Amend checkbox
        assert!(!wb.amend_mode);
        assert_eq!(
            handle_semantic_act(&mut wb, node_id::AMEND_TOGGLE, SemanticAction::Toggle).outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.amend_mode);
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

        // Select Graph tab, Scroll/Adjust on GRAPH_CANVAS & COMMIT_DIFF_PREVIEW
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
                node_id::GRAPH_CANVAS,
                SemanticAction::Scroll("down")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                node_id::GRAPH_CANVAS,
                SemanticAction::Scroll("top")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.graph_scroll, 0);
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                node_id::COMMIT_DIFF_PREVIEW,
                SemanticAction::Adjust("bottom")
            )
            .outcome,
            SemanticOutcome::Ok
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
    fn v3_commands_control_full_git_workflow_and_set_value_fallback() {
        let mut wb = Workbench::new();

        // SetValue fallback on NID_APP_CTL -> Command
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::SetValue("status")).outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.status_msg.contains("freemodos-kernel"));

        // Stash push & pop on initial dirty working tree
        let stashes_before = wb.repo().stashes.len();
        assert!(wb.total_dirty_count() > 0);
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("stash.push"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().stashes.len(), stashes_before + 1);
        assert_eq!(wb.total_dirty_count(), 0);
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("stash.pop idx=0")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().stashes.len(), stashes_before);
        assert!(wb.total_dirty_count() > 0);

        // Stage/unstage/hunk/diff mode/commit workflow via NID_APP_CTL commands
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("diff.mode unified")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.diff_mode, DiffMode::Unified);
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("stage all")).outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.unstaged_indices().is_empty());
        assert!(!wb.staged_indices().is_empty());

        let commits_before = wb.repo().commits.len();
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("commit msg=\"feat: command line commit\"")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().commits.len(), commits_before + 1);
        assert_eq!(wb.repo().commits[0].message, "feat: command line commit");

        // Amend command
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("amend on")).outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.amend_mode);
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("commit msg=\"feat: amended commit\" amend=on")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().commits[0].message, "feat: amended commit");

        // Branch create, checkout, merge
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("branch.create name=feat/v3-test")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().current_branch, "feat/v3-test");
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("branch.checkout main")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.repo().current_branch, "main");
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("branch.merge feat/gpu-compositor")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.status_msg.contains("Merged 'feat/gpu-compositor'"));

        // Graph tab commands + GRAPH_CANVAS Command
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("graph.filter branch")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.graph_filter_branch);
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                node_id::GRAPH_CANVAS,
                SemanticAction::Command("graph.filter all")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert!(!wb.graph_filter_branch);
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("graph.search query=merge")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert!(!wb.compute_graph_rows().is_empty());
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("graph.search clear")
            )
            .outcome,
            SemanticOutcome::Ok
        );

        // Select an older commit & cherry-pick into working tree
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("graph.select row=2")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut wb,
                NID_APP_CTL,
                SemanticAction::Command("commit.cherry_pick")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.status_msg.contains("Cherry-picked"));

        // Repo switching + scan_home + save + help + schema
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("repo next")).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.active_repo, 1);
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("repo 0")).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(wb.active_repo, 0);

        let scan_eff =
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("scan_home"));
        assert_eq!(scan_eff.outcome, SemanticOutcome::Ok);
        assert!(scan_eff.scan_home);

        let save_eff = handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("save"));
        assert_eq!(save_eff.outcome, SemanticOutcome::Ok);
        assert!(save_eff.save_now);

        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("help")).outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.status_msg.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command("schema")).outcome,
            SemanticOutcome::Ok
        );
        assert!(wb.status_msg.contains("Schema v3"));

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_verb",
            "tab nonexistent",
            "repo 99",
            "diff.mode hex",
            "amend maybe",
            "commit.prefix chore",
            "graph.filter bogus",
            "branch.create",
            "branch.checkout no-such-branch",
            "stash.pop idx=99",
        ] {
            assert_eq!(
                handle_semantic_act(&mut wb, NID_APP_CTL, SemanticAction::Command(bad)).outcome,
                SemanticOutcome::Unsupported,
                "expected Unsupported for command {:?}",
                bad
            );
        }

        let t_final = build_semantic_tree(&wb);
        t_final.assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_startup_dispatch_bounded_and_redacted() {
        let mut wb = Workbench::new();
        assert!(!wb.sem_log.is_empty());
        assert_eq!(wb.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&wb);
        let mut logger = SemanticLogger::new("gitdesk");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("diff.mode unified")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut wb, nid, act).outcome,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(wb.diff_mode, DiffMode::Unified);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "GitDesk Control");

        assert_logger_bounded_and_redacted(&mut wb.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let wb = Workbench::new();
        let json = schema_json(&wb);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"gitdesk\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_wb)"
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
            tree.assert_valid_v3(WIN_W, WIN_H);
            for n in tree.nodes() {
                if (n.states & ST_INTERACTIVE) != 0
                    && n.id != NID_APP_CTL
                    && n.role != Role::ScrollArea
                    && n.role != Role::Canvas
                {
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
