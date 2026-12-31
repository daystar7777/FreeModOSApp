//! NumPad Pro — Deterministic pure-integer `880 x 580` at `(68, 46)` Soulver/Numi
//! split-column layout shared identically by `ui.rs` and `semantic.rs`.

use gui_core::Rect;

use crate::doc::{PRESET_COUNT, SNIPPET_COUNT};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;

/// Titlebar command-controller region for `NID_APP_CTL` (`id=1`), strictly disjoint from toolbar.
pub fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, 780, 24) }

/// Column-header scroll region for `NID_SHEET_SCROLL` (`Role::ScrollArea`), strictly disjoint
/// from both `SNIPPET_BAR_RECT` and sheet rows (`y >= 125`).
pub fn sheet_scroll_rect() -> Rect { Rect::from_xywh(10, 99, 860, 22) }

pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 34);
pub const SNIPPET_BAR_RECT: Rect = Rect::from_xywh(0, 66, WIN_W, 32);
pub const HEADER_RECT: Rect = Rect::from_xywh(0, 98, WIN_W, 24);
pub const SHEET_RECT: Rect = Rect::from_xywh(0, 122, WIN_W, 384);
pub const BOTTOM_BAR_RECT: Rect = Rect::from_xywh(0, 506, WIN_W, 48);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const SPLIT_X: i32 = 520;
pub const VISIBLE_ROWS: usize = 14;
pub const ROW_H: i32 = 27;
pub const SHEET_TOP_Y: i32 = 124;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Row 1: Top Toolbar
    Preset(usize),
    Undo,
    Redo,
    AddLine,
    ClearSheet,
    CopySelected,
    SaveJson,
    LoadJson,
    ExportMd,
    ExportTxt,
    CssBase,

    // Row 2: Line Tools & Snippets
    DupLine,
    DelLine,
    MoveUp,
    MoveDown,
    Snippet(usize),
    ScrollUp,
    ScrollDown,

    // Split-Column Sheet Rows (0..VISIBLE_ROWS)
    LineExpr(usize),
    LineAns(usize),

    // Bottom Bar
    PathInput,
    CopyAll,
    InsertSum,
}

// ============================================================================
// Row 1: Top Toolbar (`y = 36..62`, `h = 26`, strictly inside `10..870`)
// ============================================================================

const PRESET_X: [i32; PRESET_COUNT] = [10, 66, 134, 202];
const PRESET_W: [i32; PRESET_COUNT] = [52, 64, 64, 56];

pub fn preset_rect(i: usize) -> Rect {
    let idx = i.min(PRESET_COUNT - 1);
    Rect::from_xywh(PRESET_X[idx], 36, PRESET_W[idx], 26)
}

