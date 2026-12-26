//! PoseSketch — OS-Native Semantic UI tree builder (`68` nodes, `67` interactive controls,
//! strictly `<= 96` nodes) and `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{CameraPreset, FocusField, LightPreset, PoseDocument};
use crate::layout::{self, Axis, STATUS_RECT, VIEWPORT_RECT};
use crate::render3d::DisplayMode;
use crate::skeleton::{JOINT_COUNT, JOINT_SPECS, JOINT_UI_ORDER, PosePreset};

// Stable unique non-zero semantic node IDs
pub const NID_SAVE: u32 = 10;
pub const NID_LOAD: u32 = 11;
pub const NID_EXPORT_PNG: u32 = 12;
pub const NID_EXPORT_SVG: u32 = 13;
pub const NID_UNDO: u32 = 14;
pub const NID_REDO: u32 = 15;
pub const NID_MIRROR: u32 = 16;
pub const NID_RESET_POSE: u32 = 17;

pub const NID_MODE_BASE: u32 = 20; // 20..=23 (4 display modes)
pub const NID_CAM_PRESET_BASE: u32 = 24; // 24..=27 (4 camera presets)
pub const NID_GRID_TOGGLE: u32 = 28;
pub const NID_HANDLES_TOGGLE: u32 = 29;

pub const NID_POSE_PRESET_BASE: u32 = 30; // 30..=37 (8 pose presets)

pub const NID_CAM_YAW_DEC: u32 = 40;
pub const NID_CAM_YAW_INC: u32 = 41;
pub const NID_CAM_PITCH_DEC: u32 = 42;
pub const NID_CAM_PITCH_INC: u32 = 43;
pub const NID_CAM_ZOOM_DEC: u32 = 44;
pub const NID_CAM_ZOOM_INC: u32 = 45;

pub const NID_LIGHT_AZ_DEC: u32 = 46;
pub const NID_LIGHT_AZ_INC: u32 = 47;
pub const NID_LIGHT_EL_DEC: u32 = 48;
pub const NID_LIGHT_EL_INC: u32 = 49;
pub const NID_LIGHT_PRESET_BASE: u32 = 50; // 50..=52 (3 key light presets)
pub const NID_PATH_INPUT: u32 = 53;

pub const NID_JOINT_BASE: u32 = 60; // 60..=77 (18 joints, indexed by joint_idx)
pub const NID_PITCH_DEC: u32 = 80;
pub const NID_PITCH_INC: u32 = 81;
pub const NID_YAW_DEC: u32 = 82;
pub const NID_YAW_INC: u32 = 83;
pub const NID_ROLL_DEC: u32 = 84;
pub const NID_ROLL_INC: u32 = 85;
pub const NID_RESET_JOINT: u32 = 86;
pub const NID_STEP_TOGGLE: u32 = 87;

pub const NID_STAGE: u32 = 90;
pub const NID_STATUS: u32 = 91;

