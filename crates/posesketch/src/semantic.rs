//! PoseSketch — OS-Native Semantic Control v3 tree builder (`78` nodes, `77` interactive
//! controls, strictly `<= 96` nodes, zero overlap, `NID_APP_CTL` `id=1`, `Role::Canvas`,
//! `Role::ScrollArea` with `parent_id`, `Role::Slider` controls, declarative `COMMANDS` +
//! `schema_json`) and `OP_SEMANTIC_ACT` router handling all 8 `SemanticAction` variants.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{
    CameraPreset, FocusField, LightPreset, PoseDocument, DEFAULT_PNG_PATH, DEFAULT_SVG_PATH,
};
use crate::layout::{self, Axis, APP_CTL_RECT, JOINTS_LIST_HDR, STATUS_RECT, VIEWPORT_RECT};
use crate::render3d::DisplayMode;
use crate::skeleton::{PosePreset, JOINT_COUNT, JOINT_SPECS, JOINT_UI_ORDER};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved by `app_semantic`)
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

// Left panel semantic sliders (54..=58) & Right panel joints ScrollArea parent (59)
pub const NID_CAM_YAW_SLIDER: u32 = 54;
pub const NID_CAM_PITCH_SLIDER: u32 = 55;
pub const NID_CAM_ZOOM_SLIDER: u32 = 56;
pub const NID_LIGHT_AZ_SLIDER: u32 = 57;
pub const NID_LIGHT_EL_SLIDER: u32 = 58;
pub const NID_JOINTS_LIST: u32 = 59;

pub const NID_JOINT_BASE: u32 = 60; // 60..=77 (18 joints, parent = NID_JOINTS_LIST)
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

// Right panel FK Euler scrub-bar sliders (92..=94)
pub const NID_PITCH_SLIDER: u32 = 92;
pub const NID_YAW_SLIDER: u32 = 93;
pub const NID_ROLL_SLIDER: u32 = 94;

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "pose",
        args: "<hero|standing|running|slash|sitting|crouch|jump|tpose|reset>",
        summary: "Load one of 8 artist pose presets",
    },
    CommandSpec {
        verb: "joint.select",
        args: "<idx|name>",
        summary: "Select skeleton joint by index or name",
    },
    CommandSpec {
        verb: "joint.set",
        args: "<idx|name> <pitch> <yaw> <roll>",
        summary: "Set exact FK Euler angles in degrees",
    },
    CommandSpec {
        verb: "joint.adjust",
        args: "<pitch|yaw|roll> <+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust selected joint axis angle",
    },
    CommandSpec {
        verb: "joint.reset",
        args: "",
        summary: "Reset selected joint angles to zero",
    },
    CommandSpec {
        verb: "mirror",
        args: "",
        summary: "Mirror 3D pose Left <-> Right",
    },
    CommandSpec {
        verb: "step",
        args: "<5|15|toggle>",
        summary: "Set FK angle increment step",
    },
    CommandSpec {
        verb: "camera.preset",
        args: "<3/4|front|side|low>",
        summary: "Apply studio camera angle preset",
    },
    CommandSpec {
        verb: "camera.orbit",
        args: "<yaw> <pitch> | dyaw=<N> dpitch=<N>",
        summary: "Set or orbit 3D camera yaw/pitch",
    },
    CommandSpec {
        verb: "camera.zoom",
        args: "<+N|-N|=N|in|out|min|max>",
        summary: "Adjust camera zoom (55..180%)",
    },
    CommandSpec {
        verb: "light.preset",
        args: "<rembrandt|top|rim>",
        summary: "Apply 3D studio key light preset",
    },
    CommandSpec {
        verb: "light.set",
        args: "<az> <el> | daz=<N> del=<N>",
        summary: "Set or adjust key light angles",
    },
    CommandSpec {
        verb: "mode",
        args: "<clay|wire|silh|7.5h>",
        summary: "Switch 3D viewport display mode",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle studio floor grid",
    },
    CommandSpec {
        verb: "handles",
        args: "<on|off|toggle>",
        summary: "Toggle 3D joint pin handles",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last pose/camera/light edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "path",
        args: "<file_path>",
        summary: "Set .pose.json file path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save pose scene to .pose.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load pose scene from .pose.json",
    },
    CommandSpec {
        verb: "export.png",
        args: "",
        summary: "Export clean reference PNG",
    },
    CommandSpec {
        verb: "export.svg",
        args: "",
        summary: "Export vector line-art SVG",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show PoseSketch command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full studio status summary",
    },
];

