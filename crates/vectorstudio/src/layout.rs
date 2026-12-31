//! VectorStudio Pro — Deterministic pure-integer window layout (`900 x 600` at `(62, 48)`).
//! Shared by BOTH `ui.rs` (rendering + hit-testing) and `semantic.rs` (OS-Native Semantic UI).

use gui_core::Rect;

use crate::engine::{AlignKind, InspectorTab, SWATCH_COUNT, Tool};
use crate::raster::ViewXform;

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const TOOL_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 76, WIN_H - 68 - 26);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(684, 68, WIN_W - 684, WIN_H - 68 - 26);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(76, 68, 684 - 76, WIN_H - 68 - 26);

pub const MAX_VISIBLE_LAYERS: usize = 4;
pub const MAX_VISIBLE_SHAPES: usize = 4;
pub const MAX_VISIBLE_FILES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    NewDoc,
    OpenHome,
    SaveSvg,
    ExportPng,
    ExportPdf,
    Undo,
    Redo,
    Dup,
    Del,
    Front,
    Back,
    Align(usize),
    Rot15,
    ScaleDown,
    ScaleUp,
    SnapToggle,
    HandlesToggle,

    Tool(usize),
    FillSwatch(usize),
    GradToggle,
    StrokeSwatch(usize),
    StrokeWidthDown,
    StrokeWidthUp,
    ArtboardTheme,
    StarPolyMode,

    TabLayers,
    TabFiles,
    AddLayer,
    LayerVis(usize),
    LayerRow(usize),
    ShapeScrollUp,
    ShapeScrollDown,
    ShapeRow(usize),
    OpacityDown,
    OpacityUp,
    PropGradToggle,
    PropGradAngle,
    TextInput,
    FinishPenOrAdd,
    FilenameInput,

    FilesSave,
    FilesLoad,
    FilesRefresh,
    FilesExportPng,
    FilesExportPdf,
    FileRow(usize),

    Viewport,
}

// ============================================================================
// Root App Control & Top Toolbar Rects (`y = 37..63`, `h = 26`, strictly inside `0..900`)
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 36, 26) }
pub fn open_btn_rect() -> Rect { Rect::from_xywh(45, 37, 42, 26) }
pub fn save_svg_rect() -> Rect { Rect::from_xywh(90, 37, 66, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(159, 37, 38, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(200, 37, 38, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(246, 37, 42, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(291, 37, 42, 26) }
pub fn dup_rect() -> Rect { Rect::from_xywh(336, 37, 36, 26) }
pub fn del_rect() -> Rect { Rect::from_xywh(375, 37, 34, 26) }

pub fn front_rect() -> Rect { Rect::from_xywh(417, 37, 44, 26) }
pub fn back_rect() -> Rect { Rect::from_xywh(464, 37, 42, 26) }

pub fn align_rect(idx: usize) -> Rect {
    Rect::from_xywh(514 + (idx as i32) * 26, 37, 24, 26)
}

pub fn rot15_rect() -> Rect { Rect::from_xywh(676, 37, 48, 26) }
pub fn scale_down_rect() -> Rect { Rect::from_xywh(727, 37, 24, 26) }
pub fn scale_up_rect() -> Rect { Rect::from_xywh(753, 37, 24, 26) }

pub fn snap_rect() -> Rect { Rect::from_xywh(785, 37, 50, 26) }
pub fn handles_rect() -> Rect { Rect::from_xywh(838, 37, 56, 26) }

// ============================================================================
// Left Tool Strip (`x = 0..76`, `y = 68..574`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 34, 76 + row * 36, 30, 32)
}

pub fn fill_swatch_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 34, 242 + row * 20, 30, 16)
}

pub fn grad_toggle_rect() -> Rect { Rect::from_xywh(6, 326, 64, 24) }

pub fn stroke_swatch_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 34, 372 + row * 20, 30, 16)
}

pub fn stroke_w_slider_rect() -> Rect { Rect::from_xywh(6, 454, 64, 18) }
pub fn stroke_w_down_rect() -> Rect { Rect::from_xywh(6, 474, 30, 24) }
pub fn stroke_w_up_rect() -> Rect { Rect::from_xywh(40, 474, 30, 24) }
pub fn artboard_theme_rect() -> Rect { Rect::from_xywh(6, 506, 64, 24) }
pub fn star_poly_mode_rect() -> Rect { Rect::from_xywh(6, 536, 64, 24) }

// ============================================================================
// Right Inspector Sidebar (`x = 684..900`, `y = 68..574`)
// ============================================================================

