//! StencilStudio Pro — Deterministic pure-integer window layout (`900 x 600` at `(62, 48)`).
//! Shared identically by `ui.rs` (painting + hit-testing) and `semantic.rs` (OS-Native Semantic UI).

use gui_core::Rect;

use crate::engine::{InspectorTab, OpLayer, Tool};
use crate::geom::Pt;

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H)
}
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const TOOL_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 92, WIN_H - 68 - 26);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(652, 68, WIN_W - 652, WIN_H - 68 - 26);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(92, 68, 652 - 92, WIN_H - 68 - 26);

pub const MAX_VISIBLE_OBJECTS: usize = 6;
pub const MAX_VISIBLE_FILES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top toolbar (19)
    NewMat,
    LoadDemo,
    OpenImage,
    ExportSvg,
    ExportDxf,
    ExportGcode,
    ExportPdf,
    Undo,
    Redo,
    Dup,
    Del,
    RunIslandCheck,
    AutoBridgeAll,
    MirrorVinyl,
    RegMarks,
    WeedingBox,
    SnapGrid,
    UnitsToggle,
    Rot15,

    // Left tool rail (22)
    Tool(usize),
    QuickAdd,
    ScaleDown,
    ScaleUp,
    OpLayerSelect(usize),
    BridgeWDown,
    BridgeWUp,
    Mat300,
    Mat200,
    ClearBridges,

    // Inspector tabs (3)
    TabStencil,
    TabTrace,
    TabExport,

    // Tab 0: Stencil
    InspCheckIslands,
    InspAutoBridge,
    LayerVis(usize),
    ObjScrollUp,
    ObjScrollDown,
    ObjectRow(usize),
    TextInput,
    OutputPathInput,

    // Tab 1: Trace
    ImagePathInput,
    TraceLoad,
    TraceDemo,
    TraceThrDown,
    TraceThrUp,
    TraceInvert,
    TraceRefresh,
    ImageFileRow(usize),

    // Tab 2: Export
    ExportTabSvg,
    ExportTabDxf,
    ExportTabGcode,
    ExportTabPdf,
    ExportTabAll,
    ExportTabRefresh,
    ExportFileRow(usize),

    Viewport,
}

// ============================================================================
// Top Toolbar Rects (`y = 37..63`, `h = 26`, strictly inside `0..900`)
// ============================================================================

pub fn tb_new_rect() -> Rect { Rect::from_xywh(6, 37, 36, 26) }
pub fn tb_demo_rect() -> Rect { Rect::from_xywh(45, 37, 42, 26) }
pub fn tb_open_img_rect() -> Rect { Rect::from_xywh(90, 37, 38, 26) }
pub fn tb_svg_rect() -> Rect { Rect::from_xywh(132, 37, 42, 26) }
pub fn tb_dxf_rect() -> Rect { Rect::from_xywh(177, 37, 42, 26) }
pub fn tb_gcode_rect() -> Rect { Rect::from_xywh(222, 37, 50, 26) }
pub fn tb_pdf_rect() -> Rect { Rect::from_xywh(275, 37, 40, 26) }

pub fn tb_undo_rect() -> Rect { Rect::from_xywh(323, 37, 42, 26) }
pub fn tb_redo_rect() -> Rect { Rect::from_xywh(368, 37, 42, 26) }
pub fn tb_dup_rect() -> Rect { Rect::from_xywh(413, 37, 36, 26) }
pub fn tb_del_rect() -> Rect { Rect::from_xywh(452, 37, 34, 26) }

pub fn tb_check_rect() -> Rect { Rect::from_xywh(494, 37, 50, 26) }
pub fn tb_auto_bridge_rect() -> Rect { Rect::from_xywh(547, 37, 58, 26) }

pub fn tb_mirror_rect() -> Rect { Rect::from_xywh(613, 37, 44, 26) }
pub fn tb_reg_rect() -> Rect { Rect::from_xywh(660, 37, 38, 26) }
pub fn tb_weed_rect() -> Rect { Rect::from_xywh(701, 37, 44, 26) }
pub fn tb_snap_rect() -> Rect { Rect::from_xywh(748, 37, 44, 26) }
pub fn tb_units_rect() -> Rect { Rect::from_xywh(795, 37, 46, 26) }
pub fn tb_rot15_rect() -> Rect { Rect::from_xywh(844, 37, 50, 26) }

// ============================================================================
// Left Tool Rail (`x = 0..92`, `y = 68..574`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 42, 76 + row * 32, 38, 28)
}

