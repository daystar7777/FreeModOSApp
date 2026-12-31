//! BoneStudio Pro — OS-Native Semantic Control v3 Tree Builder, Command Schema,
//! and `OP_SEMANTIC_ACT` Router.
//!
//! Guarantees:
//! - Reserved `NID_APP_CTL` (`id = 1`, `Role::Command`, `CAP_COMMAND | CAP_SET_VALUE`)
//! - Hierarchical `parent_id` links (`NID_BONE_LIST` -> bone rows, `NID_FRAME_SCRUB` -> frame cols)
//! - Native `Role::Canvas` stage, `Role::ScrollArea` hierarchy, and 7 `Role::Slider` transform/IK controls
//! - Complete `COMMANDS` surface (`<= 8 KiB` compact JSON schema) + all 8 `SemanticAction` variants.

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{BoneStudioEngine, FocusField};
use crate::layout::{self, APP_CTL_RECT, STAGE_RECT, STATUS_RECT, VISIBLE_BONE_ROWS};
use crate::math::{fp_round_px, px_to_fp, Vec2Fp};
use crate::rig::{CurveMode, SkinId, CLIP_FRAMES, MAX_BONES};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_EXPORT_SKEL: u32 = 10;
pub const NID_EXPORT_ATLAS: u32 = 11;
pub const NID_EXPORT_GIF: u32 = 12;
pub const NID_EXPORT_SHEET: u32 = 13;
pub const NID_UNDO: u32 = 14;
pub const NID_REDO: u32 = 15;
pub const NID_ADD_BONE: u32 = 16;
pub const NID_TOGGLE_IK: u32 = 17;
pub const NID_TOGGLE_BONES: u32 = 18;
pub const NID_TOGGLE_MESH: u32 = 19;
pub const NID_SKIN_BASE: u32 = 20; // 20..=22
pub const NID_LOAD_SKEL: u32 = 23;
pub const NID_RESET_RIG: u32 = 24;

pub const NID_BONE_LIST: u32 = 27; // ScrollArea parent for visible bone rows
pub const NID_BONE_UP: u32 = 28;
pub const NID_BONE_DN: u32 = 29;
pub const NID_BONE_ROW_BASE: u32 = 30; // 30..=41 (12 visible bone hierarchy items)

// Inspector Sliders (CAP_ADJUST | CAP_SET_VALUE)
pub const NID_ROT_SLIDER: u32 = 42;
pub const NID_LEN_SLIDER: u32 = 43;
pub const NID_OFFX_SLIDER: u32 = 44;
pub const NID_OFFY_SLIDER: u32 = 45;
pub const NID_SCALE_SLIDER: u32 = 46;
pub const NID_IK_X_SLIDER: u32 = 47;
pub const NID_IK_Y_SLIDER: u32 = 48;

pub const NID_BONE_INFO: u32 = 49;
pub const NID_ROT_DEC: u32 = 50;
pub const NID_ROT_INC: u32 = 51;
pub const NID_LEN_DEC: u32 = 52;
pub const NID_LEN_INC: u32 = 53;
pub const NID_OFFX_DEC: u32 = 54;
pub const NID_OFFX_INC: u32 = 55;
pub const NID_OFFY_DEC: u32 = 56;
pub const NID_OFFY_INC: u32 = 57;
pub const NID_SCALE_DEC: u32 = 58;
pub const NID_SCALE_INC: u32 = 59;

pub const NID_IK_SEL_BASE: u32 = 60; // 60..=63
pub const NID_IK_X_DEC: u32 = 64;
pub const NID_IK_X_INC: u32 = 65;
pub const NID_IK_Y_DEC: u32 = 66;
pub const NID_IK_Y_INC: u32 = 67;
pub const NID_PATH_INPUT: u32 = 68;

pub const NID_CLIP_BASE: u32 = 70; // 70..=72
pub const NID_PREV_FRAME: u32 = 73;
pub const NID_PLAY_PAUSE: u32 = 74;
pub const NID_NEXT_FRAME: u32 = 75;
pub const NID_LOOP: u32 = 76;
pub const NID_INSERT_KEY: u32 = 77;
pub const NID_DELETE_KEY: u32 = 78;
pub const NID_CURVE_LINEAR: u32 = 79;
pub const NID_CURVE_EASE: u32 = 80;
pub const NID_CURVE_STEPPED: u32 = 81;

pub const NID_FRAME_SCRUB: u32 = 89; // Slider+ScrollArea parent for timeline frames
pub const NID_FRAME_BASE: u32 = 90; // 90..=105 (16 frames)
pub const NID_STAGE: u32 = 110;
pub const NID_STATUS: u32 = 111;