pub fn tab_layers_rect() -> Rect { Rect::from_xywh(690, 74, 118, 26) }
pub fn tab_files_rect() -> Rect { Rect::from_xywh(812, 74, 82, 26) }

// Tab 0: Layers & Style
pub fn layers_header_rect() -> Rect { Rect::from_xywh(690, 106, 128, 22) }
pub fn add_layer_rect() -> Rect { Rect::from_xywh(822, 106, 72, 22) }

pub fn layer_vis_rect(row: usize) -> Rect {
    Rect::from_xywh(690, 132 + (row as i32) * 26, 26, 22)
}

pub fn layer_row_rect(row: usize) -> Rect {
    Rect::from_xywh(720, 132 + (row as i32) * 26, 174, 22)
}

pub fn shapes_header_rect() -> Rect { Rect::from_xywh(690, 236, 152, 19) }
pub fn shape_scroll_up_rect() -> Rect { Rect::from_xywh(846, 236, 22, 19) }
pub fn shape_scroll_down_rect() -> Rect { Rect::from_xywh(872, 236, 22, 19) }

pub fn shape_row_rect(row: usize) -> Rect {
    Rect::from_xywh(690, 258 + (row as i32) * 24, 204, 21)
}

pub fn selected_info_rect() -> Rect { Rect::from_xywh(690, 360, 204, 34) }
pub fn opacity_down_rect() -> Rect { Rect::from_xywh(690, 398, 34, 24) }
pub fn opacity_slider_rect() -> Rect { Rect::from_xywh(726, 398, 132, 24) }
pub fn opacity_up_rect() -> Rect { Rect::from_xywh(860, 398, 34, 24) }
pub fn prop_grad_toggle_rect() -> Rect { Rect::from_xywh(690, 428, 102, 24) }
pub fn prop_grad_angle_rect() -> Rect { Rect::from_xywh(796, 428, 98, 24) }
pub fn text_input_rect() -> Rect { Rect::from_xywh(690, 470, 204, 26) }
pub fn finish_pen_or_add_rect() -> Rect { Rect::from_xywh(690, 502, 204, 24) }
pub fn filename_quick_rect() -> Rect { Rect::from_xywh(690, 540, 204, 26) }

// Tab 1: Files
pub fn files_path_input_rect() -> Rect { Rect::from_xywh(690, 128, 204, 28) }
pub fn files_save_rect() -> Rect { Rect::from_xywh(690, 162, 64, 26) }
pub fn files_load_rect() -> Rect { Rect::from_xywh(758, 162, 64, 26) }
pub fn files_refresh_rect() -> Rect { Rect::from_xywh(826, 162, 68, 26) }
pub fn files_export_png_rect() -> Rect { Rect::from_xywh(690, 194, 98, 26) }
pub fn files_export_pdf_rect() -> Rect { Rect::from_xywh(796, 194, 98, 26) }
pub fn files_header_rect() -> Rect { Rect::from_xywh(690, 224, 204, 18) }

pub fn file_row_rect(row: usize) -> Rect {
    Rect::from_xywh(690, 246 + (row as i32) * 28, 204, 24)
}

/// Compute artboard viewport screen transform & on-screen artboard `Rect` centered inside `VIEWPORT_RECT`.
pub fn artboard_viewport(art_w: i32, art_h: i32) -> (Rect, ViewXform) {
    let aw = art_w.max(64) as f32;
    let ah = art_h.max(64) as f32;
    let pad = 20.0f32;
    let max_w = (VIEWPORT_RECT.width() as f32) - pad * 2.0;
    let max_h = (VIEWPORT_RECT.height() as f32) - pad * 2.0;
    let scale = (max_w / aw).min(max_h / ah).clamp(0.15, 4.0);
    let sw = libm::roundf(aw * scale) as i32;
    let sh = libm::roundf(ah * scale) as i32;
    let left = VIEWPORT_RECT.left + (VIEWPORT_RECT.width() - sw) / 2;
    let top = VIEWPORT_RECT.top + (VIEWPORT_RECT.height() - sh) / 2;
    let rect = Rect::from_xywh(left, top, sw, sh);
    let xf = ViewXform { ox: left as f32, oy: top as f32, scale };
    (rect, xf)
}

