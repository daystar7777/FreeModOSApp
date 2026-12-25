//! BoneStudio Pro — OS-Native Semantic UI Tree Builder & `OP_SEMANTIC_ACT` Router.
//! Exposes 75+ labeled interactive controls (`<= 96` max nodes) across both host tests
//! and bare-metal FreeModOS (`fmos-bus ui-tree` / `ui-act`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{BoneStudioEngine, FocusField};
use crate::layout::{self, STAGE_RECT, STATUS_RECT, VISIBLE_BONE_ROWS};
use crate::math::fp_round_px;
use crate::rig::{CurveMode, SkinId, CLIP_FRAMES, MAX_BONES};

// Stable non-zero semantic node IDs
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

pub const NID_BONE_UP: u32 = 28;
pub const NID_BONE_DN: u32 = 29;
pub const NID_BONE_ROW_BASE: u32 = 30; // 30..=41 (12 visible bone hierarchy items)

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

pub const NID_FRAME_BASE: u32 = 90; // 90..=105 (16 frames)
pub const NID_STAGE: u32 = 110;
pub const NID_STATUS: u32 = 111;

pub fn visible_bone_count(eng: &BoneStudioEngine) -> usize {
    eng.bones
        .len()
        .saturating_sub(eng.bone_scroll)
        .min(VISIBLE_BONE_ROWS)
}

/// Build the bounded (`<= 96` nodes, 75+ interactive labeled controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(eng: &BoneStudioEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // 2. Left Bone Hierarchy Panel (14 interactive controls)
    tree.button(NID_BONE_UP, layout::bone_up_rect(), "Scroll Bones Up", eng.bone_scroll > 0, false);
    tree.button(
        NID_BONE_DN,
        layout::bone_dn_rect(),
        "Scroll Bones Down",
        eng.bone_scroll + VISIBLE_BONE_ROWS < eng.bones.len(),
        false,
    );
    let vis_bones = visible_bone_count(eng);
    for row in 0..vis_bones {
        let bidx = eng.bone_scroll + row;
        let b = &eng.bones[bidx];
        let wrot = eng.world_pose.get(bidx).map(|w| w.local_rot_cdeg / 100).unwrap_or(0);
        let val = format!("rot:{} deg len:{}px", wrot, b.length_px);
        tree.list_item(
            NID_BONE_ROW_BASE + row as u32,
            layout::bone_row_rect(row),
            &format!("Bone: {}", b.name),
            &val,
            eng.selected_bone == bidx,
        );
    }

    // 3. Right Inspector Panel (19 interactive controls + 1 label)
    let sb = &eng.bones[eng.selected_bone];
    let wb = eng.world_pose.get(eng.selected_bone).copied().unwrap_or_default();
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

    tree.button(NID_ROT_DEC, layout::prop_dec_rect(0), "Decrease Bone Rotation (-5 deg)", true, false);
    tree.button(NID_ROT_INC, layout::prop_inc_rect(0), "Increase Bone Rotation (+5 deg)", true, false);
    tree.button(NID_LEN_DEC, layout::prop_dec_rect(1), "Decrease Bone Length (-4 px)", sb.length_px > 0, false);
    tree.button(NID_LEN_INC, layout::prop_inc_rect(1), "Increase Bone Length (+4 px)", sb.length_px < 140, false);
    tree.button(NID_OFFX_DEC, layout::prop_dec_rect(2), "Decrease Bone Offset X (-4 px)", true, false);
    tree.button(NID_OFFX_INC, layout::prop_inc_rect(2), "Increase Bone Offset X (+4 px)", true, false);
    tree.button(NID_OFFY_DEC, layout::prop_dec_rect(3), "Decrease Bone Offset Y (-4 px)", true, false);
    tree.button(NID_OFFY_INC, layout::prop_inc_rect(3), "Increase Bone Offset Y (+4 px)", true, false);
    tree.button(NID_SCALE_DEC, layout::prop_dec_rect(4), "Decrease Bone Scale (-10%)", sb.scale_pct > 50, false);
    tree.button(NID_SCALE_INC, layout::prop_inc_rect(4), "Increase Bone Scale (+10%)", sb.scale_pct < 200, false);

    for (i, ik) in eng.ik_constraints.iter().enumerate() {
        let lbl = format!("IK Target: {}", ik.label);
        tree.button(NID_IK_SEL_BASE + i as u32, layout::ik_select_rect(i), &lbl, true, eng.selected_ik == i);
    }
    tree.button(NID_IK_X_DEC, layout::ik_x_dec_rect(), "Step IK Target X (-8 px)", true, false);
    tree.button(NID_IK_X_INC, layout::ik_x_inc_rect(), "Step IK Target X (+8 px)", true, false);
    tree.button(NID_IK_Y_DEC, layout::ik_y_dec_rect(), "Step IK Target Y (-8 px)", true, false);
    tree.button(NID_IK_Y_INC, layout::ik_y_inc_rect(), "Step IK Target Y (+8 px)", true, false);

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Export Output Path",
        &eng.file_path,
        eng.focus == FocusField::FilePath,
    );

    // 4. Bottom Keyframe Dopesheet Timeline (28 interactive controls)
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
    for col in 0..fc {
        let lbl = format!("Frame {}", col + 1);
        let key_str = match eng.active_clip().has_key(eng.selected_bone, col) {
            Some(c) => format!("Key ({})", c.name()),
            None => String::from("In-between"),
        };
        tree.list_item(
            NID_FRAME_BASE + col as u32,
            layout::frame_col_rect(col),
            &lbl,
            &key_str,
            eng.current_frame == col,
        );
    }

    // 5. Center Rigging Stage & Status Bar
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
    tree.document(NID_STAGE, STAGE_RECT, "Skeletal Rigging Viewport", &stage_val, false);
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &eng.status);

    tree
}

