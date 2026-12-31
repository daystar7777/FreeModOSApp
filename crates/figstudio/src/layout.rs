//! FigStudio Pro — Deterministic integer window layout (`900 x 600` at `(62, 48)`).
//! Shared by BOTH `ui.rs` (rendering + pointer hit-testing) and `semantic.rs` (OS-Native Semantic UI).

use gui_core::Rect;

use crate::engine::{AlignKind, Document, InspectorTab, StudioMode, ToolKind};
use crate::export::canvas_bounds;
use crate::model::{ComponentKind, FramePreset, TOKEN_COUNT};
use crate::render::CanvasXform;

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const LEFT_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 108, WIN_H - 68 - 26);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(656, 68, WIN_W - 656, WIN_H - 68 - 26);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(108, 68, 656 - 108, WIN_H - 68 - 26);

pub const MAX_VISIBLE_LAYERS: usize = 5;
pub const MAX_VISIBLE_SCREENS: usize = 3;
pub const MAX_VISIBLE_LINK_TARGETS: usize = 4;
pub const MAX_VISIBLE_FILES: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    NewProject,
    SaveJson,
    LoadJson,
    ExportHtml,
    ExportSvg,
    ExportPng,
    Undo,
    Redo,
    Dup,
    Del,
    Align(usize),
    ZoomOut,
    ZoomFit,
    ZoomIn,
    FlowsToggle,
    TogglePreview,
    ProtoBack,

    Tool(usize),
    FramePreset(usize),
    Component(usize),
    ColorToken(usize),
    ScreenJump(usize),
    CanvasTheme,
    ResetDemo,

    TabDesign,
    TabProto,
    TabInspect,

    LayerRow(usize),
    AutoNone,
    AutoVert,
    AutoHoriz,
    GapDown,
    GapUp,
    PadDown,
    PadUp,
    RadDown,
    RadUp,
    ShadowToggle,
    BoldToggle,
    NodeTextInput,
    FilePathInput,
    QuickSaveJson,
    QuickExportHtml,

    ProtoToggleBig,
    ProtoCycleTarget,
    ProtoToggleBack,
    ProtoClearLink,
    ProtoTargetFrame(usize),
    ProtoPreviewBack,

    InspectExportHtml,
    InspectExportSvg,
    InspectExportPng,
    InspectSaveJson,
    InspectLoadJson,
    InspectRefresh,
    FileRow(usize),

    Viewport,
}

