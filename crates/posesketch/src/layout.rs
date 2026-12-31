//! PoseSketch — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::skeleton::{JOINT_COUNT, JOINT_UI_ORDER, PosePreset};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
/// Reserved root `NID_APP_CTL` (`id=1`) semantic controller rect in titlebar (strictly disjoint).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(8, 4, 790, 24);
/// Non-overlapping right-panel header strip for `NID_JOINTS_LIST` (`Role::ScrollArea` parent).
pub const JOINTS_LIST_HDR: Rect = Rect::from_xywh(658, 73, 214, 18);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_PANEL_RECT: Rect = Rect::from_xywh(0, 68, 180, 486);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(180, 68, 472, 486);
pub const RIGHT_PANEL_RECT: Rect = Rect::from_xywh(652, 68, WIN_W - 652, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    PitchX,
    YawY,
    RollZ,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Studio Toolbar (18 controls)
    SavePose,
    LoadPose,
    ExportPng,
    ExportSvg,
    Undo,
    Redo,
    MirrorPose,
    ResetPose,
    DisplayMode(usize), // 0..4
    CameraPreset(usize), // 0..4
    GridToggle,
    HandlesToggle,

    // Left Panel: 8 Pose Presets + Orbit Camera + Key Light + Preset Path
    PosePresetBtn(usize), // 0..8
    CamYawDec,
    CamYawInc,
    CamPitchDec,
    CamPitchInc,
    CamZoomDec,
    CamZoomInc,
    LightAzDec,
    LightAzInc,
    LightElDec,
    LightElInc,
    LightPreset(usize), // 0: Rembrandt, 1: Top, 2: Rim
    PathInput,

    // Right Panel: 18-Joint Grid + Selected Joint Pitch/Yaw/Roll Steppers + Scrub Bars
    JointBtn(usize), // joint index (0..18)
    AxisDec(Axis),
    AxisInc(Axis),
    AxisBar(Axis),
    ResetJoint,
    StepToggle,

    // Center 3D Stage
    Stage,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn save_btn_rect() -> Rect { Rect::from_xywh(8, 37, 44, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(55, 37, 44, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(104, 37, 42, 26) }
pub fn export_svg_rect() -> Rect { Rect::from_xywh(149, 37, 42, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(201, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(248, 37, 44, 26) }
pub fn mirror_rect() -> Rect { Rect::from_xywh(297, 37, 54, 26) }
pub fn reset_pose_rect() -> Rect { Rect::from_xywh(354, 37, 48, 26) }

pub fn display_mode_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(412, 37, 44, 26),
        1 => Rect::from_xywh(459, 37, 44, 26),
        2 => Rect::from_xywh(506, 37, 42, 26),
        _ => Rect::from_xywh(551, 37, 44, 26),
    }
}

pub fn cam_preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(605, 37, 36, 26),
        1 => Rect::from_xywh(644, 37, 46, 26),
        2 => Rect::from_xywh(693, 37, 40, 26),
        _ => Rect::from_xywh(736, 37, 38, 26),
    }
}

pub fn grid_toggle_rect() -> Rect { Rect::from_xywh(784, 37, 42, 26) }
pub fn handles_toggle_rect() -> Rect { Rect::from_xywh(829, 37, 44, 26) }

// ============================================================================
// Left Panel (`x = 0..180`, `y = 68..554`)
// ============================================================================

pub fn pose_preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 84, 94 + row * 29, 80, 25)
}

pub fn cam_yaw_dec_rect() -> Rect { Rect::from_xywh(8, 244, 38, 24) }
pub fn cam_yaw_val_rect() -> Rect { Rect::from_xywh(48, 244, 84, 24) }
pub fn cam_yaw_inc_rect() -> Rect { Rect::from_xywh(134, 244, 38, 24) }

pub fn cam_pitch_dec_rect() -> Rect { Rect::from_xywh(8, 273, 38, 24) }
pub fn cam_pitch_val_rect() -> Rect { Rect::from_xywh(48, 273, 84, 24) }
pub fn cam_pitch_inc_rect() -> Rect { Rect::from_xywh(134, 273, 38, 24) }

pub fn cam_zoom_dec_rect() -> Rect { Rect::from_xywh(8, 302, 38, 24) }
pub fn cam_zoom_val_rect() -> Rect { Rect::from_xywh(48, 302, 84, 24) }
pub fn cam_zoom_inc_rect() -> Rect { Rect::from_xywh(134, 302, 38, 24) }

pub fn light_az_dec_rect() -> Rect { Rect::from_xywh(8, 360, 38, 24) }
pub fn light_az_val_rect() -> Rect { Rect::from_xywh(48, 360, 84, 24) }
pub fn light_az_inc_rect() -> Rect { Rect::from_xywh(134, 360, 38, 24) }

pub fn light_el_dec_rect() -> Rect { Rect::from_xywh(8, 389, 38, 24) }
pub fn light_el_val_rect() -> Rect { Rect::from_xywh(48, 389, 84, 24) }
pub fn light_el_inc_rect() -> Rect { Rect::from_xywh(134, 389, 38, 24) }

pub fn light_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(8 + (idx as i32) * 56, 419, 52, 24)
}

pub fn path_input_rect() -> Rect {
    Rect::from_xywh(8, 476, 164, 24)
}

