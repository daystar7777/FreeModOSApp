//! BoneStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 2D Skeletal Rigging & Analytical 2-Bone IK Animation Studio with Spine-compatible
//! `.skel.json` + `.atlas` + `rig.png` + Animated GIF89a + PNG Spritesheet export.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod math;
mod raster;
mod rig;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let eng = engine::BoneStudioEngine::new();
        println!("{}", semantic::schema_json(&eng));
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::BoneStudioEngine;
    use crate::export::{ATLAS_H, ATLAS_W};
    use crate::layout::{WIN_H, WIN_W};
    use crate::math::{
        acos_q14_cdeg, atan2_cdeg, cos_q14, dist_fp, fp_round_px, px_to_fp, sin_q14, Vec2Fp,
    };
    use crate::rig::{
        solve_fk, solve_two_bone_ik, BoneKeyframe, CurveMode, SkinId, BONE_ARM_R, BONE_FOREARM_R,
        BONE_HEAD, BONE_HIPS, BONE_ROOT, BONE_SHIN_L, BONE_SHIN_R, BONE_THIGH_L, BONE_THIGH_R,
        BONE_TORSO, IK_FOOT_L, IK_HAND_R,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_BONE, NID_APP_CTL,
        NID_BONE_LIST, NID_BONE_ROW_BASE, NID_CLIP_BASE, NID_CURVE_STEPPED, NID_DELETE_KEY,
        NID_EXPORT_ATLAS, NID_EXPORT_GIF, NID_EXPORT_SHEET, NID_EXPORT_SKEL, NID_FRAME_BASE,
        NID_FRAME_SCRUB, NID_IK_X_INC, NID_IK_X_SLIDER, NID_IK_Y_INC, NID_IK_Y_SLIDER,
        NID_INSERT_KEY, NID_LEN_SLIDER, NID_LOAD_SKEL, NID_NEXT_FRAME, NID_OFFX_SLIDER,
        NID_OFFY_SLIDER, NID_PATH_INPUT, NID_PLAY_PAUSE, NID_REDO, NID_ROT_INC, NID_ROT_SLIDER,
        NID_SCALE_SLIDER, NID_SKIN_BASE, NID_STAGE, NID_TOGGLE_BONES, NID_TOGGLE_IK,
        NID_TOGGLE_MESH, NID_UNDO,
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, FsBackend, MemoryFs};

    #[test]
    fn fixed_point_trig_and_forward_kinematics_world_transforms() {
        // Verify pure fixed-point trig LUT accuracy across quadrants
        assert_eq!(sin_q14(0), 0);
        assert_eq!(cos_q14(0), 16384);
        assert_eq!(sin_q14(9000), 16384);
        assert_eq!(cos_q14(9000), 0);
        assert!((sin_q14(3000) - 8192).abs() <= 2);
        assert!((atan2_cdeg(1000, 1000) - 4500).abs() <= 5);
        assert!((atan2_cdeg(1000, -1000) - 13500).abs() <= 5);
        assert!((acos_q14_cdeg(8192) - 6000).abs() <= 10);

        // Verify preloaded Cyber-Hero FK bone chain connectivity and startup pose
        let eng = BoneStudioEngine::new();
        assert_eq!(eng.bones.len(), 12);
        assert_eq!(eng.current_clip, 0); // Walk
        assert_eq!(eng.current_frame, 3); // Startup paused on mid-stride Frame 4/16
        assert!(!eng.playing);

        let neutral = solve_fk(&eng.bones, &[]);
        // root is at (0, 0), hips at (0, 112), torso starts at hips tip (0, 134), head starts at torso tip (0, 186)
        assert_eq!(neutral[BONE_ROOT].orig.to_px(), (0, 0));
        assert_eq!(neutral[BONE_HIPS].orig.to_px(), (0, 112));
        assert_eq!(neutral[BONE_HIPS].tip.to_px(), (0, 134));
        assert_eq!(neutral[BONE_TORSO].orig.to_px(), neutral[BONE_HIPS].tip.to_px());
        assert_eq!(neutral[BONE_HEAD].orig.to_px(), neutral[BONE_TORSO].tip.to_px());
        assert_eq!(neutral[BONE_HEAD].tip.to_px(), (0, 220));

        // Child bone origins strictly match parent bone tips along limbs
        assert!(dist_fp(neutral[BONE_THIGH_L].tip, neutral[BONE_SHIN_L].orig) <= px_to_fp(1));
        assert!(dist_fp(neutral[BONE_THIGH_R].tip, neutral[BONE_SHIN_R].orig) <= px_to_fp(1));
        assert!(dist_fp(neutral[BONE_ARM_R].tip, neutral[BONE_FOREARM_R].orig) <= px_to_fp(1));
    }

    #[test]
    fn two_bone_analytical_ik_solver_converges_accurately_for_knees_and_elbows() {
        // 1) Direct analytical solver precision across reachable targets
        let origin = Vec2Fp::from_px(0, 110);
        let target = Vec2Fp::from_px(32, 34);
        let l1 = px_to_fp(56);
        let l2 = px_to_fp(54);
        let (p_rot, c_rot) = solve_two_bone_ik(origin, target, l1, l2, 9000, false);
        assert!(c_rot <= 0, "knee bend_positive=false must bend CW (negative angle), got {c_rot}");

        // Forward-check solved end-effector tip against desired target
        let w1 = 9000 + p_rot;
        let w2 = w1 + c_rot;
        let knee = Vec2Fp::new(
            origin.x + (((l1 as i64) * (cos_q14(w1) as i64)) >> 14) as i32,
            origin.y + (((l1 as i64) * (sin_q14(w1) as i64)) >> 14) as i32,
        );
        let foot = Vec2Fp::new(
            knee.x + (((l2 as i64) * (cos_q14(w2) as i64)) >> 14) as i32,
            knee.y + (((l2 as i64) * (sin_q14(w2) as i64)) >> 14) as i32,
        );
        let err_px = fp_round_px(dist_fp(foot, target));
        assert!(err_px <= 1, "2-bone analytical IK leg error must be <= 1 px, got {err_px} px");

        // 2) Live engine IK handle convergence for Foot L and Hand R
        let mut eng = BoneStudioEngine::new();
        let foot_target = Vec2Fp::from_px(28, 22);
        eng.set_ik_target(IK_FOOT_L, foot_target, true);
        let solved_foot = eng.world_pose[BONE_SHIN_L].tip;
        let foot_err = fp_round_px(dist_fp(solved_foot, foot_target));
        assert!(foot_err <= 2, "Foot L IK handle must converge within <= 2 px, got {foot_err} px");

        let hand_target = Vec2Fp::from_px(38, 152);
        eng.set_ik_target(IK_HAND_R, hand_target, true);
        let solved_hand = eng.world_pose[BONE_FOREARM_R].tip;
        let hand_err = fp_round_px(dist_fp(solved_hand, hand_target));
        assert!(hand_err <= 2, "Hand R IK handle must converge within <= 2 px, got {hand_err} px");
        assert!(
            eng.world_pose[BONE_FOREARM_R].local_rot_cdeg >= 0,
            "elbow bend_positive=true must stay CCW (>= 0)"
        );
    }

    #[test]
    fn keyframe_interpolation_curves_clips_and_skin_switching() {
        let mut eng = BoneStudioEngine::new();
        assert_eq!(eng.clips.len(), 3);
        assert_eq!(eng.clips[0].name, "Walk");
        assert_eq!(eng.clips[1].name, "Idle");
        assert_eq!(eng.clips[2].name, "Jump");

        // Test Linear vs EaseInOut vs Stepped interpolation directly
        let clip = eng.active_clip_mut();
        clip.tracks[BONE_HEAD] = alloc::vec![
            BoneKeyframe::rot(0, 0, CurveMode::Linear),
            BoneKeyframe::rot(4, 40, CurveMode::EaseInOut),
            BoneKeyframe::rot(8, 80, CurveMode::Stepped),
            BoneKeyframe::rot(12, 120, CurveMode::Linear),
        ];
        // Linear at frame 1 (t=0.25) -> 10 deg (1000 cdeg)
        assert!((clip.sample_bone(BONE_HEAD, 1).0 - 1000).abs() <= 10);
        // EaseInOut at frame 5 (t=0.25 -> 3(1/16)-2(1/64) = 0.15625) -> 40 + 40*0.15625 = 46.25 deg
        let ease_sample = clip.sample_bone(BONE_HEAD, 5).0;
        assert!(ease_sample > 4400 && ease_sample < 4850, "EaseInOut t=0.25 got {ease_sample}");
        // Stepped at frame 10 holds frame 8 value (80 deg = 8000 cdeg)
        assert_eq!(clip.sample_bone(BONE_HEAD, 10).0, 8000);

        // Skin switching across all 3 skins
        assert_eq!(eng.skin, SkinId::CyberCobalt);
        eng.set_skin(SkinId::CrimsonMech);
        assert_eq!(eng.skin, SkinId::CrimsonMech);
        eng.set_skin(SkinId::EmeraldRanger);
        assert_eq!(eng.skin, SkinId::EmeraldRanger);
    }

    #[test]
    fn spine_skel_json_schema_and_load_roundtrip() {
        let mut eng = BoneStudioEngine::new();
        let json = eng.render_skel_json();

        assert!(json.contains("\"skeleton\""));
        assert!(json.contains("\"spine\": \"3.8.99\""));
        assert!(json.contains("\"fps\": 12"));
        assert!(json.contains("\"bones\""));
        assert!(json.contains("\"slots\""));
        assert!(json.contains("\"ik\""));
        assert!(json.contains("\"skins\""));
        assert!(json.contains("\"Cyber Cobalt\""));
        assert!(json.contains("\"Crimson Mech\""));
        assert!(json.contains("\"Emerald Ranger\""));
        assert!(json.contains("\"animations\""));
        assert!(json.contains("\"Walk\""));
        assert!(json.contains("\"Idle\""));
        assert!(json.contains("\"Jump\""));
        assert!(json.contains("\"rotate\""));
        assert!(json.contains("\"translate\""));

        // Verify roundtrip save + mutate + load via MemoryFs
        let mut fs = MemoryFs::new();
        eng.select_bone(BONE_TORSO);
        eng.adjust_bone_length(12);
        let saved_len = eng.bones[BONE_TORSO].length_px;
        eng.export_skel_to_fs(&mut fs).expect("export .skel.json");

        eng.adjust_bone_length(-20);
        assert_ne!(eng.bones[BONE_TORSO].length_px, saved_len);
        let loaded_bones = eng.load_skel_from_fs(&fs).expect("load .skel.json");
        assert!(loaded_bones >= 12);
        assert_eq!(eng.bones[BONE_TORSO].length_px, saved_len);
    }

    #[test]
    fn texture_atlas_and_packed_rgba_png_export() {
        let eng = BoneStudioEngine::new();
        let (atlas_txt, png_bytes) = eng.render_atlas().expect("render texture atlas");

        assert!(atlas_txt.contains("rig.png"));
        assert!(atlas_txt.contains(&format!("size: {ATLAS_W},{ATLAS_H}")));
        assert!(atlas_txt.contains("format: RGBA8888"));
        assert!(atlas_txt.contains("cobalt/torso_plate"));
        assert!(atlas_txt.contains("crimson/visor_helm"));
        assert!(atlas_txt.contains("emerald/shin_boot"));
        assert!(atlas_txt.contains("xy:"));
        assert!(atlas_txt.contains("orig:"));
        assert!(atlas_txt.contains("offset: 0, 0"));

        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let img = decode_image(&png_bytes).expect("decode packed atlas PNG");
        assert_eq!((img.width, img.height), (ATLAS_W, ATLAS_H));
        let non_transparent = img.pixels.iter().filter(|&&px| (px >> 24) > 0).count();
        assert!(non_transparent > 8_000, "atlas PNG must contain packed sprites, got {non_transparent} opaque px");
    }

    #[test]
    fn animated_gif89a_and_spritesheet_png_export() {
        let eng = BoneStudioEngine::new();
        let gif = eng.render_gif().expect("export anim.gif");
        assert!(gif.starts_with(b"GIF89a"));
        assert_eq!(*gif.last().unwrap(), 0x3B);
        assert!(gif.windows(11).any(|w| w == b"NETSCAPE2.0"));
        let gce_frames = gif.windows(3).filter(|w| *w == [0x21, 0xF9, 0x04]).count();
        assert_eq!(gce_frames, 16, "expected 16 frames in Walk GIF, got {gce_frames}");

        let (sw, sh, sheet_png) = eng.render_spritesheet().expect("export sheet.png");
        assert_eq!((sw, sh), (880, 880)); // 4x4 grid of 220x220 cells
        let decoded = decode_image(&sheet_png).expect("decode sheet.png");
        assert_eq!((decoded.width, decoded.height), (880, 880));
        // Frame 0 cell vs Frame 8 cell must differ visibly
        let mut diffs = 0usize;
        for y in 40..180 {
            for x in 40..180 {
                if decoded.get(x, y) != decoded.get(x, y + 440) {
                    diffs += 1;
                }
            }
        }
        assert!(diffs > 400, "Frame 0 and Frame 8 in spritesheet must differ cleanly, got {diffs} px");
    }

    #[test]
    fn sixteen_level_undo_redo_and_add_child_bone() {
        let mut eng = BoneStudioEngine::new();
        let orig_count = eng.bones.len();

        // Add child bone & verify Undo/Redo
        eng.select_bone(BONE_TORSO);
        let new_idx = eng.add_child_bone().expect("add child bone");
        assert_eq!(eng.bones.len(), orig_count + 1);
        assert_eq!(eng.bones[new_idx].parent, Some(BONE_TORSO));
        assert!(eng.undo());
        assert_eq!(eng.bones.len(), orig_count);
        assert!(eng.redo());
        assert_eq!(eng.bones.len(), orig_count + 1);

        // Push 22 edits and verify exact 16-level undo cap
        for _ in 0..22 {
            eng.adjust_bone_rotation(500);
        }
        let mut count = 0usize;
        while eng.undo() {
            count += 1;
        }
        assert_eq!(count, 16, "must retain exactly 16 undo levels");
    }

    #[test]
    fn semantic_ui_invariants_and_full_agent_rigging_workflow() {
        let mut eng = BoneStudioEngine::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&eng);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_ne!(tree.find(NID_APP_CTL).unwrap().states & CAP_COMMAND, 0);
        assert_eq!(tree.find(NID_STAGE).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_BONE_LIST).unwrap().role, Role::ScrollArea);
        assert_ne!(tree.find(NID_BONE_LIST).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(tree.find(NID_BONE_ROW_BASE).unwrap().parent_id, NID_BONE_LIST);
        assert_eq!(tree.find(NID_FRAME_SCRUB).unwrap().role, Role::Slider);
        assert_ne!(tree.find(NID_FRAME_SCRUB).unwrap().states & CAP_ADJUST, 0);
        assert_eq!(tree.find(NID_FRAME_BASE).unwrap().parent_id, NID_FRAME_SCRUB);
        assert_eq!(tree.find(NID_ROT_SLIDER).unwrap().role, Role::Slider);
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive >= 50,
            "expected >= 50 labeled interactive controls, got {interactive}"
        );

        // Drive IK stepping, bone rotation, child bone creation, skins, toggles, keyframes, and exports
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_IK_X_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_IK_Y_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_INSERT_KEY, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_CURVE_STEPPED, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_ROT_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_ADD_BONE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_SKIN_BASE + 1, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(eng.skin, SkinId::CrimsonMech);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_TOGGLE_IK, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!eng.ik_enabled);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_TOGGLE_BONES, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!eng.show_bones);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_TOGGLE_MESH, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!eng.show_mesh);
        // Restore mesh/IK for export
        let _ = handle_semantic_act(&mut eng, &mut fs, NID_TOGGLE_MESH, SemanticAction::Toggle);
        let _ = handle_semantic_act(&mut eng, &mut fs, NID_TOGGLE_IK, SemanticAction::Toggle);

        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_CLIP_BASE + 2, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(eng.current_clip, 2); // Jump
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_NEXT_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(eng.playing);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(!eng.playing);
        let _ = handle_semantic_act(&mut eng, &mut fs, NID_DELETE_KEY, SemanticAction::Invoke);

        // Filesystem exports via Semantic UI
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/hero.skel.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_EXPORT_SKEL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_EXPORT_ATLAS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_EXPORT_GIF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_EXPORT_SHEET, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut eng, &mut fs, NID_LOAD_SKEL, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert!(fs.read_file("/home/hero.skel.json", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/hero.atlas", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/hero.png", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/hero_anim.gif", 8 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/hero_sheet.png", 8 * 1024 * 1024).is_ok());

        build_semantic_tree(&eng).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust_sliders() {
        let mut eng = BoneStudioEngine::new();
        let mut fs = MemoryFs::new();

        // NID_APP_CTL Command + SetValue fallback covering rigging, IK, playback, keyframes, exports
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(eng.status.contains("bone.select") && eng.status.contains("export.gif"));

        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(eng.status.contains("Schema v3"));

        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_APP_CTL, SemanticAction::SetValue("status")),
            SemanticOutcome::Ok
        );
        assert!(eng.status.contains("Walk"));

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("bone.select torso")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.selected_bone, BONE_TORSO);

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("bone.rotate =15")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.bones[BONE_TORSO].rot_cdeg, 1500);

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("bone.length =60")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.bones[BONE_TORSO].length_px, 60);

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("bone.offset x=4 y=-2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(fp_round_px(eng.bones[BONE_TORSO].x_fp), 4);
        assert_eq!(fp_round_px(eng.bones[BONE_TORSO].y_fp), -2);

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("bone.scale =120")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.bones[BONE_TORSO].scale_pct, 120);

        // Inspector sliders via Adjust & SetValue
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_ROT_SLIDER, SemanticAction::Adjust("+10")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.bones[BONE_TORSO].rot_cdeg, 2500);
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_LEN_SLIDER, SemanticAction::Adjust("-4")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.bones[BONE_TORSO].length_px, 56);
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_OFFX_SLIDER, SemanticAction::SetValue("=8")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_OFFY_SLIDER, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_SCALE_SLIDER, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.bones[BONE_TORSO].scale_pct, 50);

        // IK commands & sliders
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("ik.select hand_r")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.selected_ik, IK_HAND_R);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("ik.move x=36 y=150")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_IK_X_SLIDER, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_IK_Y_SLIDER, SemanticAction::Adjust("-4")),
            SemanticOutcome::Ok
        );

        // Bone hierarchy scroll, timeline frame scrubber, stage scroll/adjust/command
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("bone.add")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_BONE_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.bone_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_BONE_LIST, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert!(eng.bone_scroll > 0);

        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_FRAME_SCRUB, SemanticAction::Adjust("=8")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_frame, 7);
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_FRAME_SCRUB, SemanticAction::Scroll("next")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_frame, 8);
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_STAGE, SemanticAction::Scroll("prev")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_frame, 7);
        assert_eq!(
            handle_semantic_act(&mut eng, &mut fs, NID_STAGE, SemanticAction::Adjust("+5")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                &mut fs,
                NID_STAGE,
                SemanticAction::Command("skin emerald")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.skin, SkinId::EmeraldRanger);

        // Clip, play, loop, keyframe, curve, overlay, path, export/load commands
        for cmd in [
            "clip idle",
            "frame 5",
            "play on",
            "play off",
            "loop off",
            "loop on",
            "overlay bones off",
            "overlay mesh off",
            "overlay mesh on",
            "ik.toggle off",
            "ik.toggle on",
            "curve linear",
            "key.insert",
            "key.delete",
            "undo",
            "redo",
            "path /home/v3_rig.skel.json",
            "export.skel",
            "load.skel",
            "export.atlas",
            "export.gif",
            "export.sheet",
            "reset",
        ] {
            assert_eq!(
                handle_semantic_act(&mut eng, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
        }

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "bone.select nonexistent", "skin neon", "clip fly", "curve cubic"] {
            assert_eq!(
                handle_semantic_act(&mut eng, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&eng).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut eng = BoneStudioEngine::new();
        let mut fs = MemoryFs::new();
        assert!(!eng.sem_log.is_empty(), "startup should log app.start");
        assert_eq!(eng.sem_log.entries()[0].verb, "app.start");

        let pre_tree = build_semantic_tree(&eng);
        let mut log = core::mem::replace(
            &mut eng.sem_log,
            app_semantic::SemanticLogger::new("bonestudio"),
        );
        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("clip jump")),
            &mut log,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut eng, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.current_clip, 2);
        assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(log.last().unwrap().verb, "command");
        assert_eq!(log.last().unwrap().target, "BoneStudio Control");

        assert_logger_bounded_and_redacted(&mut log);
        eng.sem_log = log;
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_file() {
        let eng = BoneStudioEngine::new();
        let json = schema_json(&eng);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"bonestudio\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "bonestudio/semantic.schema.json must match schema_json(&BoneStudioEngine::new())"
        );
    }

    #[test]
    fn interactive_stage_drag_ik_solve_and_keyframe_baking() {
        let mut eng = BoneStudioEngine::new();
        // Grab Foot L IK handle on stage and drag to a new reachable coordinate
        let handle = eng.ik_constraints[IK_FOOT_L].target;
        assert!(eng.begin_stage_press(handle));
        let dragged = Vec2Fp::from_px(18, 28);
        assert!(eng.update_stage_drag(dragged));
        assert!(eng.finish_stage_drag());
        assert!(eng.ik_constraints[IK_FOOT_L].pinned);
        assert!(fp_round_px(dist_fp(eng.world_pose[BONE_SHIN_L].tip, dragged)) <= 2);

        // Bake solved IK angles into keyframes at current frame (Frame 4 = index 3)
        eng.insert_keyframe();
        assert!(!eng.ik_constraints[IK_FOOT_L].pinned);
        assert!(eng.active_clip().has_key(BONE_THIGH_L, 3).is_some());
        assert!(eng.active_clip().has_key(BONE_SHIN_L, 3).is_some());
        assert!(fp_round_px(dist_fp(eng.world_pose[BONE_SHIN_L].tip, dragged)) <= 2);

        // Disable IK and verify direct FK bone rotation drag on torso
        eng.toggle_ik_enabled();
        assert!(!eng.ik_enabled);
        let torso_mid = Vec2Fp::new(
            (eng.world_pose[BONE_TORSO].orig.x + eng.world_pose[BONE_TORSO].tip.x) / 2,
            (eng.world_pose[BONE_TORSO].orig.y + eng.world_pose[BONE_TORSO].tip.y) / 2,
        );
        let before_rot = eng.bones[BONE_TORSO].rot_cdeg;
        assert!(eng.begin_stage_press(torso_mid));
        assert!(eng.update_stage_drag(Vec2Fp::new(torso_mid.x + px_to_fp(30), torso_mid.y)));
        assert!(eng.finish_stage_drag());
        assert_ne!(eng.bones[BONE_TORSO].rot_cdeg, before_rot);
    }

    #[test]
    fn write_v06_interop_artifacts_for_external_verification() {
        let eng = BoneStudioEngine::new();
        let dir = std::path::Path::new("/tmp/fmos_interop_v06/bonestudio");
        std::fs::create_dir_all(dir).expect("create interop output directory");

        let skel_json = eng.render_skel_json();
        let (atlas_txt, atlas_png) = eng.render_atlas().expect("render rig.atlas + rig.png");
        let anim_gif = eng.render_gif().expect("render anim.gif");
        let (_, _, sheet_png) = eng.render_spritesheet().expect("render sheet.png");

        std::fs::write(dir.join("rig.skel.json"), skel_json.as_bytes()).expect("write rig.skel.json");
        std::fs::write(dir.join("rig.atlas"), atlas_txt.as_bytes()).expect("write rig.atlas");
        std::fs::write(dir.join("rig.png"), &atlas_png).expect("write rig.png");
        std::fs::write(dir.join("anim.gif"), &anim_gif).expect("write anim.gif");
        std::fs::write(dir.join("sheet.png"), &sheet_png).expect("write sheet.png");

        assert!(dir.join("rig.skel.json").is_file());
        assert!(dir.join("rig.atlas").is_file());
        assert!(dir.join("rig.png").is_file());
        assert!(dir.join("anim.gif").is_file());
        assert!(dir.join("sheet.png").is_file());
    }
}