pub fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..900`)
// ============================================================================

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 36, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(45, 37, 42, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(90, 37, 42, 26) }
pub fn html_btn_rect() -> Rect { Rect::from_xywh(136, 37, 46, 26) }
pub fn svg_btn_rect() -> Rect { Rect::from_xywh(185, 37, 38, 26) }
pub fn png_btn_rect() -> Rect { Rect::from_xywh(226, 37, 38, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(272, 37, 42, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(317, 37, 42, 26) }
pub fn dup_rect() -> Rect { Rect::from_xywh(362, 37, 36, 26) }
pub fn del_rect() -> Rect { Rect::from_xywh(401, 37, 34, 26) }

pub fn align_rect(idx: usize) -> Rect {
    Rect::from_xywh(443 + (idx as i32) * 25, 37, 23, 26)
}

pub fn zoom_out_rect() -> Rect { Rect::from_xywh(600, 37, 26, 26) }
pub fn zoom_fit_rect() -> Rect { Rect::from_xywh(629, 37, 32, 26) }
pub fn zoom_in_rect() -> Rect { Rect::from_xywh(664, 37, 26, 26) }

pub fn flows_rect() -> Rect { Rect::from_xywh(698, 37, 48, 26) }
pub fn preview_btn_rect() -> Rect { Rect::from_xywh(750, 37, 74, 26) }
pub fn proto_back_rect() -> Rect { Rect::from_xywh(828, 37, 66, 26) }

// ============================================================================
// Left Tool, Preset, Component & Token Rail (`x = 0..108`, `y = 68..574`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 50, 88 + row * 27, 46, 24)
}

pub fn frame_preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 50, 218 + row * 25, 46, 22)
}

pub fn component_rect(idx: usize) -> Rect {
    Rect::from_xywh(6, 290 + (idx as i32) * 26, 96, 23)
}

pub fn token_swatch_rect(idx: usize) -> Rect {
    let col = (idx % 4) as i32;
    let row = (idx / 4) as i32;
    Rect::from_xywh(6 + col * 25, 416 + row * 22, 21, 18)
}

pub fn screen_jump_rect(idx: usize) -> Rect {
    Rect::from_xywh(6 + (idx as i32) * 33, 484, 30, 22)
}

pub fn canvas_theme_rect() -> Rect { Rect::from_xywh(6, 514, 96, 24) }
pub fn reset_demo_rect() -> Rect { Rect::from_xywh(6, 544, 96, 24) }

// ============================================================================
// Right Inspector (`x = 656..900`, `y = 68..574`)
// ============================================================================

pub fn tab_design_rect() -> Rect { Rect::from_xywh(662, 74, 74, 26) }
pub fn tab_proto_rect() -> Rect { Rect::from_xywh(739, 74, 76, 26) }
pub fn tab_inspect_rect() -> Rect { Rect::from_xywh(818, 74, 76, 26) }

// ---- Tab 0: Design ----
pub fn layers_list_rect() -> Rect {
    Rect::from_xywh(662, 122, 232, (MAX_VISIBLE_LAYERS as i32) * 23)
}

pub fn layer_row_rect(row: usize) -> Rect {
    Rect::from_xywh(662, 122 + (row as i32) * 23, 232, 21)
}

pub fn selected_info_rect() -> Rect { Rect::from_xywh(662, 242, 232, 34) }

pub fn auto_none_rect() -> Rect { Rect::from_xywh(662, 298, 74, 22) }
pub fn auto_vert_rect() -> Rect { Rect::from_xywh(740, 298, 76, 22) }
pub fn auto_horiz_rect() -> Rect { Rect::from_xywh(820, 298, 74, 22) }

pub fn gap_down_rect() -> Rect { Rect::from_xywh(662, 324, 34, 22) }
pub fn gap_value_rect() -> Rect { Rect::from_xywh(697, 324, 42, 22) }
pub fn gap_up_rect() -> Rect { Rect::from_xywh(740, 324, 34, 22) }
pub fn pad_down_rect() -> Rect { Rect::from_xywh(782, 324, 34, 22) }
pub fn pad_value_rect() -> Rect { Rect::from_xywh(817, 324, 42, 22) }
pub fn pad_up_rect() -> Rect { Rect::from_xywh(860, 324, 34, 22) }

pub fn rad_down_rect() -> Rect { Rect::from_xywh(662, 350, 34, 22) }
pub fn rad_value_rect() -> Rect { Rect::from_xywh(697, 350, 42, 22) }
pub fn rad_up_rect() -> Rect { Rect::from_xywh(740, 350, 34, 22) }
pub fn shadow_toggle_rect() -> Rect { Rect::from_xywh(782, 350, 54, 22) }
pub fn bold_toggle_rect() -> Rect { Rect::from_xywh(840, 350, 54, 22) }

pub fn node_text_input_rect() -> Rect { Rect::from_xywh(662, 394, 232, 26) }
pub fn file_path_design_rect() -> Rect { Rect::from_xywh(662, 442, 232, 26) }
pub fn quick_save_json_rect() -> Rect { Rect::from_xywh(662, 476, 114, 26) }
pub fn quick_export_html_rect() -> Rect { Rect::from_xywh(780, 476, 114, 26) }
pub fn design_css_mini_rect() -> Rect { Rect::from_xywh(662, 512, 232, 56) }

// ---- Tab 1: Prototype ----
pub fn proto_toggle_big_rect() -> Rect { Rect::from_xywh(662, 110, 232, 28) }
pub fn proto_info_rect() -> Rect { Rect::from_xywh(662, 146, 232, 42) }
pub fn proto_cycle_rect() -> Rect { Rect::from_xywh(662, 194, 232, 24) }
pub fn proto_toggle_back_rect() -> Rect { Rect::from_xywh(662, 224, 148, 24) }
pub fn proto_clear_link_rect() -> Rect { Rect::from_xywh(814, 224, 80, 24) }

pub fn proto_target_frame_rect(row: usize) -> Rect {
    Rect::from_xywh(662, 276 + (row as i32) * 26, 232, 23)
}

pub fn proto_preview_back_rect() -> Rect { Rect::from_xywh(662, 394, 232, 26) }
pub fn proto_flows_summary_rect() -> Rect { Rect::from_xywh(662, 430, 232, 134) }

// ---- Tab 2: Inspect (CSS, Design Tokens & Export) ----
pub fn inspect_css_box_rect() -> Rect { Rect::from_xywh(662, 122, 232, 168) }
pub fn inspect_tokens_rect() -> Rect { Rect::from_xywh(662, 296, 232, 56) }
pub fn file_path_inspect_rect() -> Rect { Rect::from_xywh(662, 372, 232, 26) }
pub fn inspect_export_html_rect() -> Rect { Rect::from_xywh(662, 404, 232, 26) }
pub fn inspect_export_svg_rect() -> Rect { Rect::from_xywh(662, 434, 114, 24) }
pub fn inspect_export_png_rect() -> Rect { Rect::from_xywh(780, 434, 114, 24) }
pub fn inspect_save_json_rect() -> Rect { Rect::from_xywh(662, 462, 74, 24) }
pub fn inspect_load_json_rect() -> Rect { Rect::from_xywh(740, 462, 74, 24) }
pub fn inspect_refresh_rect() -> Rect { Rect::from_xywh(818, 462, 76, 24) }

pub fn files_list_rect() -> Rect {
    Rect::from_xywh(662, 512, 232, (MAX_VISIBLE_FILES as i32) * 26)
}

pub fn inspect_file_row_rect(row: usize) -> Rect {
    Rect::from_xywh(662, 512 + (row as i32) * 26, 232, 23)
}

/// Compute canvas-to-viewport transform for either Design Mode or Prototype Preview Mode.
pub fn viewport_xform(doc: &Document) -> CanvasXform {
    match doc.mode {
        StudioMode::Design => {
            let (ox, oy, cw, ch) = canvas_bounds(&doc.nodes);
            let vw = VIEWPORT_RECT.width() as f32;
            let vh = VIEWPORT_RECT.height() as f32;
            let scale = if doc.fit_mode {
                ((vw - 20.0) / (cw.max(1) as f32))
                    .min((vh - 20.0) / (ch.max(1) as f32))
                    .clamp(0.18, 1.4)
            } else {
                doc.zoom.clamp(0.18, 2.0)
            };
            let sw = (cw as f32) * scale;
            let sh = (ch as f32) * scale;
            let left = (VIEWPORT_RECT.left as f32) + (vw - sw) * 0.5 + doc.pan_x;
            let top = (VIEWPORT_RECT.top as f32) + (vh - sh) * 0.5 + doc.pan_y;
            CanvasXform {
                ox: left - (ox as f32) * scale,
                oy: top - (oy as f32) * scale,
                scale,
            }
        }
        StudioMode::Prototype => {
            let banner_h = 34.0f32;
            let vw = VIEWPORT_RECT.width() as f32;
            let vh = (VIEWPORT_RECT.height() as f32) - banner_h;
            let scr = doc
                .nodes
                .iter()
                .find(|n| n.id == doc.preview_frame_id)
                .or_else(|| doc.nodes.first());
            if let Some(f) = scr {
                let scale = ((vw - 36.0) / (f.w.max(64) as f32))
                    .min((vh - 28.0) / (f.h.max(64) as f32))
                    .clamp(0.25, 1.35);
                let sw = (f.w as f32) * scale;
                let sh = (f.h as f32) * scale;
                let left = (VIEWPORT_RECT.left as f32) + (vw - sw) * 0.5;
                let top = (VIEWPORT_RECT.top as f32) + banner_h + (vh - sh) * 0.5;
                CanvasXform {
                    ox: left - (f.x as f32) * scale,
                    oy: top - (f.y as f32) * scale,
                    scale,
                }
            } else {
                CanvasXform {
                    ox: VIEWPORT_RECT.left as f32,
                    oy: VIEWPORT_RECT.top as f32,
                    scale: 1.0,
                }
            }
        }
    }
}

/// Deterministic hit-testing across all interactive controls.
pub fn hit_ui(
    x: i32,
    y: i32,
    tab: InspectorTab,
    visible_layers: usize,
    visible_screens: usize,
    visible_targets: usize,
    visible_files: usize,
) -> Option<UiTarget> {
    if new_btn_rect().contains_point(x, y) { return Some(UiTarget::NewProject); }
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveJson); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadJson); }
    if html_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportHtml); }
    if svg_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
    if png_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if dup_rect().contains_point(x, y) { return Some(UiTarget::Dup); }
    if del_rect().contains_point(x, y) { return Some(UiTarget::Del); }
    for i in 0..AlignKind::ALL.len() {
        if align_rect(i).contains_point(x, y) { return Some(UiTarget::Align(i)); }
    }
    if zoom_out_rect().contains_point(x, y) { return Some(UiTarget::ZoomOut); }
    if zoom_fit_rect().contains_point(x, y) { return Some(UiTarget::ZoomFit); }
    if zoom_in_rect().contains_point(x, y) { return Some(UiTarget::ZoomIn); }
    if flows_rect().contains_point(x, y) { return Some(UiTarget::FlowsToggle); }
    if preview_btn_rect().contains_point(x, y) { return Some(UiTarget::TogglePreview); }
    if proto_back_rect().contains_point(x, y) { return Some(UiTarget::ProtoBack); }

    for i in 0..ToolKind::ALL.len() {
        if tool_rect(i).contains_point(x, y) { return Some(UiTarget::Tool(i)); }
    }
    for i in 0..FramePreset::ALL.len() {
        if frame_preset_rect(i).contains_point(x, y) { return Some(UiTarget::FramePreset(i)); }
    }
    for i in 0..ComponentKind::ALL.len() {
        if component_rect(i).contains_point(x, y) { return Some(UiTarget::Component(i)); }
    }
    for i in 0..TOKEN_COUNT {
        if token_swatch_rect(i).contains_point(x, y) { return Some(UiTarget::ColorToken(i)); }
    }
    for i in 0..visible_screens.min(MAX_VISIBLE_SCREENS) {
        if screen_jump_rect(i).contains_point(x, y) { return Some(UiTarget::ScreenJump(i)); }
    }
    if canvas_theme_rect().contains_point(x, y) { return Some(UiTarget::CanvasTheme); }
    if reset_demo_rect().contains_point(x, y) { return Some(UiTarget::ResetDemo); }

    if tab_design_rect().contains_point(x, y) { return Some(UiTarget::TabDesign); }
    if tab_proto_rect().contains_point(x, y) { return Some(UiTarget::TabProto); }
    if tab_inspect_rect().contains_point(x, y) { return Some(UiTarget::TabInspect); }

    match tab {
        InspectorTab::Design => {
            for r in 0..visible_layers.min(MAX_VISIBLE_LAYERS) {
                if layer_row_rect(r).contains_point(x, y) { return Some(UiTarget::LayerRow(r)); }
            }
            if auto_none_rect().contains_point(x, y) { return Some(UiTarget::AutoNone); }
            if auto_vert_rect().contains_point(x, y) { return Some(UiTarget::AutoVert); }
            if auto_horiz_rect().contains_point(x, y) { return Some(UiTarget::AutoHoriz); }
            if gap_down_rect().contains_point(x, y) { return Some(UiTarget::GapDown); }
            if gap_up_rect().contains_point(x, y) { return Some(UiTarget::GapUp); }
            if pad_down_rect().contains_point(x, y) { return Some(UiTarget::PadDown); }
            if pad_up_rect().contains_point(x, y) { return Some(UiTarget::PadUp); }
            if rad_down_rect().contains_point(x, y) { return Some(UiTarget::RadDown); }
            if rad_up_rect().contains_point(x, y) { return Some(UiTarget::RadUp); }
            if shadow_toggle_rect().contains_point(x, y) { return Some(UiTarget::ShadowToggle); }
            if bold_toggle_rect().contains_point(x, y) { return Some(UiTarget::BoldToggle); }
            if node_text_input_rect().contains_point(x, y) { return Some(UiTarget::NodeTextInput); }
            if file_path_design_rect().contains_point(x, y) { return Some(UiTarget::FilePathInput); }
            if quick_save_json_rect().contains_point(x, y) { return Some(UiTarget::QuickSaveJson); }
            if quick_export_html_rect().contains_point(x, y) { return Some(UiTarget::QuickExportHtml); }
        }
        InspectorTab::Prototype => {
            if proto_toggle_big_rect().contains_point(x, y) { return Some(UiTarget::ProtoToggleBig); }
            if proto_cycle_rect().contains_point(x, y) { return Some(UiTarget::ProtoCycleTarget); }
            if proto_toggle_back_rect().contains_point(x, y) { return Some(UiTarget::ProtoToggleBack); }
            if proto_clear_link_rect().contains_point(x, y) { return Some(UiTarget::ProtoClearLink); }
            for r in 0..visible_targets.min(MAX_VISIBLE_LINK_TARGETS) {
                if proto_target_frame_rect(r).contains_point(x, y) {
                    return Some(UiTarget::ProtoTargetFrame(r));
                }
            }
            if proto_preview_back_rect().contains_point(x, y) { return Some(UiTarget::ProtoPreviewBack); }
        }
        InspectorTab::Inspect => {
            if file_path_inspect_rect().contains_point(x, y) { return Some(UiTarget::FilePathInput); }
            if inspect_export_html_rect().contains_point(x, y) { return Some(UiTarget::InspectExportHtml); }
            if inspect_export_svg_rect().contains_point(x, y) { return Some(UiTarget::InspectExportSvg); }
            if inspect_export_png_rect().contains_point(x, y) { return Some(UiTarget::InspectExportPng); }
            if inspect_save_json_rect().contains_point(x, y) { return Some(UiTarget::InspectSaveJson); }
            if inspect_load_json_rect().contains_point(x, y) { return Some(UiTarget::InspectLoadJson); }
            if inspect_refresh_rect().contains_point(x, y) { return Some(UiTarget::InspectRefresh); }
            for r in 0..visible_files.min(MAX_VISIBLE_FILES) {
                if inspect_file_row_rect(r).contains_point(x, y) {
                    return Some(UiTarget::FileRow(r));
                }
            }
        }
    }

    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Viewport);
    }
    None
}
