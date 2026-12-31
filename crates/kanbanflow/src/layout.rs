//! KanbanFlow — Deterministic pure-integer `880 x 580` at `(68, 46)` geometry & hit-testing
//! shared identically by `ui.rs` and `semantic.rs` so every visual control matches its
//! semantic `Rect` with zero overlap and zero clipping.

use gui_core::Rect;

use crate::engine::{BoardDocument, MAX_VISIBLE_PER_COL};
use crate::model::{
    Column, Priority, PriorityFilter, Tag, TagFilter, COLUMN_COUNT, STORY_POINTS, SUBTASK_COUNT,
};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const RIBBON_RECT: Rect = Rect::from_xywh(0, 68, WIN_W, 58);
pub const BOARD_RECT: Rect = Rect::from_xywh(0, 126, 610, 430);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(610, 126, WIN_W - 610, 430);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 24, WIN_W, 24);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    AddCard,
    Undo,
    Redo,
    SaveJson,
    LoadJson,
    ExportMd,
    ExportCsv,
    ExportPdf,
    ReloadDemo,
    SearchInput,
    FilterPriority(usize),
    ResetFilters,

    // Tag Filter Ribbon
    FilterTag(usize),

    // 4-Column Board
    ColAdd(usize),
    CardSlot(usize, usize), // (col_idx, visible_slot)
    ColScrollUp(usize),
    ColScrollDown(usize),

    // Right Card Inspector
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    DupCard,
    DelCard,
    InspTitle,
    InspAssignee,
    InspDueDate,
    InspPriority(usize),
    InspTag(usize),
    InspPoints(usize),
    InspDesc,
    InspSubtask(usize),
}

