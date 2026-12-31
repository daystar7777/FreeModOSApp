//! Deterministic integer-only geometry & hit-testing for DiffMerge Studio (`840 x 580`).
//! Shared between host tests, semantic tree, and bare-metal `uitk` renderer.

use gui_core::Rect;

pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;
pub const WIDTH: u32 = 840;
pub const HEIGHT: u32 = 580;
pub const TITLEBAR_H: i32 = 32;

pub const TOOLBAR_Y: i32 = 32;
pub const TOOLBAR_H: i32 = 36;
pub const SUBBAR_Y: i32 = 68;
pub const SUBBAR_H: i32 = 34;

pub const MAIN_Y: i32 = 106;
pub const MAIN_H: i32 = 396;
pub const PANE_HDR_H: i32 = 26;
pub const VIEWPORT_Y: i32 = MAIN_Y + PANE_HDR_H; // 132
pub const VIEWPORT_H: i32 = MAIN_H - PANE_HDR_H; // 370

pub const DIFF_ROW_H: i32 = 20;
pub const DIFF_VISIBLE_ROWS: usize = 18;
pub const DIFF_ROWS_TOP: i32 = VIEWPORT_Y + 4; // 136

pub const HUNK_BAR_Y: i32 = 506;
pub const HUNK_BAR_H: i32 = 40;
pub const MAX_VISIBLE_HUNK_CARDS: usize = 5;

pub const STATUSBAR_Y: i32 = 550;
pub const STATUSBAR_H: i32 = 29;

pub const LEFT_PANE_X: i32 = 8;
pub const LEFT_PANE_W: i32 = 396;
pub const GUTTER_MID_X: i32 = LEFT_PANE_X + LEFT_PANE_W; // 404
pub const GUTTER_MID_W: i32 = 16;
pub const RIGHT_PANE_X: i32 = GUTTER_MID_X + GUTTER_MID_W; // 420
pub const RIGHT_PANE_W: i32 = 394; // right edge = 814

pub const MINIMAP_X: i32 = 818;
pub const MINIMAP_W: i32 = 14; // right edge = 832

pub const LINE_NO_W: i32 = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Row 1: Main toolbar
    TabSideBySide,
    TabUnified,
    PrevHunk,
    NextHunk,
    CopyLeftToRight,
    CopyRightToLeft,
    SwapSides,
    ToggleIgnoreSpace,
    LoadHome,
    SaveRight,

    // Row 2: Presets & Undo
    PresetRust,
    PresetConfig,
    PresetHome,
    UndoMerge,

    // Main diff viewport & minimap
    SideRow(usize),
    UnifiedRow(usize),
    CenterMergeL2R(usize),
    Minimap,

    // Bottom Hunk navigator strip
    HunkCard(usize), // visible slot index 0..MAX_VISIBLE_HUNK_CARDS
}

// ---- Structural Bars ----

pub const fn app_control_rect() -> Rect {
    Rect::from_xywh(1, 1, WIDTH as i32 - 2, TITLEBAR_H - 2)
}

pub const fn toolbar_rect() -> Rect {
    Rect::from_xywh(1, TOOLBAR_Y, WIDTH as i32 - 2, TOOLBAR_H)
}

pub const fn subbar_rect() -> Rect {
    Rect::from_xywh(1, SUBBAR_Y, WIDTH as i32 - 2, SUBBAR_H)
}

pub const fn statusbar_rect() -> Rect {
    Rect::from_xywh(1, STATUSBAR_Y, WIDTH as i32 - 2, STATUSBAR_H)
}

// ---- Row 1: Main Toolbar Controls ----

pub const fn tab_side_by_side_rect() -> Rect {
    Rect::from_xywh(8, 38, 92, 24)
}

pub const fn tab_unified_rect() -> Rect {
    Rect::from_xywh(102, 38, 98, 24)
}

pub const fn btn_prev_hunk_rect() -> Rect {
    Rect::from_xywh(208, 38, 72, 24)
}

pub const fn btn_next_hunk_rect() -> Rect {
    Rect::from_xywh(284, 38, 72, 24)
}

pub const fn btn_copy_l2r_rect() -> Rect {
    Rect::from_xywh(364, 38, 70, 24)
}

pub const fn btn_copy_r2l_rect() -> Rect {
    Rect::from_xywh(438, 38, 70, 24)
}

pub const fn btn_swap_rect() -> Rect {
    Rect::from_xywh(512, 38, 44, 24)
}

pub const fn chk_ignore_ws_rect() -> Rect {
    Rect::from_xywh(565, 38, 108, 24)
}

pub const fn btn_load_home_rect() -> Rect {
    Rect::from_xywh(678, 38, 74, 24)
}