/// Hit-test a window-local pointer coordinate against all interactive controls.
pub fn hit_ui(
    x: i32,
    y: i32,
    tab: InspectorTab,
    visible_layers: usize,
    visible_shapes: usize,
    visible_files: usize,
) -> Option<UiTarget> {
    if new_btn_rect().contains_point(x, y) { return Some(UiTarget::NewDoc); }
    if open_btn_rect().contains_point(x, y) { return Some(UiTarget::OpenHome); }
    if save_svg_rect().contains_point(x, y) { return Some(UiTarget::SaveSvg); }
    if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if dup_rect().contains_point(x, y) { return Some(UiTarget::Dup); }
    if del_rect().contains_point(x, y) { return Some(UiTarget::Del); }
    if front_rect().contains_point(x, y) { return Some(UiTarget::Front); }
    if back_rect().contains_point(x, y) { return Some(UiTarget::Back); }
    for i in 0..AlignKind::ALL.len() {
        if align_rect(i).contains_point(x, y) {
            return Some(UiTarget::Align(i));
        }
    }
    if rot15_rect().contains_point(x, y) { return Some(UiTarget::Rot15); }
    if scale_down_rect().contains_point(x, y) { return Some(UiTarget::ScaleDown); }
    if scale_up_rect().contains_point(x, y) { return Some(UiTarget::ScaleUp); }
    if snap_rect().contains_point(x, y) { return Some(UiTarget::SnapToggle); }
    if handles_rect().contains_point(x, y) { return Some(UiTarget::HandlesToggle); }

    for i in 0..Tool::ALL.len() {
        if tool_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tool(i));
        }
    }
    for i in 0..SWATCH_COUNT {
        if fill_swatch_rect(i).contains_point(x, y) {
            return Some(UiTarget::FillSwatch(i));
        }
        if stroke_swatch_rect(i).contains_point(x, y) {
            return Some(UiTarget::StrokeSwatch(i));
        }
    }
    if grad_toggle_rect().contains_point(x, y) { return Some(UiTarget::GradToggle); }
    if stroke_w_down_rect().contains_point(x, y) { return Some(UiTarget::StrokeWidthDown); }
    if stroke_w_up_rect().contains_point(x, y) { return Some(UiTarget::StrokeWidthUp); }
    if artboard_theme_rect().contains_point(x, y) { return Some(UiTarget::ArtboardTheme); }
    if star_poly_mode_rect().contains_point(x, y) { return Some(UiTarget::StarPolyMode); }

    if tab_layers_rect().contains_point(x, y) { return Some(UiTarget::TabLayers); }
    if tab_files_rect().contains_point(x, y) { return Some(UiTarget::TabFiles); }

    match tab {
        InspectorTab::LayersStyle => {
            if add_layer_rect().contains_point(x, y) { return Some(UiTarget::AddLayer); }
            for row in 0..visible_layers.min(MAX_VISIBLE_LAYERS) {
                if layer_vis_rect(row).contains_point(x, y) { return Some(UiTarget::LayerVis(row)); }
                if layer_row_rect(row).contains_point(x, y) { return Some(UiTarget::LayerRow(row)); }
            }
            if shape_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::ShapeScrollUp); }
            if shape_scroll_down_rect().contains_point(x, y) { return Some(UiTarget::ShapeScrollDown); }
            for row in 0..visible_shapes.min(MAX_VISIBLE_SHAPES) {
                if shape_row_rect(row).contains_point(x, y) { return Some(UiTarget::ShapeRow(row)); }
            }
            if opacity_down_rect().contains_point(x, y) { return Some(UiTarget::OpacityDown); }
            if opacity_up_rect().contains_point(x, y) { return Some(UiTarget::OpacityUp); }
            if prop_grad_toggle_rect().contains_point(x, y) { return Some(UiTarget::PropGradToggle); }
            if prop_grad_angle_rect().contains_point(x, y) { return Some(UiTarget::PropGradAngle); }
            if text_input_rect().contains_point(x, y) { return Some(UiTarget::TextInput); }
            if finish_pen_or_add_rect().contains_point(x, y) { return Some(UiTarget::FinishPenOrAdd); }
            if filename_quick_rect().contains_point(x, y) { return Some(UiTarget::FilenameInput); }
        }
        InspectorTab::Files => {
            if files_path_input_rect().contains_point(x, y) { return Some(UiTarget::FilenameInput); }
            if files_save_rect().contains_point(x, y) { return Some(UiTarget::FilesSave); }
            if files_load_rect().contains_point(x, y) { return Some(UiTarget::FilesLoad); }
            if files_refresh_rect().contains_point(x, y) { return Some(UiTarget::FilesRefresh); }
            if files_export_png_rect().contains_point(x, y) { return Some(UiTarget::FilesExportPng); }
            if files_export_pdf_rect().contains_point(x, y) { return Some(UiTarget::FilesExportPdf); }
            for row in 0..visible_files.min(MAX_VISIBLE_FILES) {
                if file_row_rect(row).contains_point(x, y) {
                    return Some(UiTarget::FileRow(row));
                }
            }
        }
    }

    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Viewport);
    }
    None
}