// ============================================================================
// Right Panel: 18-Joint Skeleton & FK Inspector (`x = 652..880`, `y = 68..554`)
// ============================================================================

/// Rect for the `slot`-th button (`0..18`) in the 2×9 anatomical grid.
pub fn joint_slot_rect(slot: usize) -> Rect {
    let col = (slot % 2) as i32;
    let row = (slot / 2) as i32;
    Rect::from_xywh(660 + col * 108, 94 + row * 27, 104, 24)
}

/// Rect for a given joint index (`0..18`) via `JOINT_UI_ORDER`.
pub fn joint_btn_rect(joint_idx: usize) -> Rect {
    let slot = JOINT_UI_ORDER
        .iter()
        .position(|&j| j == joint_idx)
        .unwrap_or(0);
    joint_slot_rect(slot)
}

pub fn axis_row_y(axis: Axis) -> i32 {
    match axis {
        Axis::PitchX => 374,
        Axis::YawY => 405,
        Axis::RollZ => 436,
    }
}

pub fn axis_dec_rect(axis: Axis) -> Rect {
    Rect::from_xywh(660, axis_row_y(axis), 42, 25)
}

pub fn axis_bar_rect(axis: Axis) -> Rect {
    Rect::from_xywh(706, axis_row_y(axis), 120, 25)
}

pub fn axis_inc_rect(axis: Axis) -> Rect {
    Rect::from_xywh(830, axis_row_y(axis), 42, 25)
}

pub fn reset_joint_rect() -> Rect {
    Rect::from_xywh(660, 470, 104, 25)
}

pub fn step_toggle_rect() -> Rect {
    Rect::from_xywh(768, 470, 104, 25)
}

pub fn info_card_rect() -> Rect {
    Rect::from_xywh(660, 503, 212, 43)
}

/// Hit-test a window-local pointer coordinate `(x, y)` against all interactive controls.
pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Stage);
    }

    if TOOLBAR_RECT.contains_point(x, y) {
        if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SavePose); }
        if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadPose); }
        if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
        if export_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
        if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
        if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
        if mirror_rect().contains_point(x, y) { return Some(UiTarget::MirrorPose); }
        if reset_pose_rect().contains_point(x, y) { return Some(UiTarget::ResetPose); }
        for i in 0..4 {
            if display_mode_rect(i).contains_point(x, y) {
                return Some(UiTarget::DisplayMode(i));
            }
        }
        for i in 0..4 {
            if cam_preset_rect(i).contains_point(x, y) {
                return Some(UiTarget::CameraPreset(i));
            }
        }
        if grid_toggle_rect().contains_point(x, y) { return Some(UiTarget::GridToggle); }
        if handles_toggle_rect().contains_point(x, y) { return Some(UiTarget::HandlesToggle); }
        return None;
    }

    if LEFT_PANEL_RECT.contains_point(x, y) {
        for i in 0..PosePreset::ALL.len() {
            if pose_preset_rect(i).contains_point(x, y) {
                return Some(UiTarget::PosePresetBtn(i));
            }
        }
        if cam_yaw_dec_rect().contains_point(x, y) { return Some(UiTarget::CamYawDec); }
        if cam_yaw_inc_rect().contains_point(x, y) { return Some(UiTarget::CamYawInc); }
        if cam_pitch_dec_rect().contains_point(x, y) { return Some(UiTarget::CamPitchDec); }
        if cam_pitch_inc_rect().contains_point(x, y) { return Some(UiTarget::CamPitchInc); }
        if cam_zoom_dec_rect().contains_point(x, y) { return Some(UiTarget::CamZoomDec); }
        if cam_zoom_inc_rect().contains_point(x, y) { return Some(UiTarget::CamZoomInc); }

        if light_az_dec_rect().contains_point(x, y) { return Some(UiTarget::LightAzDec); }
        if light_az_inc_rect().contains_point(x, y) { return Some(UiTarget::LightAzInc); }
        if light_el_dec_rect().contains_point(x, y) { return Some(UiTarget::LightElDec); }
        if light_el_inc_rect().contains_point(x, y) { return Some(UiTarget::LightElInc); }
        for i in 0..3 {
            if light_preset_rect(i).contains_point(x, y) {
                return Some(UiTarget::LightPreset(i));
            }
        }
        if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
        return None;
    }

    if RIGHT_PANEL_RECT.contains_point(x, y) {
        for slot in 0..JOINT_COUNT {
            if joint_slot_rect(slot).contains_point(x, y) {
                return Some(UiTarget::JointBtn(JOINT_UI_ORDER[slot]));
            }
        }
        for axis in [Axis::PitchX, Axis::YawY, Axis::RollZ] {
            if axis_dec_rect(axis).contains_point(x, y) {
                return Some(UiTarget::AxisDec(axis));
            }
            if axis_bar_rect(axis).contains_point(x, y) {
                return Some(UiTarget::AxisBar(axis));
            }
            if axis_inc_rect(axis).contains_point(x, y) {
                return Some(UiTarget::AxisInc(axis));
            }
        }
        if reset_joint_rect().contains_point(x, y) { return Some(UiTarget::ResetJoint); }
        if step_toggle_rect().contains_point(x, y) { return Some(UiTarget::StepToggle); }
        return None;
    }

    None
}
