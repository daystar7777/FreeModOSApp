//! CADStudio Pro — Deterministic pure-integer window layout (`900 x 600` at `(62, 48)`).
//! Shared by BOTH `ui.rs` (rendering + hit-testing) and `semantic.rs` (OS-Native Semantic UI).

use gui_core::Rect;

use crate::engine::{CadTool, InspectorTab};

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const TOOL_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 84, WIN_H - 68 - 26);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(668, 68, WIN_W - 668, WIN_H - 68 - 26);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(84, 68, 668 - 84, WIN_H - 68 - 26);

pub const MAX_VISIBLE_LAYERS: usize = 6;
pub const MAX_VISIBLE_FILES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top toolbar
    NewDoc,
    LoadDxf,
    SaveDxf,
    ExportSvg,
    ExportPdf,
    Undo,
    Redo,
    DelEntity,
    ZoomOut,
    ZoomIn,
    ZoomFit,
    OsnapToggle,
    OrthoToggle,
    GridToggle,

    // Left tool rail
    Tool(usize),
    OsnapEnd,
    OsnapMid,
    OsnapCenter,
    GridStepDown,
    GridStepUp,
    FinishDraft,
    LoadShowcase,

    // Right inspector
    TabLayers,
    TabFiles,
    AddLayer,
    LayerVis(usize),
    LayerLock(usize),
    LayerRow(usize),
    ClearMeasureOrClose,
    AddQuickEntity,
    TextInput,
    FilenameInput,
    InspectorSaveDxf,
    InspectorExportSvg,
    InspectorExportPdf,

    // Files tab
    FilesSaveDxf,
    FilesLoadDxf,
    FilesRefresh,
    FilesExportSvg,
    FilesExportPdf,
    FileRow(usize),

    Viewport,
}