pub fn quick_add_rect() -> Rect { Rect::from_xywh(6, 256, 80, 24) }
pub fn scale_down_rect() -> Rect { Rect::from_xywh(6, 284, 38, 22) }
pub fn scale_up_rect() -> Rect { Rect::from_xywh(48, 284, 38, 22) }

pub fn op_layer_rect(idx: usize) -> Rect {
    Rect::from_xywh(6, 330 + (idx as i32) * 28, 80, 24)
}

pub fn bridge_w_label_rect() -> Rect { Rect::from_xywh(6, 446, 80, 16) }
pub fn bridge_w_down_rect() -> Rect { Rect::from_xywh(6, 464, 38, 22) }
pub fn bridge_w_up_rect() -> Rect { Rect::from_xywh(48, 464, 38, 22) }
pub fn mat_300_rect() -> Rect { Rect::from_xywh(6, 510, 38, 22) }
pub fn mat_200_rect() -> Rect { Rect::from_xywh(48, 510, 38, 22) }
pub fn clear_bridges_rect() -> Rect { Rect::from_xywh(6, 540, 80, 24) }

// ============================================================================
// Right Inspector Sidebar (`x = 652..900`, `y = 68..574`)
// ============================================================================

pub fn tab_stencil_rect() -> Rect { Rect::from_xywh(658, 74, 76, 26) }
pub fn tab_trace_rect() -> Rect { Rect::from_xywh(738, 74, 76, 26) }
pub fn tab_export_rect() -> Rect { Rect::from_xywh(818, 74, 76, 26) }

// Tab 0: Stencil
pub fn island_card_rect() -> Rect { Rect::from_xywh(658, 106, 236, 54) }
pub fn insp_check_rect() -> Rect { Rect::from_xywh(658, 166, 115, 24) }
pub fn insp_auto_bridge_rect() -> Rect { Rect::from_xywh(779, 166, 115, 24) }

pub fn layer_vis_rect(idx: usize) -> Rect {
    Rect::from_xywh(658 + (idx as i32) * 60, 198, 56, 22)
}

pub fn obj_scroll_up_rect() -> Rect { Rect::from_xywh(836, 221, 26, 17) }
pub fn obj_scroll_down_rect() -> Rect { Rect::from_xywh(866, 221, 28, 17) }
pub fn object_list_rect() -> Rect { Rect::from_xywh(658, 240, 236, 144) }

pub fn object_row_rect(row: usize) -> Rect {
    Rect::from_xywh(658, 240 + (row as i32) * 24, 236, 21)
}

pub fn selection_info_rect() -> Rect { Rect::from_xywh(658, 388, 236, 34) }
pub fn text_input_rect() -> Rect { Rect::from_xywh(658, 442, 236, 26) }
pub fn telemetry_card_rect() -> Rect { Rect::from_xywh(658, 474, 236, 40) }
pub fn output_path_quick_rect() -> Rect { Rect::from_xywh(658, 536, 236, 26) }

// Tab 1: Trace
pub fn image_path_input_rect() -> Rect { Rect::from_xywh(658, 124, 236, 26) }
pub fn trace_load_rect() -> Rect { Rect::from_xywh(658, 156, 116, 24) }
pub fn trace_demo_rect() -> Rect { Rect::from_xywh(778, 156, 116, 24) }
pub fn trace_thr_down_rect() -> Rect { Rect::from_xywh(658, 188, 48, 24) }
pub fn trace_thr_slider_rect() -> Rect { Rect::from_xywh(710, 188, 132, 24) }
pub fn trace_thr_up_rect() -> Rect { Rect::from_xywh(846, 188, 48, 24) }
pub fn trace_invert_rect() -> Rect { Rect::from_xywh(658, 218, 116, 24) }
pub fn trace_refresh_rect() -> Rect { Rect::from_xywh(778, 218, 116, 24) }
pub fn trace_summary_rect() -> Rect { Rect::from_xywh(658, 248, 236, 36) }

pub fn image_files_list_rect() -> Rect {
    Rect::from_xywh(658, 304, 236, (MAX_VISIBLE_FILES as i32) * 26)
}

pub fn image_file_row_rect(row: usize) -> Rect {
    Rect::from_xywh(658, 304 + (row as i32) * 26, 236, 23)
}

