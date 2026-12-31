//! Exact pixel layout geometry and hit-testing for FocusTimer (`880x580` at `(68, 46)`).
//! Every interactive widget and semantic node occupies a strictly in-bounds, pairwise
//! non-overlapping `Rect`.

use gui_core::Rect;

use crate::model::{HEATMAP_WEEKS, PROJECT_COUNT};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;

/// Reserved root `NID_APP_CTL` (`id=1`) semantic command controller rect in the titlebar band
/// (strictly in-bounds and disjoint from caption buttons and toolbar controls).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(10, 4, 780, 24);

// Major regions
pub const TOOLBAR_RECT: Rect = Rect::new(1, TITLEBAR_H, WIN_W - 1, 68);
pub const STATUS_RECT: Rect = Rect::new(1, 554, WIN_W - 1, WIN_H - 1);

// Left column cards
pub const POMO_CARD_RECT: Rect = Rect::new(10, 76, 380, 430);
pub const GOAL_CARD_RECT: Rect = Rect::new(10, 438, 380, 546);

// Ring visual center and radii (inside POMO_CARD_RECT)
pub const RING_CX: i32 = 195;
pub const RING_CY: i32 = 215;
pub const RING_R_IN: i32 = 67;
pub const RING_R_OUT: i32 = 79;
pub const RING_R_TICK: i32 = 87;

// Right column cards
pub const HEATMAP_CARD_RECT: Rect = Rect::new(390, 142, 692, 292);
pub const WEEKBAR_CARD_RECT: Rect = Rect::new(700, 142, 870, 292);
pub const PROJECTS_CARD_RECT: Rect = Rect::new(390, 300, 870, 428);
pub const SESSIONS_CARD_RECT: Rect = Rect::new(390, 436, 870, 546);

// Visible recent session rows
pub const VISIBLE_SESSION_ROWS: usize = 4;

// Heatmap grid parameters (12 cols x 7 rows)
pub const HM_GRID_X: i32 = 432;
pub const HM_GRID_Y: i32 = 170;
pub const HM_CELL_W: i32 = 17;
pub const HM_CELL_H: i32 = 11;
pub const HM_STEP_X: i32 = 21;
pub const HM_STEP_Y: i32 = 14;

// ============================================================================
// Exact non-overlapping widget rectangles
// ============================================================================

// Toolbar buttons (y = 37..63, h = 26)
pub const fn save_btn_rect() -> Rect { Rect::from_xywh(10, 37, 58, 26) }
pub const fn load_btn_rect() -> Rect { Rect::from_xywh(72, 37, 58, 26) }
pub const fn demo_btn_rect() -> Rect { Rect::from_xywh(134, 37, 58, 26) }
pub const fn undo_btn_rect() -> Rect { Rect::from_xywh(206, 37, 56, 26) }
pub const fn redo_btn_rect() -> Rect { Rect::from_xywh(266, 37, 56, 26) }
pub const fn quick_15_rect() -> Rect { Rect::from_xywh(336, 37, 56, 26) }
pub const fn quick_25_rect() -> Rect { Rect::from_xywh(396, 37, 56, 26) }
pub const fn export_csv_rect() -> Rect { Rect::from_xywh(466, 37, 64, 26) }
pub const fn export_md_rect() -> Rect { Rect::from_xywh(534, 37, 64, 26) }
pub const fn export_pdf_rect() -> Rect { Rect::from_xywh(602, 37, 64, 26) }
pub const fn header_streak_rect() -> Rect { Rect::from_xywh(676, 37, 194, 26) }

// Pomodoro card controls
pub const fn mode_tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(20, 86, 84, 26),
        1 => Rect::from_xywh(108, 86, 84, 26),
        2 => Rect::from_xywh(196, 86, 84, 26),
        _ => Rect::from_xywh(284, 86, 86, 26),
    }
}

pub const fn timer_display_rect() -> Rect { Rect::from_xywh(105, 165, 180, 100) }
pub const fn duration_slider_rect() -> Rect { Rect::from_xywh(20, 302, 350, 14) }
pub const fn dur_minus_rect() -> Rect { Rect::from_xywh(20, 318, 56, 30) }
pub const fn start_pause_rect() -> Rect { Rect::from_xywh(82, 318, 148, 30) }
pub const fn reset_btn_rect() -> Rect { Rect::from_xywh(236, 318, 72, 30) }
pub const fn dur_plus_rect() -> Rect { Rect::from_xywh(314, 318, 56, 30) }
pub const fn complete_log_rect() -> Rect { Rect::from_xywh(20, 354, 350, 30) }
pub const fn task_input_rect() -> Rect { Rect::from_xywh(62, 392, 308, 28) }

// Daily goal card controls
pub const fn goal_label_rect() -> Rect { Rect::from_xywh(22, 446, 264, 24) }
pub const fn goal_minus_rect() -> Rect { Rect::from_xywh(294, 446, 34, 24) }
pub const fn goal_plus_rect() -> Rect { Rect::from_xywh(334, 446, 34, 24) }
pub const fn goal_bar_rect() -> Rect { Rect::from_xywh(22, 478, 346, 18) }

// Top right 4 KPI cards (y = 76..134, h = 58)
pub const fn kpi_card_rect(idx: usize) -> Rect {
    let x = 390 + (idx as i32) * 122;
    Rect::from_xywh(x, 76, 114, 58)
}