/// Complete declarative Semantic Control v3 command surface for BoneStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "bone.select",
        args: "<name|idx>",
        summary: "Select bone by name or index",
    },
    CommandSpec {
        verb: "bone.add",
        args: "",
        summary: "Add child bone under selected bone",
    },
    CommandSpec {
        verb: "bone.rotate",
        args: "<+N|-N|=N|inc|dec>",
        summary: "Adjust or set bone rotation (deg)",
    },
    CommandSpec {
        verb: "bone.length",
        args: "<+N|-N|=N|min|max>",
        summary: "Adjust or set bone length (px)",
    },
    CommandSpec {
        verb: "bone.offset",
        args: "x=<+N|-N|=N> [y=<+N|-N|=N>]",
        summary: "Adjust or set bone local offset (px)",
    },
    CommandSpec {
        verb: "bone.scale",
        args: "<+N|-N|=N|min|max>",
        summary: "Adjust or set bone scale (%)",
    },
    CommandSpec {
        verb: "bone.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll bone hierarchy list",
    },
    CommandSpec {
        verb: "ik.select",
        args: "<0..3|foot_l|foot_r|hand_l|hand_r>",
        summary: "Select 2-bone IK target handle",
    },
    CommandSpec {
        verb: "ik.move",
        args: "x=<N> y=<N> | dx=<N> dy=<N>",
        summary: "Move or step selected IK handle",
    },
    CommandSpec {
        verb: "ik.toggle",
        args: "<on|off|toggle>",
        summary: "Toggle 2-bone IK constraint solver",
    },
    CommandSpec {
        verb: "overlay",
        args: "<bones|mesh> <on|off|toggle>",
        summary: "Toggle bone overlay or armor mesh",
    },
    CommandSpec {
        verb: "skin",
        args: "<cobalt|crimson|emerald|0..2>",
        summary: "Switch armor skin palette",
    },
    CommandSpec {
        verb: "clip",
        args: "<walk|idle|jump|0..2>",
        summary: "Switch active animation clip",
    },
    CommandSpec {
        verb: "frame",
        args: "<1..16|prev|next|+N|-N>",
        summary: "Scrub or step timeline frame",
    },
    CommandSpec {
        verb: "play",
        args: "<on|off|toggle>",
        summary: "Play or pause animation playback",
    },
    CommandSpec {
        verb: "loop",
        args: "<on|off|toggle>",
        summary: "Toggle timeline loop playback",
    },
    CommandSpec {
        verb: "key.insert",
        args: "",
        summary: "Insert keyframe and bake pinned IK",
    },
    CommandSpec {
        verb: "key.delete",
        args: "",
        summary: "Delete keyframe at current frame",
    },
    CommandSpec {
        verb: "curve",
        args: "<linear|ease|stepped>",
        summary: "Set keyframe interpolation curve",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last rig edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone rig edit",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset Cyber-Hero rig to defaults",
    },
    CommandSpec {
        verb: "path",
        args: "<file_path>",
        summary: "Set export output path",
    },
    CommandSpec {
        verb: "export.skel",
        args: "",
        summary: "Export Spine .skel.json",
    },
    CommandSpec {
        verb: "export.atlas",
        args: "",
        summary: "Export .atlas and packed .png",
    },
    CommandSpec {
        verb: "export.gif",
        args: "",
        summary: "Export animated GIF89a",
    },
    CommandSpec {
        verb: "export.sheet",
        args: "",
        summary: "Export PNG spritesheet",
    },
    CommandSpec {
        verb: "load.skel",
        args: "",
        summary: "Load Spine .skel.json from path",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh rig and timeline status",
    },
];