// Tab 2: Export
pub fn export_path_input_rect() -> Rect { Rect::from_xywh(658, 124, 236, 26) }
pub fn export_tab_svg_rect() -> Rect { Rect::from_xywh(658, 156, 116, 26) }
pub fn export_tab_dxf_rect() -> Rect { Rect::from_xywh(778, 156, 116, 26) }
pub fn export_tab_gcode_rect() -> Rect { Rect::from_xywh(658, 188, 116, 26) }
pub fn export_tab_pdf_rect() -> Rect { Rect::from_xywh(778, 188, 116, 26) }
pub fn export_tab_all_rect() -> Rect { Rect::from_xywh(658, 220, 150, 26) }
pub fn export_tab_refresh_rect() -> Rect { Rect::from_xywh(812, 220, 82, 26) }
pub fn export_spec_rect() -> Rect { Rect::from_xywh(658, 252, 236, 42) }

pub fn export_files_list_rect() -> Rect {
    Rect::from_xywh(658, 314, 236, (MAX_VISIBLE_FILES as i32) * 26)
}

pub fn export_file_row_rect(row: usize) -> Rect {
    Rect::from_xywh(658, 314 + (row as i32) * 26, 236, 23)
}

// ============================================================================
// Cutting Mat Viewport Transform (`mm <-> screen pixels`)
// ============================================================================

#[derive(Debug, Clone, Copy)]
pub struct MatView {
    pub ox: f32,
    pub oy: f32,
    pub px_per_mm: f32,
}

impl MatView {
    #[inline]
    pub fn to_screen(self, p: Pt) -> Pt {
        Pt::new(self.ox + p.x * self.px_per_mm, self.oy + p.y * self.px_per_mm)
    }

    #[inline]
    pub fn to_mm(self, sx: f32, sy: f32) -> Pt {
        let s = if libm::fabsf(self.px_per_mm) < 1e-4 { 1.0 } else { self.px_per_mm };
        Pt::new((sx - self.ox) / s, (sy - self.oy) / s)
    }
}

/// Compute screen `Rect` and `MatView` centering the physical cutting mat inside `VIEWPORT_RECT`
/// with room for millimeter/inch rulers along the top and left edges.
pub fn mat_viewport(mat_w_mm: f32, mat_h_mm: f32) -> (Rect, MatView) {
    let mw = mat_w_mm.max(60.0);
    let mh = mat_h_mm.max(60.0);
    let ruler_l = 30.0f32;
    let ruler_t = 24.0f32;
    let pad_rb = 16.0f32;
    let avail_w = (VIEWPORT_RECT.width() as f32) - ruler_l - pad_rb;
    let avail_h = (VIEWPORT_RECT.height() as f32) - ruler_t - pad_rb;
    let scale = (avail_w / mw).min(avail_h / mh).clamp(0.3, 4.0);
    let sw = libm::roundf(mw * scale) as i32;
    let sh = libm::roundf(mh * scale) as i32;
    let left = VIEWPORT_RECT.left + (ruler_l as i32) + ((avail_w as i32) - sw) / 2;
    let top = VIEWPORT_RECT.top + (ruler_t as i32) + ((avail_h as i32) - sh) / 2;
    let rect = Rect::from_xywh(left, top, sw, sh);
    let view = MatView {
        ox: left as f32,
        oy: top as f32,
        px_per_mm: scale,
    };
    (rect, view)
}