// 12-week heatmap column rects & individual cell rects
pub const fn heatmap_col_rect(col: usize) -> Rect {
    let x = HM_GRID_X + (col as i32) * HM_STEP_X;
    let h = 7 * HM_STEP_Y - (HM_STEP_Y - HM_CELL_H);
    Rect::from_xywh(x, HM_GRID_Y, HM_CELL_W, h)
}

pub const fn heatmap_cell_rect(col: usize, row: usize) -> Rect {
    let x = HM_GRID_X + (col as i32) * HM_STEP_X;
    let y = HM_GRID_Y + (row as i32) * HM_STEP_Y;
    Rect::from_xywh(x, y, HM_CELL_W, HM_CELL_H)
}

pub const fn heatmap_info_rect() -> Rect { Rect::from_xywh(400, 270, 284, 18) }

// 7-day breakdown bar buttons
pub const fn weekbar_rect(day_offset: usize) -> Rect {
    let x = 711 + (day_offset as i32) * 22;
    Rect::from_xywh(x, 172, 16, 94)
}

// 5 Project rows
pub const fn project_row_rect(idx: usize) -> Rect {
    Rect::from_xywh(398, 326 + (idx as i32) * 19, 464, 18)
}

// Recent sessions card header controls & 4 visible rows
pub const fn sessions_scroll_rect() -> Rect { Rect::from_xywh(398, 442, 272, 20) }
pub const fn sess_prev_rect() -> Rect { Rect::from_xywh(676, 442, 44, 20) }
pub const fn sess_next_rect() -> Rect { Rect::from_xywh(724, 442, 44, 20) }
pub const fn del_last_rect() -> Rect { Rect::from_xywh(772, 442, 90, 20) }

pub const fn session_row_rect(vis_row: usize) -> Rect {
    Rect::from_xywh(398, 466 + (vis_row as i32) * 19, 464, 18)
}

// Status bar label
pub const fn status_label_rect() -> Rect { Rect::from_xywh(8, 556, 864, 20) }

/// Interactive UI click/hover targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    SaveHistory,
    LoadHistory,
    ReloadDemo,
    Undo,
    Redo,
    QuickLog15,
    QuickLog25,
    ExportCsv,
    ExportMd,
    ExportPdf,
    ModeTab(usize),
    DurMinus,
    StartPause,
    ResetTimer,
    DurPlus,
    CompleteLog,
    TaskInput,
    GoalMinus,
    GoalPlus,
    HeatmapDay(usize),
    WeekBar(usize),
    ProjectRow(usize),
    SessPrev,
    SessNext,
    DelLast,
    SessionRow(usize),
}

/// Hit-test window-local `(x, y)` against all interactive targets.
pub fn hit_ui(x: i32, y: i32, visible_sessions: usize) -> Option<UiTarget> {
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveHistory); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadHistory); }
    if demo_btn_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    if undo_btn_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_btn_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if quick_15_rect().contains_point(x, y) { return Some(UiTarget::QuickLog15); }
    if quick_25_rect().contains_point(x, y) { return Some(UiTarget::QuickLog25); }
    if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
    if export_md_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }

    for i in 0..4 {
        if mode_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::ModeTab(i));
        }
    }
    if dur_minus_rect().contains_point(x, y) { return Some(UiTarget::DurMinus); }
    if start_pause_rect().contains_point(x, y) { return Some(UiTarget::StartPause); }
    if reset_btn_rect().contains_point(x, y) { return Some(UiTarget::ResetTimer); }
    if dur_plus_rect().contains_point(x, y) { return Some(UiTarget::DurPlus); }
    if complete_log_rect().contains_point(x, y) { return Some(UiTarget::CompleteLog); }
    if task_input_rect().contains_point(x, y) { return Some(UiTarget::TaskInput); }

    if goal_minus_rect().contains_point(x, y) { return Some(UiTarget::GoalMinus); }
    if goal_plus_rect().contains_point(x, y) { return Some(UiTarget::GoalPlus); }

    for col in 0..HEATMAP_WEEKS {
        if heatmap_col_rect(col).contains_point(x, y) {
            for row in 0..7 {
                if heatmap_cell_rect(col, row).contains_point(x, y) {
                    return Some(UiTarget::HeatmapDay(col * 7 + row));
                }
            }
            // Clicked vertical gap inside column -> snap to nearest row
            let row = ((y - HM_GRID_Y) / HM_STEP_Y).clamp(0, 6) as usize;
            return Some(UiTarget::HeatmapDay(col * 7 + row));
        }
    }

    for i in 0..7 {
        if weekbar_rect(i).contains_point(x, y) {
            return Some(UiTarget::WeekBar(i));
        }
    }

    for i in 0..PROJECT_COUNT {
        if project_row_rect(i).contains_point(x, y) {
            return Some(UiTarget::ProjectRow(i));
        }
    }

    if sess_prev_rect().contains_point(x, y) { return Some(UiTarget::SessPrev); }
    if sess_next_rect().contains_point(x, y) { return Some(UiTarget::SessNext); }
    if del_last_rect().contains_point(x, y) { return Some(UiTarget::DelLast); }

    let rows = visible_sessions.min(VISIBLE_SESSION_ROWS);
    for r in 0..rows {
        if session_row_rect(r).contains_point(x, y) {
            return Some(UiTarget::SessionRow(r));
        }
    }

    None
}