pub const fn btn_save_right_rect() -> Rect {
    Rect::from_xywh(756, 38, 76, 24)
}

// ---- Row 2: Presets & Summary Badges ----

pub const fn preset_rust_rect() -> Rect {
    Rect::from_xywh(8, 73, 96, 24)
}

pub const fn preset_config_rect() -> Rect {
    Rect::from_xywh(108, 73, 86, 24)
}

pub const fn preset_home_rect() -> Rect {
    Rect::from_xywh(198, 73, 104, 24)
}

pub const fn btn_undo_rect() -> Rect {
    Rect::from_xywh(308, 73, 50, 24)
}

pub const fn badge_added_rect() -> Rect {
    Rect::from_xywh(378, 74, 76, 22)
}

pub const fn badge_removed_rect() -> Rect {
    Rect::from_xywh(458, 74, 82, 22)
}

pub const fn badge_changed_rect() -> Rect {
    Rect::from_xywh(544, 74, 82, 22)
}

pub const fn badge_equal_rect() -> Rect {
    Rect::from_xywh(630, 74, 74, 22)
}

pub const fn badge_hunk_rect() -> Rect {
    Rect::from_xywh(710, 73, 122, 24)
}

pub const fn summary_group_rect() -> Rect {
    Rect::from_xywh(378, 73, 454, 24)
}

// ---- Main Diff Panel ----

pub const fn diff_panel_rect() -> Rect {
    Rect::from_xywh(LEFT_PANE_X, MAIN_Y, LEFT_PANE_W + GUTTER_MID_W + RIGHT_PANE_W, MAIN_H)
}

pub const fn left_header_rect() -> Rect {
    Rect::from_xywh(LEFT_PANE_X, MAIN_Y, LEFT_PANE_W, PANE_HDR_H)
}

pub const fn mid_gutter_header_rect() -> Rect {
    Rect::from_xywh(GUTTER_MID_X, MAIN_Y, GUTTER_MID_W, PANE_HDR_H)
}

pub const fn right_header_rect() -> Rect {
    Rect::from_xywh(RIGHT_PANE_X, MAIN_Y, RIGHT_PANE_W, PANE_HDR_H)
}

pub const fn unified_header_rect() -> Rect {
    Rect::from_xywh(LEFT_PANE_X, MAIN_Y, LEFT_PANE_W + GUTTER_MID_W + RIGHT_PANE_W, PANE_HDR_H)
}

pub const fn left_doc_rect() -> Rect {
    Rect::from_xywh(LEFT_PANE_X + 1, VIEWPORT_Y, LEFT_PANE_W - 1, VIEWPORT_H - 1)
}

pub const fn mid_gutter_rect() -> Rect {
    Rect::from_xywh(GUTTER_MID_X, VIEWPORT_Y, GUTTER_MID_W, VIEWPORT_H - 1)
}

pub const fn right_doc_rect() -> Rect {
    Rect::from_xywh(RIGHT_PANE_X, VIEWPORT_Y, RIGHT_PANE_W - 1, VIEWPORT_H - 1)
}

pub const fn unified_doc_rect() -> Rect {
    Rect::from_xywh(
        LEFT_PANE_X + 1,
        VIEWPORT_Y,
        LEFT_PANE_W + GUTTER_MID_W + RIGHT_PANE_W - 2,
        VIEWPORT_H - 1,
    )
}

pub const fn side_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(
        LEFT_PANE_X + 1,
        DIFF_ROWS_TOP + (vis_idx as i32) * DIFF_ROW_H,
        LEFT_PANE_W + GUTTER_MID_W + RIGHT_PANE_W - 2,
        DIFF_ROW_H,
    )
}

pub const fn mid_gutter_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(
        GUTTER_MID_X,
        DIFF_ROWS_TOP + (vis_idx as i32) * DIFF_ROW_H,
        GUTTER_MID_W,
        DIFF_ROW_H,
    )
}

pub const fn minimap_rect() -> Rect {
    Rect::from_xywh(MINIMAP_X, MAIN_Y, MINIMAP_W, MAIN_H)
}

// ---- Hunk Navigator Bar ----

pub const fn hunk_bar_rect() -> Rect {
    Rect::from_xywh(8, HUNK_BAR_Y, 824, HUNK_BAR_H)
}

pub const fn hunk_bar_label_rect() -> Rect {
    Rect::from_xywh(14, HUNK_BAR_Y + 8, 52, 24)
}

pub const fn hunk_card_rect(slot: usize) -> Rect {
    Rect::from_xywh(70 + (slot as i32) * 150, HUNK_BAR_Y + 6, 144, 28)
}

pub const fn hunk_identical_banner_rect() -> Rect {
    Rect::from_xywh(70, HUNK_BAR_Y + 6, 754, 28)
}