/// Build the bounded (`68` nodes, `67` interactive controls, `<= 96` max) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &PoseDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Studio Toolbar (18 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Pose (.pose.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Pose (.pose.json)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Studio Reference PNG", true, false);
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Vector Line-Art SVG", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_MIRROR, layout::mirror_rect(), "Mirror Pose Left/Right (M)", true, false);
    tree.button(NID_RESET_POSE, layout::reset_pose_rect(), "Reset Pose to Standing (R)", true, false);

    for (i, mode) in DisplayMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Display: {}", mode.name());
        tree.button(
            NID_MODE_BASE + i as u32,
            layout::display_mode_rect(i),
            &lbl,
            true,
            doc.display_mode == mode,
        );
    }

    for (i, cp) in CameraPreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Camera: {}", cp.name());
        let st = cp.state();
        let active = doc.camera.yaw_deg == st.yaw_deg && doc.camera.pitch_deg == st.pitch_deg;
        tree.button(
            NID_CAM_PRESET_BASE + i as u32,
            layout::cam_preset_rect(i),
            &lbl,
            true,
            active,
        );
    }

    tree.checkbox(NID_GRID_TOGGLE, layout::grid_toggle_rect(), "Perspective Floor Grid (G)", doc.grid_visible, true);
    tree.checkbox(NID_HANDLES_TOGGLE, layout::handles_toggle_rect(), "3D Joint Handles (H)", doc.show_handles, true);

    // 2. Left Panel: 8 Pose Presets + Orbit Camera + Key Light + Preset Path (22 interactive controls)
    for (i, preset) in PosePreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Pose Preset: {}", preset.name());
        tree.button(
            NID_POSE_PRESET_BASE + i as u32,
            layout::pose_preset_rect(i),
            &lbl,
            true,
            doc.active_preset == Some(preset),
        );
    }

    tree.button(NID_CAM_YAW_DEC, layout::cam_yaw_dec_rect(), "Orbit Camera Yaw -15 deg", true, false);
    tree.button(NID_CAM_YAW_INC, layout::cam_yaw_inc_rect(), "Orbit Camera Yaw +15 deg", true, false);
    tree.button(NID_CAM_PITCH_DEC, layout::cam_pitch_dec_rect(), "Orbit Camera Pitch -10 deg", true, false);
    tree.button(NID_CAM_PITCH_INC, layout::cam_pitch_inc_rect(), "Orbit Camera Pitch +10 deg", true, false);
    tree.button(NID_CAM_ZOOM_DEC, layout::cam_zoom_dec_rect(), "Camera Zoom Out", doc.camera.zoom_pct > 55, false);
    tree.button(NID_CAM_ZOOM_INC, layout::cam_zoom_inc_rect(), "Camera Zoom In", doc.camera.zoom_pct < 180, false);

    tree.button(NID_LIGHT_AZ_DEC, layout::light_az_dec_rect(), "Key Light Azimuth -20 deg", true, false);
    tree.button(NID_LIGHT_AZ_INC, layout::light_az_inc_rect(), "Key Light Azimuth +20 deg", true, false);
    tree.button(NID_LIGHT_EL_DEC, layout::light_el_dec_rect(), "Key Light Elevation -15 deg", doc.light.elevation_deg > 12, false);
    tree.button(NID_LIGHT_EL_INC, layout::light_el_inc_rect(), "Key Light Elevation +15 deg", doc.light.elevation_deg < 85, false);

    for (i, lp) in LightPreset::ALL.iter().copied().enumerate() {
        let st = lp.state();
        let active = doc.light.azimuth_deg == st.azimuth_deg && doc.light.elevation_deg == st.elevation_deg;
        tree.button(
            NID_LIGHT_PRESET_BASE + i as u32,
            layout::light_preset_rect(i),
            lp.name(),
            true,
            active,
        );
    }

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Pose Preset Path (.pose.json)",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 3. Right Panel: 18-Joint Skeleton Grid + FK Pitch/Yaw/Roll Steppers (26 interactive controls)
    for &jidx in &JOINT_UI_ORDER {
        let a = doc.pose.angles[jidx];
        let lbl = format!("Joint: {}", JOINT_SPECS[jidx].name);
        let val = format!("X:{} Y:{} Z:{}", a.pitch, a.yaw, a.roll);
        tree.list_item(
            NID_JOINT_BASE + jidx as u32,
            layout::joint_btn_rect(jidx),
            &lbl,
            &val,
            doc.selected_joint == jidx,
        );
    }

    let jname = JOINT_SPECS[doc.selected_joint].name;
    let step = doc.angle_step;
    tree.button(NID_PITCH_DEC, layout::axis_dec_rect(Axis::PitchX), &format!("{} Pitch X -{} deg", jname, step), true, false);
    tree.button(NID_PITCH_INC, layout::axis_inc_rect(Axis::PitchX), &format!("{} Pitch X +{} deg", jname, step), true, false);
    tree.button(NID_YAW_DEC, layout::axis_dec_rect(Axis::YawY), &format!("{} Yaw Y -{} deg", jname, step), true, false);
    tree.button(NID_YAW_INC, layout::axis_inc_rect(Axis::YawY), &format!("{} Yaw Y +{} deg", jname, step), true, false);
    tree.button(NID_ROLL_DEC, layout::axis_dec_rect(Axis::RollZ), &format!("{} Roll Z -{} deg", jname, step), true, false);
    tree.button(NID_ROLL_INC, layout::axis_inc_rect(Axis::RollZ), &format!("{} Roll Z +{} deg", jname, step), true, false);

    tree.button(NID_RESET_JOINT, layout::reset_joint_rect(), &format!("Reset Joint {}", jname), true, false);
    tree.button(NID_STEP_TOGGLE, layout::step_toggle_rect(), &format!("FK Step Size: {} deg", step), true, false);

    // 4. Center 3D Mannequin Stage + Status Bar (1 interactive document + 1 status label)
    let stage_val = format!(
        "{} | {} | Cam({},{},{}%) | Light({},{}) | Sel:{}",
        doc.pose_name,
        doc.display_mode.short_label(),
        doc.camera.yaw_deg,
        doc.camera.pitch_deg,
        doc.camera.zoom_pct,
        doc.light.azimuth_deg,
        doc.light.elevation_deg,
        jname
    );
    tree.document(NID_STAGE, VIEWPORT_RECT, "3D Mannequin Stage", &stage_val, doc.focus == FocusField::None);
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming OS-Native Semantic action (`OP_SEMANTIC_ACT`) against `PoseDocument`.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut PoseDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select);

    match node_id {
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_pose_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_pose_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_MIRROR if is_click => {
            doc.mirror_pose();
            SemanticOutcome::Ok
        }
        NID_RESET_POSE if is_click => {
            doc.reset_pose();
            SemanticOutcome::Ok
        }
        id if (NID_MODE_BASE..NID_MODE_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_MODE_BASE) as usize;
            doc.set_display_mode(DisplayMode::ALL[idx]);
            SemanticOutcome::Ok
        }
        id if (NID_CAM_PRESET_BASE..NID_CAM_PRESET_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_CAM_PRESET_BASE) as usize;
            doc.apply_camera_preset(CameraPreset::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_GRID_TOGGLE if is_toggle => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }
        NID_HANDLES_TOGGLE if is_toggle => {
            doc.toggle_handles();
            SemanticOutcome::Ok
        }
        id if (NID_POSE_PRESET_BASE..NID_POSE_PRESET_BASE + PosePreset::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_POSE_PRESET_BASE) as usize;
            doc.apply_pose_preset(PosePreset::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_CAM_YAW_DEC if is_click => {
            doc.orbit_camera(-15, 0, true);
            SemanticOutcome::Ok
        }
        NID_CAM_YAW_INC if is_click => {
            doc.orbit_camera(15, 0, true);
            SemanticOutcome::Ok
        }
        NID_CAM_PITCH_DEC if is_click => {
            doc.orbit_camera(0, -10, true);
            SemanticOutcome::Ok
        }
        NID_CAM_PITCH_INC if is_click => {
            doc.orbit_camera(0, 10, true);
            SemanticOutcome::Ok
        }
        NID_CAM_ZOOM_DEC if is_click => {
            doc.adjust_zoom(-10);
            SemanticOutcome::Ok
        }
        NID_CAM_ZOOM_INC if is_click => {
            doc.adjust_zoom(10);
            SemanticOutcome::Ok
        }
        NID_LIGHT_AZ_DEC if is_click => {
            doc.adjust_light(-20, 0, true);
            SemanticOutcome::Ok
        }
        NID_LIGHT_AZ_INC if is_click => {
            doc.adjust_light(20, 0, true);
            SemanticOutcome::Ok
        }
        NID_LIGHT_EL_DEC if is_click => {
            doc.adjust_light(0, -15, true);
            SemanticOutcome::Ok
        }
        NID_LIGHT_EL_INC if is_click => {
            doc.adjust_light(0, 15, true);
            SemanticOutcome::Ok
        }
        id if (NID_LIGHT_PRESET_BASE..NID_LIGHT_PRESET_BASE + 3).contains(&id) && is_click => {
            let idx = (id - NID_LIGHT_PRESET_BASE) as usize;
            doc.apply_light_preset(LightPreset::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Preset path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_JOINT_BASE..NID_JOINT_BASE + JOINT_COUNT as u32).contains(&id) && is_click => {
            doc.select_joint((id - NID_JOINT_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_PITCH_DEC if is_click => {
            let s = doc.angle_step;
            doc.adjust_selected_axis(Axis::PitchX, -s);
            SemanticOutcome::Ok
        }
        NID_PITCH_INC if is_click => {
            let s = doc.angle_step;
            doc.adjust_selected_axis(Axis::PitchX, s);
            SemanticOutcome::Ok
        }
        NID_YAW_DEC if is_click => {
            let s = doc.angle_step;
            doc.adjust_selected_axis(Axis::YawY, -s);
            SemanticOutcome::Ok
        }
        NID_YAW_INC if is_click => {
            let s = doc.angle_step;
            doc.adjust_selected_axis(Axis::YawY, s);
            SemanticOutcome::Ok
        }
        NID_ROLL_DEC if is_click => {
            let s = doc.angle_step;
            doc.adjust_selected_axis(Axis::RollZ, -s);
            SemanticOutcome::Ok
        }
        NID_ROLL_INC if is_click => {
            let s = doc.angle_step;
            doc.adjust_selected_axis(Axis::RollZ, s);
            SemanticOutcome::Ok
        }
        NID_RESET_JOINT if is_click => {
            doc.reset_selected_joint();
            SemanticOutcome::Ok
        }
        NID_STEP_TOGGLE if is_click => {
            doc.toggle_angle_step();
            SemanticOutcome::Ok
        }
        NID_STAGE => match action {
            SemanticAction::SetValue(cmd) => match doc.exec_stage_command(cmd) {
                Ok(()) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Stage cmd error: {e}");
                    SemanticOutcome::Unsupported
                }
            },
            SemanticAction::Invoke => {
                doc.orbit_camera(15, 0, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