// ============================================================================
// Top Toolbar Rects (`y = 37..63`, `h = 26`, inside `0..900`)
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 36, 26) }
pub fn load_dxf_rect() -> Rect { Rect::from_xywh(45, 37, 58, 26) }
pub fn save_dxf_rect() -> Rect { Rect::from_xywh(106, 37, 62, 26) }
pub fn export_svg_rect() -> Rect { Rect::from_xywh(171, 37, 38, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(212, 37, 38, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(259, 37, 42, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(304, 37, 42, 26) }
pub fn del_rect() -> Rect { Rect::from_xywh(349, 37, 36, 26) }

pub fn zoom_out_rect() -> Rect { Rect::from_xywh(394, 37, 30, 26) }
pub fn zoom_in_rect() -> Rect { Rect::from_xywh(427, 37, 30, 26) }
pub fn zoom_fit_rect() -> Rect { Rect::from_xywh(460, 37, 36, 26) }

pub fn osnap_rect() -> Rect { Rect::from_xywh(505, 37, 56, 26) }
pub fn ortho_rect() -> Rect { Rect::from_xywh(564, 37, 58, 26) }
pub fn grid_rect() -> Rect { Rect::from_xywh(625, 37, 46, 26) }

pub fn coord_hud_rect() -> Rect { Rect::from_xywh(678, 37, 216, 26) }

// ============================================================================
// Left Tool Rail (`x = 0..84`, `y = 68..574`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    Rect::from_xywh(6, 74 + (idx as i32) * 31, 72, 28)
}

pub fn osnap_end_rect() -> Rect { Rect::from_xywh(6, 375, 72, 24) }
pub fn osnap_mid_rect() -> Rect { Rect::from_xywh(6, 402, 72, 24) }
pub fn osnap_cen_rect() -> Rect { Rect::from_xywh(6, 429, 72, 24) }

pub fn grid_step_slider_rect() -> Rect { Rect::from_xywh(6, 455, 72, 20) }
pub fn grid_step_down_rect() -> Rect { Rect::from_xywh(6, 478, 34, 24) }
pub fn grid_step_up_rect() -> Rect { Rect::from_xywh(44, 478, 34, 24) }

pub fn finish_draft_rect() -> Rect { Rect::from_xywh(6, 508, 72, 26) }
pub fn load_showcase_rect() -> Rect { Rect::from_xywh(6, 540, 72, 26) }

// ============================================================================
// Right CAD Inspector (`x = 668..900`, `y = 68..574`)
// ============================================================================

pub fn tab_layers_rect() -> Rect { Rect::from_xywh(674, 74, 128, 26) }
pub fn tab_files_rect() -> Rect { Rect::from_xywh(806, 74, 88, 26) }

// Layers & CAD tab
pub fn add_layer_rect() -> Rect { Rect::from_xywh(822, 106, 72, 22) }

pub fn layers_list_rect() -> Rect {
    Rect::from_xywh(674, 134, 220, (MAX_VISIBLE_LAYERS as i32) * 28 - 4)
}

pub fn layer_vis_rect(row: usize) -> Rect {
    Rect::from_xywh(674, 134 + (row as i32) * 28, 24, 24)
}

pub fn layer_lock_rect(row: usize) -> Rect {
    Rect::from_xywh(701, 134 + (row as i32) * 28, 24, 24)
}

pub fn layer_row_rect(row: usize) -> Rect {
    Rect::from_xywh(728, 134 + (row as i32) * 28, 166, 24)
}

pub fn selected_info_rect() -> Rect { Rect::from_xywh(674, 306, 220, 70) }
pub fn clear_measure_rect() -> Rect { Rect::from_xywh(674, 382, 108, 24) }
pub fn add_quick_entity_rect() -> Rect { Rect::from_xywh(786, 382, 108, 24) }

pub fn text_input_rect() -> Rect { Rect::from_xywh(674, 432, 220, 26) }
pub fn filename_quick_rect() -> Rect { Rect::from_xywh(674, 484, 220, 26) }

pub fn inspector_save_dxf_rect() -> Rect { Rect::from_xywh(674, 518, 72, 26) }
pub fn inspector_export_svg_rect() -> Rect { Rect::from_xywh(750, 518, 68, 26) }
pub fn inspector_export_pdf_rect() -> Rect { Rect::from_xywh(822, 518, 72, 26) }

// Files tab
pub fn files_path_input_rect() -> Rect { Rect::from_xywh(674, 126, 220, 26) }
pub fn files_save_dxf_rect() -> Rect { Rect::from_xywh(674, 158, 72, 26) }
pub fn files_load_dxf_rect() -> Rect { Rect::from_xywh(750, 158, 72, 26) }
pub fn files_refresh_rect() -> Rect { Rect::from_xywh(826, 158, 68, 26) }
pub fn files_export_svg_rect() -> Rect { Rect::from_xywh(674, 190, 108, 26) }
pub fn files_export_pdf_rect() -> Rect { Rect::from_xywh(786, 190, 108, 26) }

pub fn files_list_rect() -> Rect {
    Rect::from_xywh(674, 244, 220, (MAX_VISIBLE_FILES as i32) * 28 - 4)
}

pub fn file_row_rect(row: usize) -> Rect {
    Rect::from_xywh(674, 244 + (row as i32) * 28, 220, 24)
}

/// Deterministic hit-tester matching every rendered control and semantic node.
pub fn hit_ui(
    x: i32,
    y: i32,
    tab: InspectorTab,
    visible_layers: usize,
    visible_files: usize,
) -> Option<UiTarget> {
    // 1. Top Toolbar
    if TOOLBAR_RECT.contains_point(x, y) {
        if new_btn_rect().contains_point(x, y) { return Some(UiTarget::NewDoc); }
        if load_dxf_rect().contains_point(x, y) { return Some(UiTarget::LoadDxf); }
        if save_dxf_rect().contains_point(x, y) { return Some(UiTarget::SaveDxf); }
        if export_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
        if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
        if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
        if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
        if del_rect().contains_point(x, y) { return Some(UiTarget::DelEntity); }
        if zoom_out_rect().contains_point(x, y) { return Some(UiTarget::ZoomOut); }
        if zoom_in_rect().contains_point(x, y) { return Some(UiTarget::ZoomIn); }
        if zoom_fit_rect().contains_point(x, y) { return Some(UiTarget::ZoomFit); }
        if osnap_rect().contains_point(x, y) { return Some(UiTarget::OsnapToggle); }
        if ortho_rect().contains_point(x, y) { return Some(UiTarget::OrthoToggle); }
        if grid_rect().contains_point(x, y) { return Some(UiTarget::GridToggle); }
        return None;
    }

    // 2. Left Tool Rail
    if TOOL_RAIL_RECT.contains_point(x, y) {
        for i in 0..CadTool::ALL.len() {
            if tool_rect(i).contains_point(x, y) {
                return Some(UiTarget::Tool(i));
            }
        }
        if osnap_end_rect().contains_point(x, y) { return Some(UiTarget::OsnapEnd); }
        if osnap_mid_rect().contains_point(x, y) { return Some(UiTarget::OsnapMid); }
        if osnap_cen_rect().contains_point(x, y) { return Some(UiTarget::OsnapCenter); }
        if grid_step_down_rect().contains_point(x, y) { return Some(UiTarget::GridStepDown); }
        if grid_step_up_rect().contains_point(x, y) { return Some(UiTarget::GridStepUp); }
        if finish_draft_rect().contains_point(x, y) { return Some(UiTarget::FinishDraft); }
        if load_showcase_rect().contains_point(x, y) { return Some(UiTarget::LoadShowcase); }
        return None;
    }

    // 3. Right Inspector
    if INSPECTOR_RECT.contains_point(x, y) {
        if tab_layers_rect().contains_point(x, y) { return Some(UiTarget::TabLayers); }
        if tab_files_rect().contains_point(x, y) { return Some(UiTarget::TabFiles); }

        match tab {
            InspectorTab::LayersCad => {
                if add_layer_rect().contains_point(x, y) { return Some(UiTarget::AddLayer); }
                for row in 0..visible_layers.min(MAX_VISIBLE_LAYERS) {
                    if layer_vis_rect(row).contains_point(x, y) { return Some(UiTarget::LayerVis(row)); }
                    if layer_lock_rect(row).contains_point(x, y) { return Some(UiTarget::LayerLock(row)); }
                    if layer_row_rect(row).contains_point(x, y) { return Some(UiTarget::LayerRow(row)); }
                }
                if clear_measure_rect().contains_point(x, y) { return Some(UiTarget::ClearMeasureOrClose); }
                if add_quick_entity_rect().contains_point(x, y) { return Some(UiTarget::AddQuickEntity); }
                if text_input_rect().contains_point(x, y) { return Some(UiTarget::TextInput); }
                if filename_quick_rect().contains_point(x, y) { return Some(UiTarget::FilenameInput); }
                if inspector_save_dxf_rect().contains_point(x, y) { return Some(UiTarget::InspectorSaveDxf); }
                if inspector_export_svg_rect().contains_point(x, y) { return Some(UiTarget::InspectorExportSvg); }
                if inspector_export_pdf_rect().contains_point(x, y) { return Some(UiTarget::InspectorExportPdf); }
            }
            InspectorTab::Files => {
                if files_path_input_rect().contains_point(x, y) { return Some(UiTarget::FilenameInput); }
                if files_save_dxf_rect().contains_point(x, y) { return Some(UiTarget::FilesSaveDxf); }
                if files_load_dxf_rect().contains_point(x, y) { return Some(UiTarget::FilesLoadDxf); }
                if files_refresh_rect().contains_point(x, y) { return Some(UiTarget::FilesRefresh); }
                if files_export_svg_rect().contains_point(x, y) { return Some(UiTarget::FilesExportSvg); }
                if files_export_pdf_rect().contains_point(x, y) { return Some(UiTarget::FilesExportPdf); }
                for row in 0..visible_files.min(MAX_VISIBLE_FILES) {
                    if file_row_rect(row).contains_point(x, y) { return Some(UiTarget::FileRow(row)); }
                }
            }
        }
        return None;
    }

    // 4. Center Blueprint Viewport
    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Viewport);
    }

    None
}