/// Hit-test a window-local pointer coordinate against all interactive controls.
pub fn hit_ui(
    x: i32,
    y: i32,
    tab: InspectorTab,
    vis_objects: usize,
    vis_images: usize,
    vis_exports: usize,
) -> Option<UiTarget> {
    if tb_new_rect().contains_point(x, y) { return Some(UiTarget::NewMat); }
    if tb_demo_rect().contains_point(x, y) { return Some(UiTarget::LoadDemo); }
    if tb_open_img_rect().contains_point(x, y) { return Some(UiTarget::OpenImage); }
    if tb_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
    if tb_dxf_rect().contains_point(x, y) { return Some(UiTarget::ExportDxf); }
    if tb_gcode_rect().contains_point(x, y) { return Some(UiTarget::ExportGcode); }
    if tb_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if tb_undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if tb_redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if tb_dup_rect().contains_point(x, y) { return Some(UiTarget::Dup); }
    if tb_del_rect().contains_point(x, y) { return Some(UiTarget::Del); }
    if tb_check_rect().contains_point(x, y) { return Some(UiTarget::RunIslandCheck); }
    if tb_auto_bridge_rect().contains_point(x, y) { return Some(UiTarget::AutoBridgeAll); }
    if tb_mirror_rect().contains_point(x, y) { return Some(UiTarget::MirrorVinyl); }
    if tb_reg_rect().contains_point(x, y) { return Some(UiTarget::RegMarks); }
    if tb_weed_rect().contains_point(x, y) { return Some(UiTarget::WeedingBox); }
    if tb_snap_rect().contains_point(x, y) { return Some(UiTarget::SnapGrid); }
    if tb_units_rect().contains_point(x, y) { return Some(UiTarget::UnitsToggle); }
    if tb_rot15_rect().contains_point(x, y) { return Some(UiTarget::Rot15); }

    for i in 0..Tool::ALL.len() {
        if tool_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tool(i));
        }
    }
    if quick_add_rect().contains_point(x, y) { return Some(UiTarget::QuickAdd); }
    if scale_down_rect().contains_point(x, y) { return Some(UiTarget::ScaleDown); }
    if scale_up_rect().contains_point(x, y) { return Some(UiTarget::ScaleUp); }
    for i in 0..OpLayer::ALL.len() {
        if op_layer_rect(i).contains_point(x, y) {
            return Some(UiTarget::OpLayerSelect(i));
        }
    }
    if bridge_w_down_rect().contains_point(x, y) { return Some(UiTarget::BridgeWDown); }
    if bridge_w_up_rect().contains_point(x, y) { return Some(UiTarget::BridgeWUp); }
    if mat_300_rect().contains_point(x, y) { return Some(UiTarget::Mat300); }
    if mat_200_rect().contains_point(x, y) { return Some(UiTarget::Mat200); }
    if clear_bridges_rect().contains_point(x, y) { return Some(UiTarget::ClearBridges); }

    if tab_stencil_rect().contains_point(x, y) { return Some(UiTarget::TabStencil); }
    if tab_trace_rect().contains_point(x, y) { return Some(UiTarget::TabTrace); }
    if tab_export_rect().contains_point(x, y) { return Some(UiTarget::TabExport); }

    match tab {
        InspectorTab::Stencil => {
            if insp_check_rect().contains_point(x, y) { return Some(UiTarget::InspCheckIslands); }
            if insp_auto_bridge_rect().contains_point(x, y) { return Some(UiTarget::InspAutoBridge); }
            for i in 0..OpLayer::ALL.len() {
                if layer_vis_rect(i).contains_point(x, y) {
                    return Some(UiTarget::LayerVis(i));
                }
            }
            if obj_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::ObjScrollUp); }
            if obj_scroll_down_rect().contains_point(x, y) { return Some(UiTarget::ObjScrollDown); }
            for row in 0..vis_objects.min(MAX_VISIBLE_OBJECTS) {
                if object_row_rect(row).contains_point(x, y) {
                    return Some(UiTarget::ObjectRow(row));
                }
            }
            if text_input_rect().contains_point(x, y) { return Some(UiTarget::TextInput); }
            if output_path_quick_rect().contains_point(x, y) { return Some(UiTarget::OutputPathInput); }
        }
        InspectorTab::Trace => {
            if image_path_input_rect().contains_point(x, y) { return Some(UiTarget::ImagePathInput); }
            if trace_load_rect().contains_point(x, y) { return Some(UiTarget::TraceLoad); }
            if trace_demo_rect().contains_point(x, y) { return Some(UiTarget::TraceDemo); }
            if trace_thr_down_rect().contains_point(x, y) { return Some(UiTarget::TraceThrDown); }
            if trace_thr_up_rect().contains_point(x, y) { return Some(UiTarget::TraceThrUp); }
            if trace_invert_rect().contains_point(x, y) { return Some(UiTarget::TraceInvert); }
            if trace_refresh_rect().contains_point(x, y) { return Some(UiTarget::TraceRefresh); }
            for row in 0..vis_images.min(MAX_VISIBLE_FILES) {
                if image_file_row_rect(row).contains_point(x, y) {
                    return Some(UiTarget::ImageFileRow(row));
                }
            }
        }
        InspectorTab::Export => {
            if export_path_input_rect().contains_point(x, y) { return Some(UiTarget::OutputPathInput); }
            if export_tab_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportTabSvg); }
            if export_tab_dxf_rect().contains_point(x, y) { return Some(UiTarget::ExportTabDxf); }
            if export_tab_gcode_rect().contains_point(x, y) { return Some(UiTarget::ExportTabGcode); }
            if export_tab_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportTabPdf); }
            if export_tab_all_rect().contains_point(x, y) { return Some(UiTarget::ExportTabAll); }
            if export_tab_refresh_rect().contains_point(x, y) { return Some(UiTarget::ExportTabRefresh); }
            for row in 0..vis_exports.min(MAX_VISIBLE_FILES) {
                if export_file_row_rect(row).contains_point(x, y) {
                    return Some(UiTarget::ExportFileRow(row));
                }
            }
        }
    }

    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Viewport);
    }
    None
}