// ============================================================================
// Root Semantic Command Controller (`NID_APP_CTL = 1`, titlebar strip)
// ============================================================================

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(8, 4, WIN_W - 88, 24)
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`)
// ============================================================================

pub fn add_card_rect() -> Rect { Rect::from_xywh(8, 37, 58, 26) }
pub fn undo_rect() -> Rect { Rect::from_xywh(70, 37, 42, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(115, 37, 42, 26) }

pub fn save_json_rect() -> Rect { Rect::from_xywh(165, 37, 44, 26) }
pub fn load_json_rect() -> Rect { Rect::from_xywh(212, 37, 44, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(264, 37, 36, 26) }
pub fn export_csv_rect() -> Rect { Rect::from_xywh(303, 37, 40, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(346, 37, 40, 26) }
pub fn reload_demo_rect() -> Rect { Rect::from_xywh(394, 37, 48, 26) }

pub fn search_rect() -> Rect { Rect::from_xywh(450, 37, 220, 26) }

pub fn filter_pri_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(678, 37, 36, 26),
        1 => Rect::from_xywh(717, 37, 32, 26),
        _ => Rect::from_xywh(752, 37, 32, 26),
    }
}

pub fn reset_filters_rect() -> Rect { Rect::from_xywh(792, 37, 80, 26) }

// ============================================================================
// Sprint Metrics & Tag Filter Ribbon (`y = 68..126`)
// ============================================================================

pub fn filter_tag_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 98, 36, 22),
        1 => Rect::from_xywh(48, 98, 62, 22),
        2 => Rect::from_xywh(114, 98, 44, 22),
        3 => Rect::from_xywh(162, 98, 34, 22),
        4 => Rect::from_xywh(200, 98, 66, 22),
        _ => Rect::from_xywh(270, 98, 58, 22),
    }
}

pub fn wip_badge_rect() -> Rect { Rect::from_xywh(334, 98, 90, 22) }
pub fn sprint_metrics_rect() -> Rect { Rect::from_xywh(432, 72, 440, 50) }
pub fn sprint_kpi_rect() -> Rect { Rect::from_xywh(436, 74, 180, 46) }
pub fn burndown_rect() -> Rect { Rect::from_xywh(622, 74, 246, 46) }

// ============================================================================
// 4-Column Kanban Board (`x = 8..602`, `y = 130..550`)
// ============================================================================

pub const fn col_x(col: usize) -> i32 {
    8 + (col as i32) * 150
}

pub fn col_panel_rect(col: usize) -> Rect {
    Rect::from_xywh(col_x(col), 130, 144, 420)
}

pub fn col_header_label_rect(col: usize) -> Rect {
    Rect::from_xywh(col_x(col) + 4, 134, 112, 26)
}

pub fn col_add_rect(col: usize) -> Rect {
    Rect::from_xywh(col_x(col) + 118, 136, 22, 22)
}

pub fn card_rect(col: usize, slot: usize) -> Rect {
    Rect::from_xywh(col_x(col) + 4, 166 + (slot as i32) * 89, 136, 83)
}

pub fn col_scroll_up_rect(col: usize) -> Rect {
    Rect::from_xywh(col_x(col) + 4, 524, 36, 20)
}

pub fn col_scroll_dn_rect(col: usize) -> Rect {
    Rect::from_xywh(col_x(col) + 104, 524, 36, 20)
}

pub fn col_page_label_rect(col: usize) -> Rect {
    Rect::from_xywh(col_x(col) + 42, 524, 60, 20)
}

// ============================================================================
// Right Card Inspector (`x = 610..880`, inner `x = 620..870`)
// ============================================================================

pub fn move_left_rect() -> Rect { Rect::from_xywh(620, 158, 39, 24) }
pub fn move_right_rect() -> Rect { Rect::from_xywh(662, 158, 39, 24) }
pub fn move_up_rect() -> Rect { Rect::from_xywh(704, 158, 36, 24) }
pub fn move_down_rect() -> Rect { Rect::from_xywh(743, 158, 36, 24) }
pub fn dup_card_rect() -> Rect { Rect::from_xywh(782, 158, 43, 24) }
pub fn del_card_rect() -> Rect { Rect::from_xywh(828, 158, 42, 24) }

pub fn insp_title_rect() -> Rect { Rect::from_xywh(620, 201, 250, 24) }
pub fn insp_assignee_rect() -> Rect { Rect::from_xywh(620, 242, 123, 24) }
pub fn insp_due_rect() -> Rect { Rect::from_xywh(747, 242, 123, 24) }

pub fn insp_priority_rect(idx: usize) -> Rect {
    Rect::from_xywh(620 + (idx as i32) * 63, 283, 60, 22)
}

pub fn insp_tag_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(620, 322, 54, 22),
        1 => Rect::from_xywh(677, 322, 36, 22),
        2 => Rect::from_xywh(716, 322, 30, 22),
        3 => Rect::from_xywh(749, 322, 64, 22),
        _ => Rect::from_xywh(816, 322, 54, 22),
    }
}

pub fn insp_points_rect(idx: usize) -> Rect {
    Rect::from_xywh(620 + (idx as i32) * 50, 361, 47, 22)
}

pub fn insp_desc_rect() -> Rect { Rect::from_xywh(620, 400, 250, 46) }

pub fn insp_subtask_rect(idx: usize) -> Rect {
    Rect::from_xywh(620, 472 + (idx as i32) * 26, 250, 23)
}

// ============================================================================
// Pointer Hit-Testing
// ============================================================================

pub fn hit_ui(x: i32, y: i32, doc: &BoardDocument) -> Option<UiTarget> {
    if add_card_rect().contains_point(x, y) { return Some(UiTarget::AddCard); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if save_json_rect().contains_point(x, y) { return Some(UiTarget::SaveJson); }
    if load_json_rect().contains_point(x, y) { return Some(UiTarget::LoadJson); }
    if export_md_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
    if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if reload_demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    if search_rect().contains_point(x, y) { return Some(UiTarget::SearchInput); }
    for i in 0..PriorityFilter::ALL_MODES.len() {
        if filter_pri_rect(i).contains_point(x, y) {
            return Some(UiTarget::FilterPriority(i));
        }
    }
    if reset_filters_rect().contains_point(x, y) { return Some(UiTarget::ResetFilters); }

    for i in 0..TagFilter::ALL_MODES.len() {
        if filter_tag_rect(i).contains_point(x, y) {
            return Some(UiTarget::FilterTag(i));
        }
    }

    // 4-Column Board
    for ci in 0..COLUMN_COUNT {
        if col_add_rect(ci).contains_point(x, y) {
            return Some(UiTarget::ColAdd(ci));
        }
        if col_scroll_up_rect(ci).contains_point(x, y) {
            return Some(UiTarget::ColScrollUp(ci));
        }
        if col_scroll_dn_rect(ci).contains_point(x, y) {
            return Some(UiTarget::ColScrollDown(ci));
        }
        let vis_count = doc.visible_ids_in_col(Column::from_index(ci)).len().min(MAX_VISIBLE_PER_COL);
        for slot in 0..vis_count {
            if card_rect(ci, slot).contains_point(x, y) {
                return Some(UiTarget::CardSlot(ci, slot));
            }
        }
    }

    // Right Card Inspector
    if move_left_rect().contains_point(x, y) { return Some(UiTarget::MoveLeft); }
    if move_right_rect().contains_point(x, y) { return Some(UiTarget::MoveRight); }
    if move_up_rect().contains_point(x, y) { return Some(UiTarget::MoveUp); }
    if move_down_rect().contains_point(x, y) { return Some(UiTarget::MoveDown); }
    if dup_card_rect().contains_point(x, y) { return Some(UiTarget::DupCard); }
    if del_card_rect().contains_point(x, y) { return Some(UiTarget::DelCard); }

    if insp_title_rect().contains_point(x, y) { return Some(UiTarget::InspTitle); }
    if insp_assignee_rect().contains_point(x, y) { return Some(UiTarget::InspAssignee); }
    if insp_due_rect().contains_point(x, y) { return Some(UiTarget::InspDueDate); }
    for i in 0..Priority::ALL.len() {
        if insp_priority_rect(i).contains_point(x, y) {
            return Some(UiTarget::InspPriority(i));
        }
    }
    for i in 0..Tag::ALL.len() {
        if insp_tag_rect(i).contains_point(x, y) {
            return Some(UiTarget::InspTag(i));
        }
    }
    for i in 0..STORY_POINTS.len() {
        if insp_points_rect(i).contains_point(x, y) {
            return Some(UiTarget::InspPoints(i));
        }
    }
    if insp_desc_rect().contains_point(x, y) { return Some(UiTarget::InspDesc); }
    for i in 0..SUBTASK_COUNT {
        if insp_subtask_rect(i).contains_point(x, y) {
            return Some(UiTarget::InspSubtask(i));
        }
    }

    None
}
