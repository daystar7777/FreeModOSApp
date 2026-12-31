//! DataPlot — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::data::DATASET_COUNT;
use crate::model::{ChartKind, ColorPalette};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 176, 346);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(176, 68, 516, 346);
pub const CHART_CARD_RECT: Rect = Rect::from_xywh(182, 74, 504, 334);
pub const STATS_PANEL_RECT: Rect = Rect::from_xywh(692, 68, WIN_W - 692, 346);
pub const TABLE_PANEL_RECT: Rect = Rect::from_xywh(0, 414, WIN_W, 140);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const MAX_VISIBLE_TABLE_ROWS: usize = 4;
pub const MAX_VISIBLE_TABLE_COLS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    SaveProj,
    LoadFile,
    PathInput,
    ExportSvg,
    ExportPng,
    ExportPdf,
    ExportCsv,
    Undo,
    Redo,
    GridToggle,
    TrendToggle,
    LabelsToggle,
    Y2Toggle,
    ResetPreset,

    // Left Control Rail
    Dataset(usize),
    ChartMode(usize),
    ColX,
    ColY,
    ColY2,
    Palette(usize),

    // Right Statistics Actions
    NudgeDown,
    NudgeUp,
    SortY,
    SwapXY,
    HistBins,

    // Bottom Data Table
    RowEditor,
    ApplyRow,
    AddRow,
    DelRow,
    ScrollUp,
    ScrollDown,
    TableColHeader(usize),
    TableRow(usize),

    // Center Chart Canvas
    ChartCanvas,
}

