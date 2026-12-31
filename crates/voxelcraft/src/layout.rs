//! VoxelCraft — Deterministic pure-integer `880 × 580` at `(68, 46)` studio layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.
#![deny(clippy::float_arithmetic)]

use gui_core::Rect;

use crate::model::{PALETTE_LEN, Preset, Tool};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const TOOL_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 148, 486);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(148, 68, 524, 486);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(672, 68, WIN_W - 672, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const VIEWPORT_W: u32 = 524;
pub const VIEWPORT_H: u32 = 486;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    SaveJson,
    LoadJson,
    ExportVox,
    ExportObj,
    ExportPng,
    Undo,
    Redo,
    SymX,
    SymZ,
    GridToggle,
    SliceGuideToggle,
    AoToggle,
    YawLeft,
    YawRight,
    PitchLow,
    PitchIso,
    PitchTop,
    Zoom1x,
    Zoom2x,

    // Left Tool & Palette Rail
    Tool(usize),
    SliceDec,
    SliceInc,
    Swatch(usize),
    RotateModel,
    FlipX,
    FlipZ,
    ClearGrid,
    ResetCam,

    // Right Inspector
    PresetBtn(usize),
    PathInput,
    InspExportVox,
    InspImportVox,
    InspExportObj,
    InspExportPng,
    InspSaveJson,
    InspLoadJson,

    // Center 3D Viewport
    Viewport,
}

// ============================================================================
// Root App Control & Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }

