//! Deterministic integer-only geometry & hit-testing for GitDesk (`820 x 556`).
//! Shared between host unit tests and the bare-metal `uitk` renderer.

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 556;
pub const TITLEBAR_H: i32 = 32;

pub const TOOLBAR_Y: i32 = 32;
pub const TOOLBAR_H: i32 = 36;
pub const STATUSBAR_Y: i32 = 528;
pub const STATUSBAR_H: i32 = 28;

pub const STAGED_VISIBLE_ROWS: usize = 4;
pub const UNSTAGED_VISIBLE_ROWS: usize = 5;
pub const DIFF_VISIBLE_ROWS: usize = 20;
pub const DIFF_ROW_H: i32 = 20;

pub const GRAPH_VISIBLE_ROWS: usize = 8;
pub const GRAPH_ROW_H: i32 = 24;
pub const COMMIT_FILES_VISIBLE: usize = 7;
pub const COMMIT_DIFF_VISIBLE: usize = 9;

pub const BRANCH_VISIBLE_ROWS: usize = 6;
pub const STASH_VISIBLE_ROWS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Top toolbar
    RepoCycle,
    BranchBadge,
    TabChanges,
    TabGraph,
    TabBranches,
    DiffModeToggle,
    QuickStash,

    // Changes tab — left column
    UnstageAll,
    StagedRow(usize),
    StagedQuickAction(usize),
    StageAll,
    UnstagedRow(usize),
    UnstagedQuickAction(usize),
    CommitPrefix(usize), // 0 = feat:, 1 = fix:, 2 = refactor:
    AmendToggle,
    CommitInput,
    CommitSubmit,
    DiscardSelected,

    // Changes tab — right diff pane
    DiffStageToggle,
    DiffViewToggle,
    HunkAction(usize),  // hunk_index
    HunkDiscard(usize), // hunk_index
    DiffViewport,

    // Graph tab
    GraphFilterAll,
    GraphFilterBranch,
    GraphSearch,
    GraphSearchClear,
    GraphScrollUp,
    GraphScrollDown,
    GraphRow(usize),
    CommitCopySha,
    CommitCherryPick,
    CommitCheckout,
    CommitFileRow(usize),
    CommitDiffViewport,

    // Branches tab
    BranchInput,
    BranchCreate,
    BranchRow(usize),
    BranchCheckout(usize),
    BranchMerge(usize),
    StashCreate,
    StashPop(usize),
    StashDrop(usize),
    RepoCard(usize),
    ScanHome,
    SaveState,
    ResetDemo,
}

// ---- Root App Control (Semantic v3 NID_APP_CTL) ----

pub const fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIDTH as i32, TITLEBAR_H)
}

// ---- Top Toolbar Rects ----

pub const fn toolbar_rect() -> Rect {
    Rect::from_xywh(1, TOOLBAR_Y, WIDTH as i32 - 2, TOOLBAR_H)
}

pub const fn statusbar_rect() -> Rect {
    Rect::from_xywh(1, STATUSBAR_Y, WIDTH as i32 - 2, STATUSBAR_H - 1)
}

pub const fn repo_btn_rect() -> Rect {
    Rect::from_xywh(10, 38, 174, 24)
}

pub const fn branch_badge_rect() -> Rect {
    Rect::from_xywh(190, 38, 120, 24)
}

pub const fn tab_changes_rect() -> Rect {
    Rect::from_xywh(320, 38, 108, 24)
}

pub const fn tab_graph_rect() -> Rect {
    Rect::from_xywh(432, 38, 96, 24)
}

pub const fn tab_branches_rect() -> Rect {
    Rect::from_xywh(532, 38, 108, 24)
}

pub const fn diff_mode_btn_rect() -> Rect {
    Rect::from_xywh(650, 38, 82, 24)
}

pub const fn quick_stash_btn_rect() -> Rect {
    Rect::from_xywh(738, 38, 72, 24)
}

// ---- Changes Tab Rects ----

pub const fn staged_panel_rect() -> Rect {
    Rect::from_xywh(8, 74, 266, 134)
}

pub const fn unstage_all_btn_rect() -> Rect {
    Rect::from_xywh(194, 77, 74, 18)
}

pub const fn staged_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(12, 100 + (vis_idx as i32) * 26, 258, 24)
}

pub const fn staged_quick_btn_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(246, 102 + (vis_idx as i32) * 26, 20, 20)
}

pub const fn unstaged_panel_rect() -> Rect {
    Rect::from_xywh(8, 214, 266, 174)
}

pub const fn stage_all_btn_rect() -> Rect {
    Rect::from_xywh(202, 217, 66, 18)
}

pub const fn unstaged_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(12, 240 + (vis_idx as i32) * 26, 258, 24)
}

pub const fn unstaged_quick_btn_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(246, 242 + (vis_idx as i32) * 26, 20, 20)
}

pub const fn commit_panel_rect() -> Rect {
    Rect::from_xywh(8, 394, 266, 128)
}

pub const fn commit_prefix_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(74, 397, 40, 18),
        1 => Rect::from_xywh(118, 397, 34, 18),
        _ => Rect::from_xywh(156, 397, 46, 18),
    }
}

pub const fn amend_btn_rect() -> Rect {
    Rect::from_xywh(208, 397, 60, 18)
}