pub fn visible_bone_count(eng: &BoneStudioEngine) -> usize {
    eng.bones
        .len()
        .saturating_sub(eng.bone_scroll)
        .min(VISIBLE_BONE_ROWS)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for BoneStudio Pro.
pub fn schema_json(eng: &BoneStudioEngine) -> String {
    let tree = build_semantic_tree(eng);
    app_semantic::format_schema_json("bonestudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain log entries produced inside a semantic handler into the primary logger.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

/// Build the bounded (`<= 120` nodes) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(eng: &BoneStudioEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();

    let sb = &eng.bones[eng.selected_bone];
    let wb = eng.world_pose.get(eng.selected_bone).copied().unwrap_or_default();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} F{}/{} | {} | {} | {} bones",
        eng.active_clip().name,
        eng.current_frame + 1,
        eng.active_clip().frame_count,
        sb.name,
        eng.skin.name(),
        eng.bones.len()
    );
    tree.app_control(APP_CTL_RECT, "BoneStudio Control", &ctl_summary);

    // 1. Top Toolbar (15 interactive controls)
    tree.button(NID_EXPORT_SKEL, layout::export_skel_rect(), "Export Spine JSON (.skel.json)", true, false);
    tree.button(NID_EXPORT_ATLAS, layout::export_atlas_rect(), "Export Texture Atlas (.atlas + .png)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF (.gif)", true, false);
    tree.button(NID_EXPORT_SHEET, layout::export_sheet_rect(), "Export PNG Spritesheet (.png)", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", eng.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", eng.can_redo(), false);
    tree.button(NID_ADD_BONE, layout::add_bone_rect(), "Add Child Bone", eng.bones.len() < MAX_BONES, false);

    tree.checkbox(NID_TOGGLE_IK, layout::toggle_ik_rect(), "2-Bone IK Constraints", eng.ik_enabled, true);
    tree.checkbox(NID_TOGGLE_BONES, layout::toggle_bones_rect(), "Show Bone Overlay", eng.show_bones, true);
    tree.checkbox(NID_TOGGLE_MESH, layout::toggle_mesh_rect(), "Show Armor Mesh", eng.show_mesh, true);

    for (i, skin) in SkinId::ALL.iter().copied().enumerate() {
        let lbl = format!("Skin: {}", skin.name());
        tree.tab(NID_SKIN_BASE + i as u32, layout::skin_rect(i), &lbl, eng.skin == skin, false);
    }
    tree.button(NID_LOAD_SKEL, layout::load_skel_rect(), "Load Spine JSON (.skel.json)", true, false);
    tree.button(NID_RESET_RIG, layout::reset_rig_rect(), "Reset Cyber-Hero Rig", true, false);

    // 2. Left Bone Hierarchy Panel (ScrollArea + 2 scroll buttons + visible bone rows)
    tree.button(NID_BONE_UP, layout::bone_up_rect(), "Scroll Bones Up", eng.bone_scroll > 0, false);
    tree.button(
        NID_BONE_DN,
        layout::bone_dn_rect(),
        "Scroll Bones Down",
        eng.bone_scroll + VISIBLE_BONE_ROWS < eng.bones.len(),
        false,
    );
    let bone_list_val = format!("{} bones (offset {})", eng.bones.len(), eng.bone_scroll);
    tree.push(
        NID_BONE_LIST,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout::bone_list_rect(),
        "Bone Hierarchy",
        &bone_list_val,
    );
    let vis_bones = visible_bone_count(eng);
    for row in 0..vis_bones {
        let bidx = eng.bone_scroll + row;
        let b = &eng.bones[bidx];
        let wrot = eng.world_pose.get(bidx).map(|w| w.local_rot_cdeg / 100).unwrap_or(0);
        let val = format!("rot:{} deg len:{}px", wrot, b.length_px);
        tree.list_item_in(
            NID_BONE_ROW_BASE + row as u32,
            NID_BONE_LIST,
            layout::bone_row_rect(row),
            &format!("Bone: {}", b.name),
            &val,
            eng.selected_bone == bidx,
        );
    }

    // 3. Right Inspector Panel (1 label + 7 sliders + 19 buttons/inputs)
    let info_val = format!(
        "{} | rot:{}° len:{}px off:({},{}) sc:{}%",
        sb.name,
        wb.local_rot_cdeg / 100,
        sb.length_px,
        fp_round_px(sb.x_fp),
        fp_round_px(sb.y_fp),
        sb.scale_pct
    );
    tree.label_val(NID_BONE_INFO, layout::bone_info_rect(), "Selected Bone", &info_val);

    let rot_val = format!("{} deg", sb.rot_cdeg / 100);
    tree.slider(NID_ROT_SLIDER, layout::prop_slider_rect(0), "Bone Rotation", &rot_val, true, false);
    tree.button(NID_ROT_DEC, layout::prop_dec_rect(0), "Decrease Bone Rotation (-5 deg)", true, false);
    tree.button(NID_ROT_INC, layout::prop_inc_rect(0), "Increase Bone Rotation (+5 deg)", true, false);

    let len_val = format!("{} px", sb.length_px);
    tree.slider(NID_LEN_SLIDER, layout::prop_slider_rect(1), "Bone Length", &len_val, true, false);
    tree.button(NID_LEN_DEC, layout::prop_dec_rect(1), "Decrease Bone Length (-4 px)", sb.length_px > 0, false);
    tree.button(NID_LEN_INC, layout::prop_inc_rect(1), "Increase Bone Length (+4 px)", sb.length_px < 140, false);

    let offx_val = format!("{} px", fp_round_px(sb.x_fp));
    tree.slider(NID_OFFX_SLIDER, layout::prop_slider_rect(2), "Bone Offset X", &offx_val, true, false);
    tree.button(NID_OFFX_DEC, layout::prop_dec_rect(2), "Decrease Bone Offset X (-4 px)", true, false);
    tree.button(NID_OFFX_INC, layout::prop_inc_rect(2), "Increase Bone Offset X (+4 px)", true, false);

    let offy_val = format!("{} px", fp_round_px(sb.y_fp));
    tree.slider(NID_OFFY_SLIDER, layout::prop_slider_rect(3), "Bone Offset Y", &offy_val, true, false);
    tree.button(NID_OFFY_DEC, layout::prop_dec_rect(3), "Decrease Bone Offset Y (-4 px)", true, false);
    tree.button(NID_OFFY_INC, layout::prop_inc_rect(3), "Increase Bone Offset Y (+4 px)", true, false);

    let scale_val = format!("{}%", sb.scale_pct);
    tree.slider(NID_SCALE_SLIDER, layout::prop_slider_rect(4), "Bone Scale", &scale_val, true, false);
    tree.button(NID_SCALE_DEC, layout::prop_dec_rect(4), "Decrease Bone Scale (-10%)", sb.scale_pct > 50, false);
    tree.button(NID_SCALE_INC, layout::prop_inc_rect(4), "Increase Bone Scale (+10%)", sb.scale_pct < 200, false);

    for (i, ik) in eng.ik_constraints.iter().enumerate() {
        let lbl = format!("IK Target: {}", ik.label);
        tree.button(NID_IK_SEL_BASE + i as u32, layout::ik_select_rect(i), &lbl, true, eng.selected_ik == i);
    }
    let sel_ik = &eng.ik_constraints[eng.selected_ik];
    let ik_x_val = format!("{} px", fp_round_px(sel_ik.target.x));
    let ik_y_val = format!("{} px", fp_round_px(sel_ik.target.y));
    tree.slider(NID_IK_X_SLIDER, layout::ik_slider_rect(0), "IK Target X", &ik_x_val, true, false);
    tree.button(NID_IK_X_DEC, layout::ik_x_dec_rect(), "Step IK Target X (-8 px)", true, false);
    tree.button(NID_IK_X_INC, layout::ik_x_inc_rect(), "Step IK Target X (+8 px)", true, false);
    tree.slider(NID_IK_Y_SLIDER, layout::ik_slider_rect(1), "IK Target Y", &ik_y_val, true, false);
    tree.button(NID_IK_Y_DEC, layout::ik_y_dec_rect(), "Step IK Target Y (-8 px)", true, false);
    tree.button(NID_IK_Y_INC, layout::ik_y_inc_rect(), "Step IK Target Y (+8 px)", true, false);

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Export Output Path",
        &eng.file_path,
        eng.focus == FocusField::FilePath,
    );

    // 4. Bottom Keyframe Dopesheet Timeline (tabs + transport + scrub slider + 16 frames)
    for (i, clip) in eng.clips.iter().enumerate() {
        let lbl = format!("Clip: {}", clip.name);
        tree.tab(NID_CLIP_BASE + i as u32, layout::clip_tab_rect(i), &lbl, eng.current_clip == i, false);
    }
    tree.button(NID_PREV_FRAME, layout::prev_frame_rect(), "Previous Frame", true, false);
    let play_lbl = if eng.playing { "Pause Animation (Space)" } else { "Play Animation (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_btn_rect(), play_lbl, true, eng.playing);
    tree.button(NID_NEXT_FRAME, layout::next_frame_rect(), "Next Frame", true, false);
    tree.checkbox(NID_LOOP, layout::loop_btn_rect(), "Loop Playback", eng.loop_playback, true);
    tree.button(NID_INSERT_KEY, layout::insert_key_rect(), "Insert Keyframe (K)", true, false);
    tree.button(
        NID_DELETE_KEY,
        layout::delete_key_rect(),
        "Delete Keyframe",
        eng.active_clip().has_key(eng.selected_bone, eng.current_frame).is_some(),
        false,
    );
    tree.button(NID_CURVE_LINEAR, layout::curve_linear_rect(), "Interpolation: Linear", true, eng.curve_mode == CurveMode::Linear);
    tree.button(NID_CURVE_EASE, layout::curve_ease_rect(), "Interpolation: EaseInOut", true, eng.curve_mode == CurveMode::EaseInOut);
    tree.button(NID_CURVE_STEPPED, layout::curve_stepped_rect(), "Interpolation: Stepped", true, eng.curve_mode == CurveMode::Stepped);

    let fc = eng.active_clip().frame_count.min(CLIP_FRAMES);
    let scrub_val = format!("F{}/{}", eng.current_frame + 1, fc);
    tree.push(
        NID_FRAME_SCRUB,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SCROLL | CAP_SET_VALUE,
        layout::timeline_frames_rect(),
        "Timeline Frame Scrubber",
        &scrub_val,
    );
    for col in 0..fc {
        let lbl = format!("Frame {}", col + 1);
        let key_str = match eng.active_clip().has_key(eng.selected_bone, col) {
            Some(c) => format!("Key ({})", c.name()),
            None => String::from("In-between"),
        };
        tree.list_item_in(
            NID_FRAME_BASE + col as u32,
            NID_FRAME_SCRUB,
            layout::frame_col_rect(col),
            &lbl,
            &key_str,
            eng.current_frame == col,
        );
    }

    // 5. Center Rigging Stage Canvas & Status Bar
    let stage_val = format!(
        "{} F{}/{} | {} bones | IK:{} | Skin:{} | Bone:{}",
        eng.active_clip().name,
        eng.current_frame + 1,
        eng.active_clip().frame_count,
        eng.bones.len(),
        if eng.ik_enabled { "ON" } else { "OFF" },
        eng.skin.name(),
        sb.name
    );
    tree.push(
        NID_STAGE,
        Role::Canvas,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SET_VALUE
            | CAP_INVOKE
            | CAP_SCROLL
            | CAP_ADJUST,
        STAGE_RECT,
        "Skeletal Rigging Viewport",
        &stage_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &eng.status);

    tree
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let a = arg.trim();
    if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
        Some(!cur)
    } else if a.eq_ignore_ascii_case("on") || a.eq_ignore_ascii_case("true") || a == "1" {
        Some(true)
    } else if a.eq_ignore_ascii_case("off") || a.eq_ignore_ascii_case("false") || a == "0" {
        Some(false)
    } else {
        None
    }
}

