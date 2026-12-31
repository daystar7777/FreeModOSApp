//! BoneStudio Pro — Deterministic pure-integer `900 x 600` studio layout at `(60, 44)`
//! shared by both `ui.rs` (rendering + hit-testing) and `semantic.rs` (OS-Native Semantic UI).

use gui_core::Rect;

use crate::raster::StageView;
use crate::rig::CLIP_FRAMES;

pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const HIERARCHY_RECT: Rect = Rect::from_xywh(0, 68, 176, 342);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(176, 68, 492, 342);
pub const STAGE_RECT: Rect = Rect::from_xywh(182, 74, 480, 330);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(668, 68, WIN_W - 668, 342);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 410, WIN_W, 164);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const VISIBLE_BONE_ROWS: usize = 12;
pub const DOPESHEET_ROWS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    ExportSkel,
    ExportAtlas,
    ExportGif,
    ExportSheet,
    Undo,
    Redo,
    AddBone,
    ToggleIk,
    ToggleBones,
    ToggleMesh,
    Skin(usize),
    LoadSkel,
    ResetRig,

    BoneScrollUp,
    BoneScrollDn,
    BoneRow(usize),

    RotDec,
    RotInc,
    LenDec,
    LenInc,
    OffXDec,
    OffXInc,
    OffYDec,
    OffYInc,
    ScaleDec,
    ScaleInc,
    IkSelect(usize),
    IkXDec,
    IkXInc,
    IkYDec,
    IkYInc,
    PathInput,

    ClipTab(usize),
    PrevFrame,
    PlayPause,
    NextFrame,
    LoopToggle,
    InsertKey,
    DeleteKey,
    CurveLinear,
    CurveEase,
    CurveStepped,
    FrameCol(u8),

    Stage,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..900`)
// ============================================================================

pub fn export_skel_rect() -> Rect { Rect::from_xywh(6, 37, 50, 26) }
pub fn export_atlas_rect() -> Rect { Rect::from_xywh(59, 37, 50, 26) }
pub fn export_gif_rect() -> Rect { Rect::from_xywh(112, 37, 42, 26) }
pub fn export_sheet_rect() -> Rect { Rect::from_xywh(157, 37, 50, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(215, 37, 46, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(264, 37, 46, 26) }
pub fn add_bone_rect() -> Rect { Rect::from_xywh(313, 37, 54, 26) }

pub fn toggle_ik_rect() -> Rect { Rect::from_xywh(375, 37, 58, 26) }
pub fn toggle_bones_rect() -> Rect { Rect::from_xywh(436, 37, 58, 26) }
pub fn toggle_mesh_rect() -> Rect { Rect::from_xywh(497, 37, 54, 26) }

pub fn skin_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(559, 37, 62, 26),
        1 => Rect::from_xywh(624, 37, 68, 26),
        _ => Rect::from_xywh(695, 37, 68, 26),
    }
}

pub fn load_skel_rect() -> Rect { Rect::from_xywh(771, 37, 48, 26) }
pub fn reset_rig_rect() -> Rect { Rect::from_xywh(822, 37, 72, 26) }

// ============================================================================
// Left Bone Hierarchy Tree (`x = 0..176`, `y = 68..410`)
// ============================================================================

pub fn bone_up_rect() -> Rect { Rect::from_xywh(122, 72, 22, 18) }
pub fn bone_dn_rect() -> Rect { Rect::from_xywh(148, 72, 22, 18) }

pub fn bone_list_rect() -> Rect {
    Rect::from_xywh(4, 92, 168, (VISIBLE_BONE_ROWS as i32) * 26 + 2)
}

pub fn bone_row_rect(row: usize) -> Rect {
    Rect::from_xywh(6, 94 + (row as i32) * 26, 164, 24)
}

// ============================================================================
// Center Stage View (`182..662`, `74..404`)
// ============================================================================

pub fn stage_view() -> StageView {
    StageView {
        origin_x: STAGE_RECT.left + STAGE_RECT.width() / 2,
        ground_y: STAGE_RECT.bottom - 34,
        scale_pct: 100,
    }
}

// ============================================================================
// Right Bone & IK Inspector (`x = 668..900`, `y = 68..410`)
// ============================================================================

pub fn bone_info_rect() -> Rect { Rect::from_xywh(674, 72, 220, 38) }

pub fn prop_row_y(row: usize) -> i32 {
    114 + (row as i32) * 24
}

pub fn prop_slider_rect(row: usize) -> Rect { Rect::from_xywh(674, prop_row_y(row), 156, 22) }
pub fn prop_dec_rect(row: usize) -> Rect { Rect::from_xywh(834, prop_row_y(row), 28, 22) }
pub fn prop_inc_rect(row: usize) -> Rect { Rect::from_xywh(866, prop_row_y(row), 28, 22) }

pub fn ik_select_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(674 + col * 112, 258 + row * 26, 108, 22)
}

pub fn ik_step_row_y(row: usize) -> i32 {
    312 + (row as i32) * 24
}

pub fn ik_slider_rect(row: usize) -> Rect { Rect::from_xywh(674, ik_step_row_y(row), 156, 22) }
pub fn ik_x_dec_rect() -> Rect { Rect::from_xywh(834, ik_step_row_y(0), 28, 22) }
pub fn ik_x_inc_rect() -> Rect { Rect::from_xywh(866, ik_step_row_y(0), 28, 22) }
pub fn ik_y_dec_rect() -> Rect { Rect::from_xywh(834, ik_step_row_y(1), 28, 22) }
pub fn ik_y_inc_rect() -> Rect { Rect::from_xywh(866, ik_step_row_y(1), 28, 22) }

pub fn path_input_rect() -> Rect { Rect::from_xywh(674, 378, 220, 24) }

// ============================================================================
// Bottom Keyframe Dopesheet Timeline (`x = 0..900`, `y = 410..574`)
// ============================================================================

pub fn clip_tab_rect(idx: usize) -> Rect {
    Rect::from_xywh(6 + (idx as i32) * 53, 414, 50, 26)
}

pub fn prev_frame_rect() -> Rect { Rect::from_xywh(168, 414, 32, 26) }
pub fn play_btn_rect() -> Rect { Rect::from_xywh(203, 414, 74, 26) }
pub fn next_frame_rect() -> Rect { Rect::from_xywh(280, 414, 32, 26) }
pub fn loop_btn_rect() -> Rect { Rect::from_xywh(316, 414, 48, 26) }

pub fn insert_key_rect() -> Rect { Rect::from_xywh(372, 414, 68, 26) }
pub fn delete_key_rect() -> Rect { Rect::from_xywh(443, 414, 64, 26) }

pub fn curve_linear_rect() -> Rect { Rect::from_xywh(516, 414, 56, 26) }
pub fn curve_ease_rect() -> Rect { Rect::from_xywh(575, 414, 62, 26) }
pub fn curve_stepped_rect() -> Rect { Rect::from_xywh(640, 414, 64, 26) }

pub fn timeline_frames_rect() -> Rect {
    Rect::from_xywh(130, 442, (CLIP_FRAMES as i32) * 47 + 2, 26)
}

pub fn frame_col_rect(col: u8) -> Rect {
    Rect::from_xywh(132 + (col as i32) * 47, 444, 45, 22)
}

pub fn dopesheet_row_top(row: usize) -> i32 {
    468 + (row as i32) * 20
}

pub fn dopesheet_cell_rect(row: usize, col: u8) -> Rect {
    Rect::from_xywh(132 + (col as i32) * 47, dopesheet_row_top(row), 45, 18)
}

/// Hit-test a window-local pointer coordinate against all interactive controls.
pub fn hit_ui(x: i32, y: i32, visible_bones: usize, frame_count: u8) -> Option<UiTarget> {
    if export_skel_rect().contains_point(x, y) { return Some(UiTarget::ExportSkel); }
    if export_atlas_rect().contains_point(x, y) { return Some(UiTarget::ExportAtlas); }
    if export_gif_rect().contains_point(x, y) { return Some(UiTarget::ExportGif); }
    if export_sheet_rect().contains_point(x, y) { return Some(UiTarget::ExportSheet); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if add_bone_rect().contains_point(x, y) { return Some(UiTarget::AddBone); }
    if toggle_ik_rect().contains_point(x, y) { return Some(UiTarget::ToggleIk); }
    if toggle_bones_rect().contains_point(x, y) { return Some(UiTarget::ToggleBones); }
    if toggle_mesh_rect().contains_point(x, y) { return Some(UiTarget::ToggleMesh); }
    for i in 0..3 {
        if skin_rect(i).contains_point(x, y) {
            return Some(UiTarget::Skin(i));
        }
    }
    if load_skel_rect().contains_point(x, y) { return Some(UiTarget::LoadSkel); }
    if reset_rig_rect().contains_point(x, y) { return Some(UiTarget::ResetRig); }

    if bone_up_rect().contains_point(x, y) { return Some(UiTarget::BoneScrollUp); }
    if bone_dn_rect().contains_point(x, y) { return Some(UiTarget::BoneScrollDn); }
    for r in 0..visible_bones.min(VISIBLE_BONE_ROWS) {
        if bone_row_rect(r).contains_point(x, y) {
            return Some(UiTarget::BoneRow(r));
        }
    }

    if prop_dec_rect(0).contains_point(x, y) { return Some(UiTarget::RotDec); }
    if prop_inc_rect(0).contains_point(x, y) { return Some(UiTarget::RotInc); }
    if prop_dec_rect(1).contains_point(x, y) { return Some(UiTarget::LenDec); }
    if prop_inc_rect(1).contains_point(x, y) { return Some(UiTarget::LenInc); }
    if prop_dec_rect(2).contains_point(x, y) { return Some(UiTarget::OffXDec); }
    if prop_inc_rect(2).contains_point(x, y) { return Some(UiTarget::OffXInc); }
    if prop_dec_rect(3).contains_point(x, y) { return Some(UiTarget::OffYDec); }
    if prop_inc_rect(3).contains_point(x, y) { return Some(UiTarget::OffYInc); }
    if prop_dec_rect(4).contains_point(x, y) { return Some(UiTarget::ScaleDec); }
    if prop_inc_rect(4).contains_point(x, y) { return Some(UiTarget::ScaleInc); }

    for i in 0..4 {
        if ik_select_rect(i).contains_point(x, y) {
            return Some(UiTarget::IkSelect(i));
        }
    }
    if ik_x_dec_rect().contains_point(x, y) { return Some(UiTarget::IkXDec); }
    if ik_x_inc_rect().contains_point(x, y) { return Some(UiTarget::IkXInc); }
    if ik_y_dec_rect().contains_point(x, y) { return Some(UiTarget::IkYDec); }
    if ik_y_inc_rect().contains_point(x, y) { return Some(UiTarget::IkYInc); }
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }

    for i in 0..3 {
        if clip_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::ClipTab(i));
        }
    }
    if prev_frame_rect().contains_point(x, y) { return Some(UiTarget::PrevFrame); }
    if play_btn_rect().contains_point(x, y) { return Some(UiTarget::PlayPause); }
    if next_frame_rect().contains_point(x, y) { return Some(UiTarget::NextFrame); }
    if loop_btn_rect().contains_point(x, y) { return Some(UiTarget::LoopToggle); }
    if insert_key_rect().contains_point(x, y) { return Some(UiTarget::InsertKey); }
    if delete_key_rect().contains_point(x, y) { return Some(UiTarget::DeleteKey); }
    if curve_linear_rect().contains_point(x, y) { return Some(UiTarget::CurveLinear); }
    if curve_ease_rect().contains_point(x, y) { return Some(UiTarget::CurveEase); }
    if curve_stepped_rect().contains_point(x, y) { return Some(UiTarget::CurveStepped); }

    let fc = frame_count.min(CLIP_FRAMES);
    for col in 0..fc {
        if frame_col_rect(col).contains_point(x, y) {
            return Some(UiTarget::FrameCol(col));
        }
        for row in 0..DOPESHEET_ROWS {
            if dopesheet_cell_rect(row, col).contains_point(x, y) {
                return Some(UiTarget::FrameCol(col));
            }
        }
    }

    if STAGE_RECT.contains_point(x, y) {
        return Some(UiTarget::Stage);
    }
    None
}