pub const fn commit_input_rect() -> Rect {
    Rect::from_xywh(14, 424, 254, 32)
}

pub const fn commit_submit_rect() -> Rect {
    Rect::from_xywh(14, 486, 176, 28)
}

pub const fn discard_btn_rect() -> Rect {
    Rect::from_xywh(196, 486, 72, 28)
}

pub const fn diff_panel_rect() -> Rect {
    Rect::from_xywh(282, 74, 530, 448)
}

pub const fn diff_header_rect() -> Rect {
    Rect::from_xywh(282, 74, 530, 34)
}

pub const fn diff_stage_toggle_rect() -> Rect {
    Rect::from_xywh(630, 79, 92, 24)
}

pub const fn diff_view_toggle_rect() -> Rect {
    Rect::from_xywh(728, 79, 76, 24)
}

pub const fn diff_viewport_rect() -> Rect {
    Rect::from_xywh(283, 108, 528, 413)
}

pub const fn diff_row_rect(vis_row: usize) -> Rect {
    Rect::from_xywh(284, 112 + (vis_row as i32) * DIFF_ROW_H, 520, DIFF_ROW_H)
}

pub const fn hunk_action_btn_rect(vis_row: usize) -> Rect {
    Rect::from_xywh(702, 113 + (vis_row as i32) * DIFF_ROW_H, 98, 18)
}

pub const fn hunk_discard_btn_rect(vis_row: usize) -> Rect {
    Rect::from_xywh(634, 113 + (vis_row as i32) * DIFF_ROW_H, 62, 18)
}

// ---- Graph Tab Rects ----

pub const fn graph_panel_rect() -> Rect {
    Rect::from_xywh(8, 74, 804, 224)
}

pub const fn graph_filter_all_rect() -> Rect {
    Rect::from_xywh(136, 78, 46, 18)
}

pub const fn graph_filter_branch_rect() -> Rect {
    Rect::from_xywh(186, 78, 110, 18)
}

pub const fn graph_search_rect() -> Rect {
    Rect::from_xywh(306, 77, 240, 20)
}

pub const fn graph_search_clear_rect() -> Rect {
    Rect::from_xywh(550, 78, 46, 18)
}

pub const fn graph_scroll_up_rect() -> Rect {
    Rect::from_xywh(748, 78, 26, 18)
}

pub const fn graph_scroll_down_rect() -> Rect {
    Rect::from_xywh(778, 78, 26, 18)
}

pub const fn graph_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(10, 102 + (vis_idx as i32) * GRAPH_ROW_H, 792, GRAPH_ROW_H)
}

pub const fn commit_detail_panel_rect() -> Rect {
    Rect::from_xywh(8, 304, 804, 218)
}

pub const fn commit_copy_sha_rect() -> Rect {
    Rect::from_xywh(556, 309, 76, 22)
}

pub const fn commit_cherry_rect() -> Rect {
    Rect::from_xywh(638, 309, 86, 22)
}

pub const fn commit_checkout_rect() -> Rect {
    Rect::from_xywh(730, 309, 76, 22)
}

pub const fn commit_files_pane_rect() -> Rect {
    Rect::from_xywh(10, 338, 226, 182)
}

pub const fn commit_file_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(12, 342 + (vis_idx as i32) * 24, 222, 22)
}

pub const fn commit_diff_pane_rect() -> Rect {
    Rect::from_xywh(242, 338, 568, 182)
}

// ---- Branches Tab Rects ----

pub const fn branches_panel_rect() -> Rect {
    Rect::from_xywh(8, 74, 396, 268)
}

pub const fn branch_input_rect() -> Rect {
    Rect::from_xywh(16, 104, 286, 28)
}

pub const fn branch_create_rect() -> Rect {
    Rect::from_xywh(308, 104, 88, 28)
}

pub const fn branch_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(14, 140 + (vis_idx as i32) * 32, 384, 30)
}

pub const fn branch_checkout_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(252, 144 + (vis_idx as i32) * 32, 72, 22)
}

pub const fn branch_merge_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(328, 144 + (vis_idx as i32) * 32, 64, 22)
}

pub const fn stashes_panel_rect() -> Rect {
    Rect::from_xywh(8, 348, 396, 174)
}

pub const fn stash_create_rect() -> Rect {
    Rect::from_xywh(306, 351, 90, 18)
}

pub const fn stash_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(14, 378 + (vis_idx as i32) * 34, 384, 30)
}

pub const fn stash_pop_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(288, 382 + (vis_idx as i32) * 34, 48, 22)
}

pub const fn stash_drop_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(342, 382 + (vis_idx as i32) * 34, 50, 22)
}

pub const fn workspace_panel_rect() -> Rect {
    Rect::from_xywh(412, 74, 400, 448)
}

pub const fn repo_card_rect(idx: usize) -> Rect {
    Rect::from_xywh(422, 106 + (idx as i32) * 64, 380, 58)
}

pub const fn scan_home_rect() -> Rect {
    Rect::from_xywh(422, 302, 126, 28)
}

pub const fn save_state_rect() -> Rect {
    Rect::from_xywh(554, 302, 118, 28)
}

pub const fn reset_demo_rect() -> Rect {
    Rect::from_xywh(678, 302, 124, 28)
}

pub const fn telemetry_box_rect() -> Rect {
    Rect::from_xywh(422, 340, 380, 172)
}