pub fn save_btn_rect() -> Rect { Rect::from_xywh(6, 37, 42, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(51, 37, 42, 26) }
pub fn export_vox_rect() -> Rect { Rect::from_xywh(100, 37, 42, 26) }
pub fn export_obj_rect() -> Rect { Rect::from_xywh(145, 37, 42, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(190, 37, 42, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(241, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(288, 37, 44, 26) }

pub fn sym_x_rect() -> Rect { Rect::from_xywh(341, 37, 48, 26) }
pub fn sym_z_rect() -> Rect { Rect::from_xywh(392, 37, 48, 26) }

pub fn grid_rect() -> Rect { Rect::from_xywh(449, 37, 42, 26) }
pub fn slice_guide_rect() -> Rect { Rect::from_xywh(494, 37, 46, 26) }
pub fn ao_rect() -> Rect { Rect::from_xywh(543, 37, 34, 26) }

pub fn yaw_left_rect() -> Rect { Rect::from_xywh(586, 37, 36, 26) }
pub fn yaw_right_rect() -> Rect { Rect::from_xywh(625, 37, 36, 26) }

pub fn pitch_low_rect() -> Rect { Rect::from_xywh(669, 37, 38, 26) }
pub fn pitch_iso_rect() -> Rect { Rect::from_xywh(710, 37, 36, 26) }
pub fn pitch_top_rect() -> Rect { Rect::from_xywh(749, 37, 38, 26) }

pub fn zoom_1x_rect() -> Rect { Rect::from_xywh(795, 37, 36, 26) }
pub fn zoom_2x_rect() -> Rect { Rect::from_xywh(834, 37, 38, 26) }

// ============================================================================
// Left Tool & Palette Rail (`x = 0..148`, `y = 68..554`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 70, 92 + row * 30, 64, 26)
}

pub fn slice_dec_rect() -> Rect { Rect::from_xywh(8, 210, 30, 26) }
pub fn slice_readout_rect() -> Rect { Rect::from_xywh(42, 210, 66, 26) }
pub fn slice_inc_rect() -> Rect { Rect::from_xywh(112, 210, 30, 26) }

pub fn active_swatch_bar_rect() -> Rect { Rect::from_xywh(8, 268, 134, 22) }

pub fn swatch_rect(idx: usize) -> Rect {
    let col = (idx % 4) as i32;
    let row = (idx / 4) as i32;
    Rect::from_xywh(8 + col * 34, 296 + row * 28, 30, 24)
}

pub fn rotate_model_rect() -> Rect { Rect::from_xywh(8, 438, 134, 24) }
pub fn flip_x_rect() -> Rect { Rect::from_xywh(8, 466, 64, 24) }
pub fn flip_z_rect() -> Rect { Rect::from_xywh(78, 466, 64, 24) }
pub fn clear_grid_rect() -> Rect { Rect::from_xywh(8, 494, 134, 24) }
pub fn reset_cam_rect() -> Rect { Rect::from_xywh(8, 522, 134, 24) }

// ============================================================================
// Right Scene, Presets & Industry Format Inspector (`x = 672..880`, `y = 68..554`)
// ============================================================================

pub fn stats_card_rect() -> Rect { Rect::from_xywh(680, 74, 192, 76) }

pub fn preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(680 + col * 99, 176 + row * 32, 93, 26)
}

pub fn path_input_rect() -> Rect { Rect::from_xywh(680, 266, 192, 26) }

pub fn insp_export_vox_rect() -> Rect { Rect::from_xywh(680, 298, 93, 26) }
pub fn insp_import_vox_rect() -> Rect { Rect::from_xywh(779, 298, 93, 26) }
pub fn insp_export_obj_rect() -> Rect { Rect::from_xywh(680, 328, 93, 26) }
pub fn insp_export_png_rect() -> Rect { Rect::from_xywh(779, 328, 93, 26) }
pub fn insp_save_json_rect() -> Rect { Rect::from_xywh(680, 358, 93, 26) }
pub fn insp_load_json_rect() -> Rect { Rect::from_xywh(779, 358, 93, 26) }

pub fn io_status_card_rect() -> Rect { Rect::from_xywh(680, 390, 192, 34) }
pub fn help_card_rect() -> Rect { Rect::from_xywh(680, 432, 192, 114) }

// ============================================================================
// Pointer Hit-Testing
// ============================================================================

pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Viewport);
    }

    // Top Toolbar
    if TOOLBAR_RECT.contains_point(x, y) {
        let checks = [
            (save_btn_rect(), UiTarget::SaveJson),
            (load_btn_rect(), UiTarget::LoadJson),
            (export_vox_rect(), UiTarget::ExportVox),
            (export_obj_rect(), UiTarget::ExportObj),
            (export_png_rect(), UiTarget::ExportPng),
            (undo_rect(), UiTarget::Undo),
            (redo_rect(), UiTarget::Redo),
            (sym_x_rect(), UiTarget::SymX),
            (sym_z_rect(), UiTarget::SymZ),
            (grid_rect(), UiTarget::GridToggle),
            (slice_guide_rect(), UiTarget::SliceGuideToggle),
            (ao_rect(), UiTarget::AoToggle),
            (yaw_left_rect(), UiTarget::YawLeft),
            (yaw_right_rect(), UiTarget::YawRight),
            (pitch_low_rect(), UiTarget::PitchLow),
            (pitch_iso_rect(), UiTarget::PitchIso),
            (pitch_top_rect(), UiTarget::PitchTop),
            (zoom_1x_rect(), UiTarget::Zoom1x),
            (zoom_2x_rect(), UiTarget::Zoom2x),
        ];
        for (r, target) in checks {
            if r.contains_point(x, y) {
                return Some(target);
            }
        }
        return None;
    }

    // Left Rail
    if TOOL_RAIL_RECT.contains_point(x, y) {
        for i in 0..Tool::ALL.len() {
            if tool_rect(i).contains_point(x, y) {
                return Some(UiTarget::Tool(i));
            }
        }
        if slice_dec_rect().contains_point(x, y) {
            return Some(UiTarget::SliceDec);
        }
        if slice_inc_rect().contains_point(x, y) {
            return Some(UiTarget::SliceInc);
        }
        for i in 0..PALETTE_LEN {
            if swatch_rect(i).contains_point(x, y) {
                return Some(UiTarget::Swatch(i));
            }
        }
        let ops = [
            (rotate_model_rect(), UiTarget::RotateModel),
            (flip_x_rect(), UiTarget::FlipX),
            (flip_z_rect(), UiTarget::FlipZ),
            (clear_grid_rect(), UiTarget::ClearGrid),
            (reset_cam_rect(), UiTarget::ResetCam),
        ];
        for (r, target) in ops {
            if r.contains_point(x, y) {
                return Some(target);
            }
        }
        return None;
    }

    // Right Inspector
    if INSPECTOR_RECT.contains_point(x, y) {
        for i in 0..Preset::ALL.len() {
            if preset_rect(i).contains_point(x, y) {
                return Some(UiTarget::PresetBtn(i));
            }
        }
        let insp = [
            (path_input_rect(), UiTarget::PathInput),
            (insp_export_vox_rect(), UiTarget::InspExportVox),
            (insp_import_vox_rect(), UiTarget::InspImportVox),
            (insp_export_obj_rect(), UiTarget::InspExportObj),
            (insp_export_png_rect(), UiTarget::InspExportPng),
            (insp_save_json_rect(), UiTarget::InspSaveJson),
            (insp_load_json_rect(), UiTarget::InspLoadJson),
        ];
        for (r, target) in insp {
            if r.contains_point(x, y) {
                return Some(target);
            }
        }
        return None;
    }

    None
}