/// Dispatch a zero-coordinate `OP_SEMANTIC_ACT` command cleanly into `BoneStudioEngine`.
pub fn handle_semantic_act<F: FsBackend>(
    eng: &mut BoneStudioEngine,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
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
            SemanticAction::Invoke => { eng.undo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => { eng.redo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADD_BONE => match action {
            SemanticAction::Invoke => { eng.add_child_bone(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_IK => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => { eng.toggle_ik_enabled(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_BONES => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => { eng.toggle_show_bones(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_MESH => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => { eng.toggle_show_mesh(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_SKIN_BASE..NID_SKIN_BASE + 3).contains(&nid) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.set_skin(SkinId::from_index((nid - NID_SKIN_BASE) as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_RIG => match action {
            SemanticAction::Invoke => { eng.reset_rig(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BONE_UP => match action {
            SemanticAction::Invoke => { eng.scroll_bones(-2, VISIBLE_BONE_ROWS); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BONE_DN => match action {
            SemanticAction::Invoke => { eng.scroll_bones(2, VISIBLE_BONE_ROWS); SemanticOutcome::Ok }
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
        NID_ROT_DEC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_rotation(-500); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ROT_INC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_rotation(500); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEN_DEC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_length(-4); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEN_INC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_length(4); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFX_DEC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_offset(-4, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFX_INC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_offset(4, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFY_DEC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_offset(0, -4); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OFFY_INC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_offset(0, 4); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCALE_DEC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_scale(-10); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCALE_INC => match action {
            SemanticAction::Invoke => { eng.adjust_bone_scale(10); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_IK_SEL_BASE..NID_IK_SEL_BASE + 4).contains(&nid) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.select_ik((nid - NID_IK_SEL_BASE) as usize);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_X_DEC => match action {
            SemanticAction::Invoke => { eng.step_selected_ik(-8, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_X_INC => match action {
            SemanticAction::Invoke => { eng.step_selected_ik(8, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_Y_DEC => match action {
            SemanticAction::Invoke => { eng.step_selected_ik(0, -8); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IK_Y_INC => match action {
            SemanticAction::Invoke => { eng.step_selected_ik(0, 8); SemanticOutcome::Ok }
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_FRAME => match action {
            SemanticAction::Invoke => { eng.prev_frame(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLAY_PAUSE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => { eng.toggle_play(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_FRAME => match action {
            SemanticAction::Invoke => { eng.next_frame(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOOP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => { eng.toggle_loop(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSERT_KEY => match action {
            SemanticAction::Invoke => { eng.insert_keyframe(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DELETE_KEY => match action {
            SemanticAction::Invoke => { eng.delete_keyframe(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CURVE_LINEAR => match action {
            SemanticAction::Invoke | SemanticAction::Select => { eng.set_curve_mode(CurveMode::Linear); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CURVE_EASE => match action {
            SemanticAction::Invoke | SemanticAction::Select => { eng.set_curve_mode(CurveMode::EaseInOut); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CURVE_STEPPED => match action {
            SemanticAction::Invoke | SemanticAction::Select => { eng.set_curve_mode(CurveMode::Stepped); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        nid if (NID_FRAME_BASE..NID_FRAME_BASE + CLIP_FRAMES as u32).contains(&nid) => {
            let col = (nid - NID_FRAME_BASE) as u8;
            if col >= eng.active_clip().frame_count {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.select_frame(col);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_STAGE => match action {
            SemanticAction::Invoke => {
                eng.step_selected_ik(6, 4);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BONE_INFO | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