// ============================================================================
// Titlebar App Controller (`y = 4..28`, strictly inside `0..32` titlebar)
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, 240, 24) }

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn save_btn_rect() -> Rect { Rect::from_xywh(8, 37, 44, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(56, 37, 44, 26) }
pub fn path_input_rect() -> Rect { Rect::from_xywh(104, 37, 160, 26) }

pub fn export_svg_rect() -> Rect { Rect::from_xywh(276, 37, 42, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(322, 37, 42, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(368, 37, 42, 26) }
pub fn export_csv_rect() -> Rect { Rect::from_xywh(414, 37, 42, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(468, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(516, 37, 44, 26) }

pub fn grid_rect() -> Rect { Rect::from_xywh(572, 37, 50, 26) }
pub fn trend_rect() -> Rect { Rect::from_xywh(626, 37, 56, 26) }
pub fn labels_rect() -> Rect { Rect::from_xywh(686, 37, 56, 26) }

pub fn y2_toggle_rect() -> Rect { Rect::from_xywh(754, 37, 58, 26) }
pub fn reset_btn_rect() -> Rect { Rect::from_xywh(816, 37, 56, 26) }

// ============================================================================
// Left Control Rail (`x = 0..176`, `y = 68..414`)
// ============================================================================

pub fn dataset_rect(i: usize) -> Rect {
    Rect::from_xywh(8, 88 + (i as i32) * 25, 160, 22)
}

pub fn chart_mode_rect(i: usize) -> Rect {
    let col = (i % 2) as i32;
    let row = (i / 2) as i32;
    Rect::from_xywh(8 + col * 82, 206 + row * 26, 78, 23)
}

pub fn col_x_rect() -> Rect { Rect::from_xywh(8, 302, 160, 22) }
pub fn col_y_rect() -> Rect { Rect::from_xywh(8, 327, 160, 22) }
pub fn col_y2_rect() -> Rect { Rect::from_xywh(8, 352, 160, 22) }

pub fn palette_rect(i: usize) -> Rect {
    Rect::from_xywh(8 + (i as i32) * 41, 391, 38, 20)
}

// ============================================================================
// Right Statistics Inspector (`x = 692..880`, `y = 68..414`)
// ============================================================================

pub fn stat_kpi_rect(row: usize, col: usize) -> Rect {
    Rect::from_xywh(700 + (col as i32) * 88, 92 + (row as i32) * 38, 84, 34)
}

pub fn stat_core_sem_rect() -> Rect { Rect::from_xywh(700, 92, 172, 72) }
pub fn stat_spread_sem_rect() -> Rect { Rect::from_xywh(700, 168, 172, 72) }
pub fn reg_card_rect() -> Rect { Rect::from_xywh(700, 246, 172, 94) }

pub fn nudge_down_rect() -> Rect { Rect::from_xywh(700, 362, 54, 22) }
pub fn nudge_up_rect() -> Rect { Rect::from_xywh(758, 362, 54, 22) }
pub fn sort_y_rect() -> Rect { Rect::from_xywh(816, 362, 56, 22) }
pub fn swap_xy_rect() -> Rect { Rect::from_xywh(700, 388, 84, 22) }
pub fn hist_bins_rect() -> Rect { Rect::from_xywh(788, 388, 84, 22) }

// ============================================================================
// Bottom Compact Data-Table Preview & Row Editor (`x = 0..880`, `y = 414..554`)
// ============================================================================

pub fn table_scroll_rect() -> Rect { Rect::from_xywh(8, 419, 154, 22) }
pub fn row_editor_rect() -> Rect { Rect::from_xywh(166, 419, 386, 22) }
pub fn apply_row_rect() -> Rect { Rect::from_xywh(556, 419, 52, 22) }
pub fn add_row_rect() -> Rect { Rect::from_xywh(612, 419, 56, 22) }
pub fn del_row_rect() -> Rect { Rect::from_xywh(672, 419, 62, 22) }
pub fn scroll_up_rect() -> Rect { Rect::from_xywh(740, 419, 62, 22) }
pub fn scroll_down_rect() -> Rect { Rect::from_xywh(806, 419, 66, 22) }

pub fn table_idx_hdr_rect() -> Rect { Rect::from_xywh(8, 445, 36, 18) }

pub fn table_col_hdr_rect(col: usize, visible_cols: usize) -> Rect {
    let n = visible_cols.clamp(1, MAX_VISIBLE_TABLE_COLS) as i32;
    let total_w = 826;
    let x0 = 46 + ((col as i32) * total_w) / n;
    let x1 = 46 + (((col as i32) + 1) * total_w) / n - 2;
    Rect::new(x0, 445, x1.max(x0 + 8), 463)
}

pub fn table_row_rect(slot: usize) -> Rect {
    Rect::from_xywh(8, 466 + (slot as i32) * 21, 864, 20)
}

/// Deterministic hit-test across all interactive UI regions.
pub fn hit_ui(x: i32, y: i32, visible_cols: usize, visible_rows: usize) -> Option<UiTarget> {
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadFile); }
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
    if export_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
    if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if grid_rect().contains_point(x, y) { return Some(UiTarget::GridToggle); }
    if trend_rect().contains_point(x, y) { return Some(UiTarget::TrendToggle); }
    if labels_rect().contains_point(x, y) { return Some(UiTarget::LabelsToggle); }
    if y2_toggle_rect().contains_point(x, y) { return Some(UiTarget::Y2Toggle); }
    if reset_btn_rect().contains_point(x, y) { return Some(UiTarget::ResetPreset); }

    for i in 0..DATASET_COUNT {
        if dataset_rect(i).contains_point(x, y) {
            return Some(UiTarget::Dataset(i));
        }
    }
    for i in 0..ChartKind::ALL.len() {
        if chart_mode_rect(i).contains_point(x, y) {
            return Some(UiTarget::ChartMode(i));
        }
    }
    if col_x_rect().contains_point(x, y) { return Some(UiTarget::ColX); }
    if col_y_rect().contains_point(x, y) { return Some(UiTarget::ColY); }
    if col_y2_rect().contains_point(x, y) { return Some(UiTarget::ColY2); }
    for i in 0..ColorPalette::ALL.len() {
        if palette_rect(i).contains_point(x, y) {
            return Some(UiTarget::Palette(i));
        }
    }

    if nudge_down_rect().contains_point(x, y) { return Some(UiTarget::NudgeDown); }
    if nudge_up_rect().contains_point(x, y) { return Some(UiTarget::NudgeUp); }
    if sort_y_rect().contains_point(x, y) { return Some(UiTarget::SortY); }
    if swap_xy_rect().contains_point(x, y) { return Some(UiTarget::SwapXY); }
    if hist_bins_rect().contains_point(x, y) { return Some(UiTarget::HistBins); }

    if row_editor_rect().contains_point(x, y) { return Some(UiTarget::RowEditor); }
    if apply_row_rect().contains_point(x, y) { return Some(UiTarget::ApplyRow); }
    if add_row_rect().contains_point(x, y) { return Some(UiTarget::AddRow); }
    if del_row_rect().contains_point(x, y) { return Some(UiTarget::DelRow); }
    if scroll_up_rect().contains_point(x, y) { return Some(UiTarget::ScrollUp); }
    if scroll_down_rect().contains_point(x, y) { return Some(UiTarget::ScrollDown); }

    let vc = visible_cols.min(MAX_VISIBLE_TABLE_COLS);
    for c in 0..vc {
        if table_col_hdr_rect(c, vc).contains_point(x, y) {
            return Some(UiTarget::TableColHeader(c));
        }
    }
    let vr = visible_rows.min(MAX_VISIBLE_TABLE_ROWS);
    for r in 0..vr {
        if table_row_rect(r).contains_point(x, y) {
            return Some(UiTarget::TableRow(r));
        }
    }
    if CHART_CARD_RECT.contains_point(x, y) {
        return Some(UiTarget::ChartCanvas);
    }
    None
}