/// Compact valid JSON schema (`<= 8 KiB`) for PoseSketch commands and live controls.
pub fn schema_json(doc: &PoseDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("posesketch", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`78` nodes, `77` interactive controls, `<= 96` max) OS-Native Semantic Tree v3.
pub fn build_semantic_tree(doc: &PoseDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let jname = JOINT_SPECS[doc.selected_joint].name;

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {} | Cam({},{},{}%) | Light({},{}) | {}",
        doc.pose_name,
        doc.display_mode.short_label(),
        doc.camera.yaw_deg,
        doc.camera.pitch_deg,
        doc.camera.zoom_pct,
        doc.light.azimuth_deg,
        doc.light.elevation_deg,
        jname
    );
    tree.app_control(APP_CTL_RECT, "PoseSketch Control", &ctl_summary);

    // 1. Top Studio Toolbar (18 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Pose (.pose.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Pose (.pose.json)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Reference PNG", true, false);
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Line-Art SVG", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_MIRROR, layout::mirror_rect(), "Mirror Pose L/R (M)", true, false);
    tree.button(NID_RESET_POSE, layout::reset_pose_rect(), "Reset Standing (R)", true, false);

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

    tree.checkbox(NID_GRID_TOGGLE, layout::grid_toggle_rect(), "Floor Grid (G)", doc.grid_visible, true);
    tree.checkbox(NID_HANDLES_TOGGLE, layout::handles_toggle_rect(), "Joint Handles (H)", doc.show_handles, true);

    // 2. Left Panel: 8 Pose Presets + Orbit Camera + Key Light + Sliders + Preset Path
    for (i, preset) in PosePreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Pose: {}", preset.name());
        tree.button(
            NID_POSE_PRESET_BASE + i as u32,
            layout::pose_preset_rect(i),
            &lbl,
            true,
            doc.active_preset == Some(preset),
        );
    }

    tree.button(NID_CAM_YAW_DEC, layout::cam_yaw_dec_rect(), "Cam Yaw -15", true, false);
    tree.slider(
        NID_CAM_YAW_SLIDER,
        layout::cam_yaw_val_rect(),
        "Camera Yaw",
        &format!("{} deg", doc.camera.yaw_deg),
        true,
        false,
    );
    tree.button(NID_CAM_YAW_INC, layout::cam_yaw_inc_rect(), "Cam Yaw +15", true, false);

    tree.button(NID_CAM_PITCH_DEC, layout::cam_pitch_dec_rect(), "Cam Pitch -10", true, false);
    tree.slider(
        NID_CAM_PITCH_SLIDER,
        layout::cam_pitch_val_rect(),
        "Camera Pitch",
        &format!("{} deg", doc.camera.pitch_deg),
        true,
        false,
    );
    tree.button(NID_CAM_PITCH_INC, layout::cam_pitch_inc_rect(), "Cam Pitch +10", true, false);

    tree.button(NID_CAM_ZOOM_DEC, layout::cam_zoom_dec_rect(), "Cam Zoom Out", doc.camera.zoom_pct > 55, false);
    tree.slider(
        NID_CAM_ZOOM_SLIDER,
        layout::cam_zoom_val_rect(),
        "Camera Zoom",
        &format!("{}%", doc.camera.zoom_pct),
        true,
        false,
    );
    tree.button(NID_CAM_ZOOM_INC, layout::cam_zoom_inc_rect(), "Cam Zoom In", doc.camera.zoom_pct < 180, false);

    tree.button(NID_LIGHT_AZ_DEC, layout::light_az_dec_rect(), "Light Az -20", true, false);
    tree.slider(
        NID_LIGHT_AZ_SLIDER,
        layout::light_az_val_rect(),
        "Key Light Azimuth",
        &format!("{} deg", doc.light.azimuth_deg),
        true,
        false,
    );
    tree.button(NID_LIGHT_AZ_INC, layout::light_az_inc_rect(), "Light Az +20", true, false);

    tree.button(NID_LIGHT_EL_DEC, layout::light_el_dec_rect(), "Light El -15", doc.light.elevation_deg > 12, false);
    tree.slider(
        NID_LIGHT_EL_SLIDER,
        layout::light_el_val_rect(),
        "Key Light Elevation",
        &format!("{} deg", doc.light.elevation_deg),
        true,
        false,
    );
    tree.button(NID_LIGHT_EL_INC, layout::light_el_inc_rect(), "Light El +15", doc.light.elevation_deg < 85, false);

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
        "Pose Path (.pose.json)",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 3. Right Panel: ScrollArea header + 18-Joint Skeleton Grid + FK Steppers & Sliders
    let joints_val = format!("{} ({}/{})", jname, doc.selected_joint + 1, JOINT_COUNT);
    tree.scrollarea(NID_JOINTS_LIST, JOINTS_LIST_HDR, "Skeleton Joints", &joints_val);

    for &jidx in &JOINT_UI_ORDER {
        let a = doc.pose.angles[jidx];
        let lbl = format!("Joint: {}", JOINT_SPECS[jidx].name);
        let val = format!("X:{} Y:{} Z:{}", a.pitch, a.yaw, a.roll);
        tree.list_item_in(
            NID_JOINT_BASE + jidx as u32,
            NID_JOINTS_LIST,
            layout::joint_btn_rect(jidx),
            &lbl,
            &val,
            doc.selected_joint == jidx,
        );
    }

    let step = doc.angle_step;
    let sel_a = doc.pose.angles[doc.selected_joint];
    tree.button(NID_PITCH_DEC, layout::axis_dec_rect(Axis::PitchX), &format!("{} Pitch -{}", jname, step), true, false);
    tree.slider(
        NID_PITCH_SLIDER,
        layout::axis_bar_rect(Axis::PitchX),
        "Joint Pitch X",
        &format!("{} deg", sel_a.pitch),
        true,
        false,
    );
    tree.button(NID_PITCH_INC, layout::axis_inc_rect(Axis::PitchX), &format!("{} Pitch +{}", jname, step), true, false);

    tree.button(NID_YAW_DEC, layout::axis_dec_rect(Axis::YawY), &format!("{} Yaw -{}", jname, step), true, false);
    tree.slider(
        NID_YAW_SLIDER,
        layout::axis_bar_rect(Axis::YawY),
        "Joint Yaw Y",
        &format!("{} deg", sel_a.yaw),
        true,
        false,
    );
    tree.button(NID_YAW_INC, layout::axis_inc_rect(Axis::YawY), &format!("{} Yaw +{}", jname, step), true, false);

    tree.button(NID_ROLL_DEC, layout::axis_dec_rect(Axis::RollZ), &format!("{} Roll -{}", jname, step), true, false);
    tree.slider(
        NID_ROLL_SLIDER,
        layout::axis_bar_rect(Axis::RollZ),
        "Joint Roll Z",
        &format!("{} deg", sel_a.roll),
        true,
        false,
    );
    tree.button(NID_ROLL_INC, layout::axis_inc_rect(Axis::RollZ), &format!("{} Roll +{}", jname, step), true, false);

    tree.button(NID_RESET_JOINT, layout::reset_joint_rect(), &format!("Reset {}", jname), true, false);
    tree.button(NID_STEP_TOGGLE, layout::step_toggle_rect(), &format!("FK Step {} deg", step), true, false);

    // 4. Center 3D Mannequin Stage (`Role::Canvas`) + Status Bar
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
    let mut stage_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        stage_st |= ST_FOCUSED;
    }
    tree.push(
        NID_STAGE,
        Role::Canvas,
        stage_st,
        VIEWPORT_RECT,
        "3D Mannequin Stage",
        &stage_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_axis_name(s: &str) -> Option<Axis> {
    let t = s.trim();
    if verb_eq(t, "pitch") || verb_eq(t, "x") || verb_eq(t, "pitchx") {
        Some(Axis::PitchX)
    } else if verb_eq(t, "yaw") || verb_eq(t, "y") || verb_eq(t, "yawy") {
        Some(Axis::YawY)
    } else if verb_eq(t, "roll") || verb_eq(t, "z") || verb_eq(t, "rollz") {
        Some(Axis::RollZ)
    } else {
        None
    }
}

fn handle_axis_adjust(doc: &mut PoseDocument, axis: Axis, raw: &str) -> SemanticOutcome {
    let clean = raw
        .trim()
        .strip_suffix("deg")
        .or_else(|| raw.trim().strip_suffix("DEG"))
        .unwrap_or(raw.trim())
        .trim();
    let cur = match axis {
        Axis::PitchX => doc.pose.angles[doc.selected_joint].pitch as i32,
        Axis::YawY => doc.pose.angles[doc.selected_joint].yaw as i32,
        Axis::RollZ => doc.pose.angles[doc.selected_joint].roll as i32,
    };
    let Some(next) = parse_adjust_delta(clean, cur, doc.angle_step as i32, -175, 175) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_selected_axis_with_undo(axis, next as i16);
    SemanticOutcome::Ok
}

fn handle_cam_zoom_arg(doc: &mut PoseDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if verb_eq(s, "in") {
        doc.adjust_zoom(10);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        doc.adjust_zoom(-10);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(clean, doc.camera.zoom_pct, 10, 55, 180) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_camera_zoom(next);
    SemanticOutcome::Ok
}

fn handle_stage_scroll(doc: &mut PoseDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") {
        doc.orbit_camera(-15, 0, true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.orbit_camera(15, 0, true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        doc.orbit_camera(0, 10, true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.orbit_camera(0, -10, true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        doc.adjust_zoom(10);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        doc.adjust_zoom(-10);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") {
        doc.apply_camera_preset(CameraPreset::Hero34);
        return SemanticOutcome::Ok;
    }
    if let Some(next_z) = parse_adjust_delta(s, doc.camera.zoom_pct, 10, 55, 180) {
        doc.set_camera_zoom(next_z);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_joints_scroll(doc: &mut PoseDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur_slot = JOINT_UI_ORDER
        .iter()
        .position(|&j| j == doc.selected_joint)
        .unwrap_or(0);
    let max_slot = JOINT_COUNT - 1;
    let next_slot = if verb_eq(s, "up") || verb_eq(s, "prev") {
        cur_slot.saturating_sub(1)
    } else if verb_eq(s, "down") || verb_eq(s, "next") {
        (cur_slot + 1).min(max_slot)
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        cur_slot.saturating_sub(4)
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        (cur_slot + 4).min(max_slot)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_slot
    } else if let Some(v) = parse_adjust_delta(s, cur_slot as i32, 1, 0, max_slot as i32) {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    doc.select_joint(JOINT_UI_ORDER[next_slot]);
    SemanticOutcome::Ok
}

fn save_pose_logged<F: FsBackend>(doc: &mut PoseDocument, fs: &mut F, actor: LogActor) {
    let path = doc.file_path.clone();
    match doc.save_pose_to_fs(fs) {
        Ok(n) => doc
            .sem_log
            .log_file(0, actor, "pose.save", &path, &format!("{}B", n)),
        Err(e) => {
            doc.status = format!("Save failed: {e}");
            doc.sem_log
                .log_error(0, NID_SAVE, "pose.save", &path, &e);
        }
    }
}

fn load_pose_logged<F: FsBackend>(doc: &mut PoseDocument, fs: &F, actor: LogActor) {
    let path = doc.file_path.clone();
    match doc.load_pose_from_fs(fs) {
        Ok(()) => {
            let pname = doc.pose_name.clone();
            doc.sem_log.log_file(0, actor, "pose.load", &path, &pname);
        }
        Err(e) => {
            doc.status = format!("Load failed: {e}");
            doc.sem_log
                .log_error(0, NID_LOAD, "pose.load", &path, &e);
        }
    }
}

fn export_png_logged<F: FsBackend>(doc: &mut PoseDocument, fs: &mut F, actor: LogActor) {
    match doc.export_png_to_fs(fs) {
        Ok(n) => doc.sem_log.log_file(
            0,
            actor,
            "export.png",
            DEFAULT_PNG_PATH,
            &format!("{}B", n),
        ),
        Err(e) => {
            doc.status = format!("PNG export failed: {e}");
            doc.sem_log
                .log_error(0, NID_EXPORT_PNG, "export.png", DEFAULT_PNG_PATH, &e);
        }
    }
}

fn export_svg_logged<F: FsBackend>(doc: &mut PoseDocument, fs: &mut F, actor: LogActor) {
    match doc.export_svg_to_fs(fs) {
        Ok(n) => doc.sem_log.log_file(
            0,
            actor,
            "export.svg",
            DEFAULT_SVG_PATH,
            &format!("{}B", n),
        ),
        Err(e) => {
            doc.status = format!("SVG export failed: {e}");
            doc.sem_log
                .log_error(0, NID_EXPORT_SVG, "export.svg", DEFAULT_SVG_PATH, &e);
        }
    }
}

/// Execute a Semantic Control v3 command string against `PoseDocument`.
pub fn execute_command<F: FsBackend>(
    doc: &mut PoseDocument,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "pose") {
        let a = args.trim();
        if verb_eq(a, "reset") {
            doc.reset_pose();
            return SemanticOutcome::Ok;
        }
        let Some(preset) = PosePreset::from_name_fuzzy(a) else {
            return SemanticOutcome::Unsupported;
        };
        doc.apply_pose_preset(preset);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "joint.select") {
        return if doc.select_joint_by_query(args) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "joint.set") || verb_eq(verb, "joint") {
        let parts: Vec<&str> = args.split_whitespace().collect();
        if parts.len() < 4 {
            return SemanticOutcome::Unsupported;
        }
        if !doc.select_joint_by_query(parts[0]) {
            return SemanticOutcome::Unsupported;
        }
        let (Ok(p), Ok(y), Ok(r)) = (
            parts[1].parse::<i16>(),
            parts[2].parse::<i16>(),
            parts[3].parse::<i16>(),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        let idx = doc.selected_joint;
        doc.set_joint_angles(idx, p, y, r);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "joint.adjust") {
        let (axis_tok, rest) = parse_command_line(args);
        let Some(axis) = parse_axis_name(axis_tok) else {
            return SemanticOutcome::Unsupported;
        };
        return handle_axis_adjust(doc, axis, rest);
    }

    if verb_eq(verb, "joint.reset") {
        doc.reset_selected_joint();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mirror") {
        doc.mirror_pose();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "step") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_angle_step();
            return SemanticOutcome::Ok;
        }
        let Ok(step) = a.parse::<i16>() else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.set_angle_step(step) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "camera.preset") {
        let a = args.trim();
        let preset = if verb_eq(a, "3/4") || verb_eq(a, "hero") || verb_eq(a, "3/4 hero") || a == "0" {
            CameraPreset::Hero34
        } else if verb_eq(a, "front") || a == "1" {
            CameraPreset::Front
        } else if verb_eq(a, "side") || a == "2" {
            CameraPreset::Side
        } else if verb_eq(a, "low") || verb_eq(a, "low angle") || verb_eq(a, "low_angle") || a == "3" {
            CameraPreset::LowAngle
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.apply_camera_preset(preset);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "camera.orbit") || verb_eq(verb, "orbit") {
        let dyaw_arg = parse_kv_arg(args, "dyaw");
        let dpitch_arg = parse_kv_arg(args, "dpitch");
        if dyaw_arg.is_some() || dpitch_arg.is_some() {
            let dy = match dyaw_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            let dp = match dpitch_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            doc.orbit_camera(dy, dp, true);
            return SemanticOutcome::Ok;
        }
        let parts: Vec<&str> = args.split_whitespace().collect();
        if parts.len() >= 2 {
            let (Ok(yaw), Ok(pitch)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>()) else {
                return SemanticOutcome::Unsupported;
            };
            doc.push_undo();
            doc.camera.yaw_deg = yaw;
            doc.camera.pitch_deg = pitch;
            doc.camera.clamp();
            doc.render_dirty = true;
            doc.status = format!(
                "Camera set Yaw:{}° Pitch:{}°",
                doc.camera.yaw_deg, doc.camera.pitch_deg
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "camera.zoom") || verb_eq(verb, "zoom") {
        return handle_cam_zoom_arg(doc, args);
    }

    if verb_eq(verb, "light.preset") {
        let a = args.trim();
        let preset = if verb_eq(a, "rembrandt") || verb_eq(a, "rembr") || a == "0" {
            LightPreset::Rembrandt
        } else if verb_eq(a, "top") || verb_eq(a, "top_key") || a == "1" {
            LightPreset::TopKey
        } else if verb_eq(a, "rim") || verb_eq(a, "rim_back") || a == "2" {
            LightPreset::RimBack
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.apply_light_preset(preset);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "light.set") || verb_eq(verb, "light") {
        let daz_arg = parse_kv_arg(args, "daz");
        let del_arg = parse_kv_arg(args, "del");
        if daz_arg.is_some() || del_arg.is_some() {
            let daz = match daz_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            let del = match del_arg {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            doc.adjust_light(daz, del, true);
            return SemanticOutcome::Ok;
        }
        let parts: Vec<&str> = args.split_whitespace().collect();
        if parts.len() >= 2 {
            let (Ok(az), Ok(el)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>()) else {
                return SemanticOutcome::Unsupported;
            };
            doc.push_undo();
            doc.light.azimuth_deg = az;
            doc.light.elevation_deg = el;
            doc.light.clamp();
            doc.render_dirty = true;
            doc.status = format!(
                "Light set Az:{}° El:{}°",
                doc.light.azimuth_deg, doc.light.elevation_deg
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "mode") {
        let Some(mode) = DisplayMode::from_key(args.trim()) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_display_mode(mode);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_grid();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.set_grid_visible(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.set_grid_visible(false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "handles") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_handles();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.set_show_handles(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.set_show_handles(false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = args.trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Preset path set: {}", doc.file_path);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        save_pose_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        load_pose_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.png") {
        export_png_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.svg") {
        export_svg_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: pose joint.* mirror step camera.* light.* mode grid handles undo/redo save/load export.*",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let jname = JOINT_SPECS[doc.selected_joint].name;
        let a = doc.pose.angles[doc.selected_joint];
        doc.status = format!(
            "{} | {} | {}({},{},{}) | Cam({},{},{}%) | Light({},{})",
            doc.pose_name,
            doc.display_mode.short_label(),
            jname,
            a.pitch,
            a.yaw,
            a.roll,
            doc.camera.yaw_deg,
            doc.camera.pitch_deg,
            doc.camera.zoom_pct,
            doc.light.azimuth_deg,
            doc.light.elevation_deg
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming OS-Native Semantic action (`OP_SEMANTIC_ACT`) covering all 8
/// `SemanticAction` variants against `PoseDocument`.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut PoseDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root App Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(
        action,
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select
    );

    match node_id {
        NID_SAVE if is_click => {
            save_pose_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            load_pose_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            export_png_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_EXPORT_SVG if is_click => {
            export_svg_logged(doc, fs, LogActor::Agent);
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
        id if (NID_POSE_PRESET_BASE..NID_POSE_PRESET_BASE + PosePreset::ALL.len() as u32)
            .contains(&id)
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
        NID_CAM_YAW_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let clean = arg.trim().strip_suffix("deg").unwrap_or(arg.trim()).trim();
                let Some(v) = parse_adjust_delta(clean, doc.camera.yaw_deg, 15, -180, 180) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_camera_yaw(v, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_PITCH_DEC if is_click => {
            doc.orbit_camera(0, -10, true);
            SemanticOutcome::Ok
        }
        NID_CAM_PITCH_INC if is_click => {
            doc.orbit_camera(0, 10, true);
            SemanticOutcome::Ok
        }
        NID_CAM_PITCH_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let clean = arg.trim().strip_suffix("deg").unwrap_or(arg.trim()).trim();
                let Some(v) = parse_adjust_delta(clean, doc.camera.pitch_deg, 10, -55, 75) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_camera_pitch(v, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_ZOOM_DEC if is_click => {
            doc.adjust_zoom(-10);
            SemanticOutcome::Ok
        }
        NID_CAM_ZOOM_INC if is_click => {
            doc.adjust_zoom(10);
            SemanticOutcome::Ok
        }
        NID_CAM_ZOOM_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_cam_zoom_arg(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LIGHT_AZ_DEC if is_click => {
            doc.adjust_light(-20, 0, true);
            SemanticOutcome::Ok
        }
        NID_LIGHT_AZ_INC if is_click => {
            doc.adjust_light(20, 0, true);
            SemanticOutcome::Ok
        }
        NID_LIGHT_AZ_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let clean = arg.trim().strip_suffix("deg").unwrap_or(arg.trim()).trim();
                let Some(v) = parse_adjust_delta(clean, doc.light.azimuth_deg, 20, -180, 180) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_light_azimuth(v, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LIGHT_EL_DEC if is_click => {
            doc.adjust_light(0, -15, true);
            SemanticOutcome::Ok
        }
        NID_LIGHT_EL_INC if is_click => {
            doc.adjust_light(0, 15, true);
            SemanticOutcome::Ok
        }
        NID_LIGHT_EL_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let clean = arg.trim().strip_suffix("deg").unwrap_or(arg.trim()).trim();
                let Some(v) = parse_adjust_delta(clean, doc.light.elevation_deg, 15, 12, 85) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_light_elevation(v, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_JOINTS_LIST => match action {
            SemanticAction::Scroll(arg) => handle_joints_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_JOINT_BASE..NID_JOINT_BASE + JOINT_COUNT as u32).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.select_joint((id - NID_JOINT_BASE) as usize);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_joints_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_PITCH_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_axis_adjust(doc, Axis::PitchX, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_YAW_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_axis_adjust(doc, Axis::YawY, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_ROLL_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_axis_adjust(doc, Axis::RollZ, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_JOINT if is_click => {
            doc.reset_selected_joint();
            SemanticOutcome::Ok
        }
        NID_STEP_TOGGLE if is_click => {
            doc.toggle_angle_step();
            SemanticOutcome::Ok
        }
        NID_STAGE => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                let res = execute_command(doc, fs, cmd);
                if res == SemanticOutcome::Unsupported {
                    doc.status = format!("Stage cmd error: Unsupported stage command: {cmd}");
                }
                res
            }
            SemanticAction::Scroll(arg) => handle_stage_scroll(doc, arg),
            SemanticAction::Adjust(arg) => handle_cam_zoom_arg(doc, arg),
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
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => {
            // Known button IDs receiving an unsupported action should report Unsupported, not NotFound.
            let known = matches!(
                node_id,
                NID_SAVE
                    | NID_LOAD
                    | NID_EXPORT_PNG
                    | NID_EXPORT_SVG
                    | NID_UNDO
                    | NID_REDO
                    | NID_MIRROR
                    | NID_RESET_POSE
                    | NID_GRID_TOGGLE
                    | NID_HANDLES_TOGGLE
                    | NID_CAM_YAW_DEC
                    | NID_CAM_YAW_INC
                    | NID_CAM_PITCH_DEC
                    | NID_CAM_PITCH_INC
                    | NID_CAM_ZOOM_DEC
                    | NID_CAM_ZOOM_INC
                    | NID_LIGHT_AZ_DEC
                    | NID_LIGHT_AZ_INC
                    | NID_LIGHT_EL_DEC
                    | NID_LIGHT_EL_INC
                    | NID_PITCH_DEC
                    | NID_PITCH_INC
                    | NID_YAW_DEC
                    | NID_YAW_INC
                    | NID_ROLL_DEC
                    | NID_ROLL_INC
                    | NID_RESET_JOINT
                    | NID_STEP_TOGGLE
            ) || (NID_MODE_BASE..NID_MODE_BASE + 4).contains(&node_id)
                || (NID_CAM_PRESET_BASE..NID_CAM_PRESET_BASE + 4).contains(&node_id)
                || (NID_POSE_PRESET_BASE..NID_POSE_PRESET_BASE + PosePreset::ALL.len() as u32)
                    .contains(&node_id)
                || (NID_LIGHT_PRESET_BASE..NID_LIGHT_PRESET_BASE + 3).contains(&node_id);
            if known {
                SemanticOutcome::Unsupported
            } else {
                SemanticOutcome::NotFound
            }
        }
    }
}