fn scroll_bones_arg(eng: &mut BoneStudioEngine, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = eng.bones.len().saturating_sub(VISIBLE_BONE_ROWS);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("page_up") {
        eng.scroll_bones(-2, VISIBLE_BONE_ROWS);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("page_down") {
        eng.scroll_bones(2, VISIBLE_BONE_ROWS);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("min") {
        eng.bone_scroll = 0;
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("max") {
        eng.bone_scroll = max_s;
        return SemanticOutcome::Ok;
    }
    if let Some(next) = parse_adjust_delta(s, eng.bone_scroll as i32, 2, 0, max_s as i32) {
        eng.bone_scroll = next as usize;
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn scrub_frame_arg(eng: &mut BoneStudioEngine, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let fc = eng.active_clip().frame_count.max(1);
    if s.eq_ignore_ascii_case("prev") || s.eq_ignore_ascii_case("left") || s.eq_ignore_ascii_case("up") {
        eng.prev_frame();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("next") || s.eq_ignore_ascii_case("right") || s.eq_ignore_ascii_case("down") {
        eng.next_frame();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("first") {
        eng.select_frame(0);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("last") {
        eng.select_frame(fc - 1);
        return SemanticOutcome::Ok;
    }
    // 1-indexed frame numbers for user-facing commands/slider ("=4", "4", "+2", "-1", "min", "max")
    let cur1 = eng.current_frame as i32 + 1;
    if let Some(next1) = parse_adjust_delta(s, cur1, 1, 1, fc as i32) {
        eng.select_frame((next1 - 1) as u8);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn parse_skin(arg: &str) -> Option<SkinId> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "0" | "cobalt" | "cyber" | "cyber_cobalt" | "cyber cobalt" => Some(SkinId::CyberCobalt),
        "1" | "crimson" | "mech" | "crimson_mech" | "crimson mech" => Some(SkinId::CrimsonMech),
        "2" | "emerald" | "ranger" | "emerald_ranger" | "emerald ranger" => {
            Some(SkinId::EmeraldRanger)
        }
        _ => None,
    }
}

fn parse_clip(eng: &BoneStudioEngine, arg: &str) -> Option<usize> {
    let a = arg.trim();
    if let Ok(idx) = a.parse::<usize>() {
        if idx < eng.clips.len() {
            return Some(idx);
        }
    }
    eng.clips
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(a))
}

fn parse_ik_idx(eng: &BoneStudioEngine, arg: &str) -> Option<usize> {
    let a = arg.trim().to_ascii_lowercase();
    if let Ok(idx) = a.parse::<usize>() {
        if idx < eng.ik_constraints.len() {
            return Some(idx);
        }
    }
    match a.as_str() {
        "foot_l" | "foot l" | "left_foot" => Some(0),
        "foot_r" | "foot r" | "right_foot" => Some(1),
        "hand_l" | "hand l" | "left_hand" => Some(2),
        "hand_r" | "hand r" | "right_hand" => Some(3),
        _ => eng
            .ik_constraints
            .iter()
            .position(|ik| ik.name.eq_ignore_ascii_case(&a) || ik.label.eq_ignore_ascii_case(&a)),
    }
}

fn parse_bone_idx(eng: &BoneStudioEngine, arg: &str) -> Option<usize> {
    let a = arg.trim();
    if let Ok(idx) = a.parse::<usize>() {
        if idx < eng.bones.len() {
            return Some(idx);
        }
    }
    eng.bones
        .iter()
        .position(|b| b.name.eq_ignore_ascii_case(a))
}

fn exec_app_command<F: FsBackend>(
    eng: &mut BoneStudioEngine,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        let mut out = String::from("Cmds: ");
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(c.verb);
        }
        eng.status = out;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let s = schema_json(eng);
        eng.status = format!(
            "Schema v3: {} cmds, {}B (<=8KiB)",
            COMMANDS.len(),
            s.len()
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let sb = &eng.bones[eng.selected_bone];
        eng.status = format!(
            "Clip {} F{}/{} | Bone {} ({}° {}px) | IK:{} | Skin:{}",
            eng.active_clip().name,
            eng.current_frame + 1,
            eng.active_clip().frame_count,
            sb.name,
            sb.rot_cdeg / 100,
            sb.length_px,
            if eng.ik_enabled { "ON" } else { "OFF" },
            eng.skin.name()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bone.select") {
        let target = parse_kv_arg(args, "bone")
            .or_else(|| parse_kv_arg(args, "name"))
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or(args);
        let Some(idx) = parse_bone_idx(eng, target) else {
            return SemanticOutcome::Unsupported;
        };
        eng.select_bone(idx);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bone.add") {
        return if eng.add_child_bone().is_some() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "bone.rotate") {
        let val = parse_kv_arg(args, "deg").unwrap_or(args);
        let cur = eng.bones[eng.selected_bone].rot_cdeg / 100;
        let Some(next) = parse_adjust_delta(val, cur, 5, -180, 180) else {
            return SemanticOutcome::Unsupported;
        };
        eng.set_bone_rotation_deg(next);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bone.length") {
        let val = parse_kv_arg(args, "px").unwrap_or(args);
        let cur = eng.bones[eng.selected_bone].length_px;
        let Some(next) = parse_adjust_delta(val, cur, 4, 0, 140) else {
            return SemanticOutcome::Unsupported;
        };
        eng.set_bone_length_px(next);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bone.offset") {
        let cur_x = fp_round_px(eng.bones[eng.selected_bone].x_fp);
        let cur_y = fp_round_px(eng.bones[eng.selected_bone].y_fp);
        let nx = parse_kv_arg(args, "x").and_then(|v| parse_adjust_delta(v, cur_x, 4, -160, 160));
        let ny = parse_kv_arg(args, "y").and_then(|v| parse_adjust_delta(v, cur_y, 4, -160, 200));
        if nx.is_none() && ny.is_none() {
            return SemanticOutcome::Unsupported;
        }
        eng.set_bone_offset_px(nx, ny);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bone.scale") {
        let val = parse_kv_arg(args, "pct").unwrap_or(args);
        let cur = eng.bones[eng.selected_bone].scale_pct;
        let Some(next) = parse_adjust_delta(val, cur, 10, 50, 200) else {
            return SemanticOutcome::Unsupported;
        };
        eng.set_bone_scale_pct(next);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bone.scroll") {
        return scroll_bones_arg(eng, args);
    }

    if verb_eq(verb, "ik.select") {
        let target = parse_kv_arg(args, "target")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or(args);
        let Some(idx) = parse_ik_idx(eng, target) else {
            return SemanticOutcome::Unsupported;
        };
        eng.select_ik(idx);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "ik.move") {
        let cur = eng.ik_constraints[eng.selected_ik].target;
        let cur_x = fp_round_px(cur.x);
        let cur_y = fp_round_px(cur.y);
        if let (Some(dx_s), Some(dy_s)) = (parse_kv_arg(args, "dx"), parse_kv_arg(args, "dy")) {
            let (Ok(dx), Ok(dy)) = (dx_s.parse::<i32>(), dy_s.parse::<i32>()) else {
                return SemanticOutcome::Unsupported;
            };
            eng.step_selected_ik(dx, dy);
            return SemanticOutcome::Ok;
        }
        let nx = parse_kv_arg(args, "x").and_then(|v| parse_adjust_delta(v, cur_x, 8, -190, 190));
        let ny = parse_kv_arg(args, "y").and_then(|v| parse_adjust_delta(v, cur_y, 8, -20, 270));
        if nx.is_none() && ny.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let target = Vec2Fp::from_px(nx.unwrap_or(cur_x), ny.unwrap_or(cur_y));
        eng.set_ik_target(eng.selected_ik, target, true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "ik.toggle") {
        let Some(next) = parse_bool_toggle(args, eng.ik_enabled) else {
            return SemanticOutcome::Unsupported;
        };
        if eng.ik_enabled != next {
            eng.toggle_ik_enabled();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "overlay") {
        let (which, rest) = parse_command_line(args);
        if verb_eq(which, "bones") {
            let Some(next) = parse_bool_toggle(rest, eng.show_bones) else {
                return SemanticOutcome::Unsupported;
            };
            if eng.show_bones != next {
                eng.toggle_show_bones();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(which, "mesh") {
            let Some(next) = parse_bool_toggle(rest, eng.show_mesh) else {
                return SemanticOutcome::Unsupported;
            };
            if eng.show_mesh != next {
                eng.toggle_show_mesh();
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "skin") {
        let Some(sk) = parse_skin(args) else {
            return SemanticOutcome::Unsupported;
        };
        eng.set_skin(sk);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "clip") {
        let Some(idx) = parse_clip(eng, args) else {
            return SemanticOutcome::Unsupported;
        };
        eng.select_clip(idx);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "frame") {
        return scrub_frame_arg(eng, args);
    }
    if verb_eq(verb, "play") {
        let Some(next) = parse_bool_toggle(args, eng.playing) else {
            return SemanticOutcome::Unsupported;
        };
        if eng.playing != next {
            eng.toggle_play();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "loop") {
        let Some(next) = parse_bool_toggle(args, eng.loop_playback) else {
            return SemanticOutcome::Unsupported;
        };
        if eng.loop_playback != next {
            eng.toggle_loop();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "key.insert") {
        eng.insert_keyframe();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "key.delete") {
        eng.delete_keyframe();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "curve") {
        let mode = match args.trim().to_ascii_lowercase().as_str() {
            "linear" => CurveMode::Linear,
            "ease" | "easeio" | "easeinout" | "ease_in_out" => CurveMode::EaseInOut,
            "stepped" | "step" => CurveMode::Stepped,
            _ => return SemanticOutcome::Unsupported,
        };
        eng.set_curve_mode(mode);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        eng.undo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        eng.redo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "reset") {
        eng.reset_rig();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        eng.file_path = String::from(p);
        eng.status = format!("Output path: {}", eng.file_path);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.skel") {
        return match eng.export_skel_to_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                eng.status = format!("Skel export failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "export.atlas") {
        return match eng.export_atlas_to_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                eng.status = format!("Atlas export failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "export.gif") {
        return match eng.export_gif_to_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                eng.status = format!("GIF export failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "export.sheet") {
        return match eng.export_sheet_to_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                eng.status = format!("Sheet export failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "load.skel") {
        return match eng.load_skel_from_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                eng.status = format!("Load failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    eng.sem_log
        .log_error(0, NID_APP_CTL, "cmd.unknown", verb, raw);
    SemanticOutcome::Unsupported
}

/// Dispatch a zero-coordinate `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants)
/// cleanly into `BoneStudioEngine`.
pub fn handle_semantic_act<F: FsBackend>(
    eng: &mut BoneStudioEngine,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                exec_app_command(eng, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_SKEL => match action {
            SemanticAction::Invoke => {
                if let Err(e) = eng.export_skel_to_fs(fs) {
                    eng.status = format!("Skel export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ATLAS => match action {
            SemanticAction::Invoke => {
                if let Err(e) = eng.export_atlas_to_fs(fs) {
                    eng.status = format!("Atlas export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_GIF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = eng.export_gif_to_fs(fs) {
                    eng.status = format!("GIF export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_SHEET => match action {
            SemanticAction::Invoke => {
                if let Err(e) = eng.export_sheet_to_fs(fs) {
                    eng.status = format!("Sheet export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_SKEL => match action {
            SemanticAction::Invoke => {
                if let Err(e) = eng.load_skel_from_fs(fs) {
                    eng.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                eng.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                eng.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADD_BONE => match action {
            SemanticAction::Invoke => {
                eng.add_child_bone();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_IK => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.toggle_ik_enabled();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_BONES => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.toggle_show_bones();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_MESH => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.toggle_show_mesh();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_SKIN_BASE..NID_SKIN_BASE + 3).contains(&nid) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.set_skin(SkinId::from_index((nid - NID_SKIN_BASE) as usize));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_RIG => match action {
            SemanticAction::Invoke => {
                eng.reset_rig();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BONE_LIST => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => scroll_bones_arg(eng, dir),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BONE_UP => match action {
            SemanticAction::Invoke => {
                eng.scroll_bones(-2, VISIBLE_BONE_ROWS);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BONE_DN => match action {
            SemanticAction::Invoke => {
                eng.scroll_bones(2, VISIBLE_BONE_ROWS);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_BONE_ROW_BASE..NID_BONE_ROW_BASE + VISIBLE_BONE_ROWS as u32).contains(&nid) => {
            let row = (nid - NID_BONE_ROW_BASE) as usize;
            let bidx = eng.bone_scroll + row;
            if bidx >= eng.bones.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.select_bone(bidx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_ROT_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = eng.bones[eng.selected_bone].rot_cdeg / 100;
                if let Some(next) = parse_adjust_delta(arg, cur, 5, -180, 180) {
                    eng.set_bone_rotation_deg(next);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEN_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = eng.bones[eng.selected_bone].length_px;
                if let Some(next) = parse_adjust_delta(arg, cur, 4, 0, 140) {
                    eng.set_bone_length_px(next);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFX_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = fp_round_px(eng.bones[eng.selected_bone].x_fp);
                if let Some(next) = parse_adjust_delta(arg, cur, 4, -160, 160) {
                    eng.set_bone_offset_px(Some(next), None);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFY_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = fp_round_px(eng.bones[eng.selected_bone].y_fp);
                if let Some(next) = parse_adjust_delta(arg, cur, 4, -160, 200) {
                    eng.set_bone_offset_px(None, Some(next));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCALE_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = eng.bones[eng.selected_bone].scale_pct;
                if let Some(next) = parse_adjust_delta(arg, cur, 10, 50, 200) {
                    eng.set_bone_scale_pct(next);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_X_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = eng.ik_constraints[eng.selected_ik].target;
                let cur_x = fp_round_px(cur.x);
                if let Some(next_x) = parse_adjust_delta(arg, cur_x, 8, -190, 190) {
                    eng.set_ik_target(
                        eng.selected_ik,
                        Vec2Fp::new(px_to_fp(next_x), cur.y),
                        true,
                    );
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_Y_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur = eng.ik_constraints[eng.selected_ik].target;
                let cur_y = fp_round_px(cur.y);
                if let Some(next_y) = parse_adjust_delta(arg, cur_y, 8, -20, 270) {
                    eng.set_ik_target(
                        eng.selected_ik,
                        Vec2Fp::new(cur.x, px_to_fp(next_y)),
                        true,
                    );
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ROT_DEC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_rotation(-500);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ROT_INC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_rotation(500);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEN_DEC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_length(-4);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEN_INC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_length(4);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFX_DEC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_offset(-4, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFX_INC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_offset(4, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFY_DEC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_offset(0, -4);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFY_INC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_offset(0, 4);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCALE_DEC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_scale(-10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCALE_INC => match action {
            SemanticAction::Invoke => {
                eng.adjust_bone_scale(10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_IK_SEL_BASE..NID_IK_SEL_BASE + 4).contains(&nid) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.select_ik((nid - NID_IK_SEL_BASE) as usize);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_X_DEC => match action {
            SemanticAction::Invoke => {
                eng.step_selected_ik(-8, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_X_INC => match action {
            SemanticAction::Invoke => {
                eng.step_selected_ik(8, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_Y_DEC => match action {
            SemanticAction::Invoke => {
                eng.step_selected_ik(0, -8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_Y_INC => match action {
            SemanticAction::Invoke => {
                eng.step_selected_ik(0, 8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let clean = val.trim();
                if !clean.is_empty() {
                    eng.file_path = String::from(clean);
                    eng.status = format!("Output path: {}", eng.file_path);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_CLIP_BASE..NID_CLIP_BASE + 3).contains(&nid) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.select_clip((nid - NID_CLIP_BASE) as usize);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_FRAME => match action {
            SemanticAction::Invoke => {
                eng.prev_frame();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLAY_PAUSE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.toggle_play();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_FRAME => match action {
            SemanticAction::Invoke => {
                eng.next_frame();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOOP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.toggle_loop();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSERT_KEY => match action {
            SemanticAction::Invoke => {
                eng.insert_keyframe();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DELETE_KEY => match action {
            SemanticAction::Invoke => {
                eng.delete_keyframe();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CURVE_LINEAR => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.set_curve_mode(CurveMode::Linear);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CURVE_EASE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.set_curve_mode(CurveMode::EaseInOut);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CURVE_STEPPED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.set_curve_mode(CurveMode::Stepped);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FRAME_SCRUB => match action {
            SemanticAction::Scroll(arg)
            | SemanticAction::Adjust(arg)
            | SemanticAction::SetValue(arg) => scrub_frame_arg(eng, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_FRAME_BASE..NID_FRAME_BASE + CLIP_FRAMES as u32).contains(&nid) => {
            let col = (nid - NID_FRAME_BASE) as u8;
            if col >= eng.active_clip().frame_count {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.select_frame(col);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_STAGE => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                exec_app_command(eng, fs, cmd)
            }
            SemanticAction::Invoke => {
                eng.step_selected_ik(6, 4);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => scrub_frame_arg(eng, arg),
            SemanticAction::Adjust(arg) => {
                let cur = eng.bones[eng.selected_bone].rot_cdeg / 100;
                if let Some(next) = parse_adjust_delta(arg, cur, 5, -180, 180) {
                    eng.set_bone_rotation_deg(next);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BONE_INFO | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