pub fn undo_rect() -> Rect { Rect::from_xywh(270, 36, 48, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(322, 36, 48, 26) }
pub fn add_line_rect() -> Rect { Rect::from_xywh(374, 36, 58, 26) }
pub fn clear_rect() -> Rect { Rect::from_xywh(436, 36, 50, 26) }

pub fn copy_rect() -> Rect { Rect::from_xywh(498, 36, 52, 26) }
pub fn save_rect() -> Rect { Rect::from_xywh(556, 36, 54, 26) }
pub fn load_rect() -> Rect { Rect::from_xywh(614, 36, 54, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(674, 36, 68, 26) }
pub fn export_txt_rect() -> Rect { Rect::from_xywh(746, 36, 72, 26) }
pub fn css_base_rect() -> Rect { Rect::from_xywh(824, 36, 46, 26) }

// ============================================================================
// Row 2: Line Tools & Quick Snippets (`y = 70..94`, `h = 24`, inside `10..870`)
// ============================================================================

pub fn dup_line_rect() -> Rect { Rect::from_xywh(10, 70, 42, 24) }
pub fn del_line_rect() -> Rect { Rect::from_xywh(56, 70, 40, 24) }
pub fn move_up_rect() -> Rect { Rect::from_xywh(100, 70, 32, 24) }
pub fn move_down_rect() -> Rect { Rect::from_xywh(136, 70, 32, 24) }

const SNIP_X: [i32; SNIPPET_COUNT] = [180, 246, 300, 368, 438, 486, 548, 624, 688, 748];
const SNIP_W: [i32; SNIPPET_COUNT] = [62, 50, 64, 66, 44, 58, 72, 60, 56, 48];

pub fn snippet_rect(i: usize) -> Rect {
    let idx = i.min(SNIPPET_COUNT - 1);
    Rect::from_xywh(SNIP_X[idx], 70, SNIP_W[idx], 24)
}

pub fn scroll_up_rect() -> Rect { Rect::from_xywh(804, 70, 31, 24) }
pub fn scroll_down_rect() -> Rect { Rect::from_xywh(839, 70, 31, 24) }

// ============================================================================
// Main Split-Column Sheet (`14` visible rows x `27px`, `y = 124..502`)
// ============================================================================

pub fn line_expr_rect(vis_row: usize) -> Rect {
    let y = SHEET_TOP_Y + (vis_row as i32) * ROW_H + 1;
    Rect::from_xywh(10, y, 506, 25)
}

pub fn line_ans_rect(vis_row: usize) -> Rect {
    let y = SHEET_TOP_Y + (vis_row as i32) * ROW_H + 1;
    Rect::from_xywh(524, y, 346, 25)
}

// ============================================================================
// Bottom Inspector & Path Bar (`y = 515..541`, `h = 26`)
// ============================================================================

pub fn path_input_rect() -> Rect { Rect::from_xywh(10, 515, 310, 26) }
pub fn copy_all_rect() -> Rect { Rect::from_xywh(328, 515, 76, 26) }
pub fn insert_sum_rect() -> Rect { Rect::from_xywh(410, 515, 68, 26) }
pub fn summary_rect() -> Rect { Rect::from_xywh(486, 515, 384, 26) }

/// Deterministic pointer hit-testing matching semantic rects 1:1.
pub fn hit_ui(x: i32, y: i32, visible_line_count: usize) -> Option<UiTarget> {
    for i in 0..PRESET_COUNT {
        if preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::Preset(i));
        }
    }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if add_line_rect().contains_point(x, y) { return Some(UiTarget::AddLine); }
    if clear_rect().contains_point(x, y) { return Some(UiTarget::ClearSheet); }
    if copy_rect().contains_point(x, y) { return Some(UiTarget::CopySelected); }
    if save_rect().contains_point(x, y) { return Some(UiTarget::SaveJson); }
    if load_rect().contains_point(x, y) { return Some(UiTarget::LoadJson); }
    if export_md_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
    if export_txt_rect().contains_point(x, y) { return Some(UiTarget::ExportTxt); }
    if css_base_rect().contains_point(x, y) { return Some(UiTarget::CssBase); }

    if dup_line_rect().contains_point(x, y) { return Some(UiTarget::DupLine); }
    if del_line_rect().contains_point(x, y) { return Some(UiTarget::DelLine); }
    if move_up_rect().contains_point(x, y) { return Some(UiTarget::MoveUp); }
    if move_down_rect().contains_point(x, y) { return Some(UiTarget::MoveDown); }
    for i in 0..SNIPPET_COUNT {
        if snippet_rect(i).contains_point(x, y) {
            return Some(UiTarget::Snippet(i));
        }
    }
    if scroll_up_rect().contains_point(x, y) { return Some(UiTarget::ScrollUp); }
    if scroll_down_rect().contains_point(x, y) { return Some(UiTarget::ScrollDown); }

    let rows = visible_line_count.min(VISIBLE_ROWS);
    for r in 0..rows {
        if line_expr_rect(r).contains_point(x, y) {
            return Some(UiTarget::LineExpr(r));
        }
        if line_ans_rect(r).contains_point(x, y) {
            return Some(UiTarget::LineAns(r));
        }
    }

    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
    if copy_all_rect().contains_point(x, y) { return Some(UiTarget::CopyAll); }
    if insert_sum_rect().contains_point(x, y) { return Some(UiTarget::InsertSum); }
    None
}
