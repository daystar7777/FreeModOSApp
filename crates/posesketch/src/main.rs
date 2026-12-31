//! PoseSketch — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 3D articulated artist mannequin & lighting reference studio (DesignDoll / EasyPoser style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod math3d;
mod render3d;
mod semantic;
mod skeleton;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::PoseDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX,
        ST_INTERACTIVE,
    };
    use studio_io::{decode_image, FsBackend, MemoryFs};

    use crate::engine::{
        CameraPreset, LightPreset, PoseDocument, DEFAULT_PNG_PATH, DEFAULT_POSE_PATH,
        DEFAULT_SVG_PATH, MAX_UNDO,
    };
    use crate::layout::{Axis, WIN_H, WIN_W};
    use crate::math3d::{cos_deg, isqrt64, sin_deg, Mat3, Vec3, Q12};
    use crate::render3d::DisplayMode;
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL,
        NID_CAM_PITCH_SLIDER, NID_CAM_PRESET_BASE, NID_CAM_YAW_INC, NID_CAM_YAW_SLIDER,
        NID_CAM_ZOOM_SLIDER, NID_EXPORT_PNG, NID_EXPORT_SVG, NID_GRID_TOGGLE, NID_HANDLES_TOGGLE,
        NID_JOINTS_LIST, NID_JOINT_BASE, NID_LIGHT_AZ_INC, NID_LIGHT_AZ_SLIDER, NID_LIGHT_EL_INC,
        NID_LIGHT_EL_SLIDER, NID_LIGHT_PRESET_BASE, NID_LOAD, NID_MIRROR, NID_MODE_BASE,
        NID_PATH_INPUT, NID_PITCH_INC, NID_PITCH_SLIDER, NID_POSE_PRESET_BASE, NID_REDO,
        NID_RESET_JOINT, NID_RESET_POSE, NID_ROLL_INC, NID_ROLL_SLIDER, NID_SAVE, NID_STAGE,
        NID_STEP_TOGGLE, NID_UNDO, NID_YAW_INC, NID_YAW_SLIDER,
    };
    use crate::skeleton::{
        EvaluatedPose, PosePreset, JOINT_COUNT, JOINT_SPECS, J_CHEST, J_HEAD, J_L_ANKLE, J_L_ELBOW,
        J_L_HIP, J_L_KNEE, J_L_SHOULDER, J_L_WRIST, J_PELVIS, J_R_ELBOW, J_R_SHOULDER, J_R_WRIST,
    };

    #[test]
    fn q12_math_trig_isqrt_and_rotation_orthogonality() {
        assert_eq!(sin_deg(0), 0);
        assert_eq!(cos_deg(0), Q12);
        assert_eq!(sin_deg(30), 2048);
        assert_eq!(sin_deg(90), Q12);
        assert_eq!(cos_deg(90), 0);
        assert_eq!(sin_deg(-90), -Q12);
        assert_eq!(sin_deg(180), 0);
        assert_eq!(cos_deg(180), -Q12);
        assert_eq!(sin_deg(270), -Q12);
        assert_eq!(isqrt64(0), 0);
        assert_eq!(isqrt64(4096 * 4096), 4096);
        assert_eq!(isqrt64(1_000_000), 1000);

        // Verify sin^2 + cos^2 ≈ Q12^2 across full circle
        for d in -360..=360 {
            let s = sin_deg(d) as i64;
            let c = cos_deg(d) as i64;
            let sum = s * s + c * c;
            let err = (sum - (Q12 as i64) * (Q12 as i64)).abs();
            assert!(err <= 12_000, "trig identity drift at {d} deg: {err}");
        }

        // Verify Mat3 Euler rotation preserves vector length
        let r = Mat3::from_euler_deg(37, -53, 29);
        let v = Vec3::new(3000, -4000, 2500);
        let rv = r.mul_vec(v);
        let diff = (rv.len() - v.len()).abs();
        assert!(diff <= 20, "rotation altered vector norm by {diff}");
    }

    #[test]
    fn all_8_presets_produce_non_degenerate_distinct_3d_skeletons() {
        let mut head_positions = alloc::vec::Vec::new();
        for preset in PosePreset::ALL {
            let pd = preset.pose_data();
            let ev = EvaluatedPose::evaluate(&pd);

            // Crown must be well above pelvis, head above chest, knees above ankles (except airborne)
            assert!(
                ev.head_crown.y > ev.pos[J_PELVIS].y + Q12,
                "{}: crown should be above pelvis",
                preset.name()
            );
            assert!(
                ev.pos[J_HEAD].y > ev.pos[J_CHEST].y,
                "{}: head should be above chest",
                preset.name()
            );

            // Check non-degenerate bone lengths (upper arm, thigh, shin)
            let l_arm = ev.pos[J_L_ELBOW].sub(ev.pos[J_L_SHOULDER]).len();
            let r_arm = ev.pos[J_R_ELBOW].sub(ev.pos[J_R_SHOULDER]).len();
            let l_thigh = ev.pos[J_L_KNEE].sub(ev.pos[J_L_HIP]).len();
            let l_shin = ev.pos[J_L_ANKLE].sub(ev.pos[J_L_KNEE]).len();
            assert!((l_arm - 5530).abs() <= 40, "{}: l_arm len {l_arm}", preset.name());
            assert!((r_arm - 5530).abs() <= 40, "{}: r_arm len {r_arm}", preset.name());
            assert!((l_thigh - 7578).abs() <= 40, "{}: l_thigh len {l_thigh}", preset.name());
            assert!((l_shin - 6758).abs() <= 40, "{}: l_shin len {l_shin}", preset.name());

            // Grounded poses must rest near y=0; Jump must float clearly above floor
            let min_foot_y = ev.l_heel.y.min(ev.l_toe.y).min(ev.r_heel.y).min(ev.r_toe.y);
            if preset == PosePreset::Jump {
                assert!(min_foot_y > 2500, "Jump should be airborne, got {min_foot_y}");
            } else if preset == PosePreset::Running {
                assert!(min_foot_y > 700, "Running stride should have slight air bounce");
            } else {
                assert!(
                    (min_foot_y - 368).abs() <= 30,
                    "{}: grounded foot sole y expected ~368, got {min_foot_y}",
                    preset.name()
                );
            }

            // Standing / T-Pose must match 7.5-head canon closely (~30720)
            if preset == PosePreset::TPose {
                assert!(
                    (ev.head_crown.y - 30_720).abs() <= 400,
                    "T-Pose height should be ~7.5H (30720), got {}",
                    ev.head_crown.y
                );
                // Horizontal outstretched wrists
                assert!(ev.pos[J_L_WRIST].x > 10_000, "T-Pose L.Wrist should extend +X");
                assert!(ev.pos[J_R_WRIST].x < -10_000, "T-Pose R.Wrist should extend -X");
            }

            head_positions.push((preset, ev.pos));
        }

        // Every pair of presets must be geometrically distinct
        for i in 0..head_positions.len() {
            for j in (i + 1)..head_positions.len() {
                let mut total_disp: i64 = 0;
                for k in 0..JOINT_COUNT {
                    total_disp += head_positions[i].1[k].sub(head_positions[j].1[k]).len() as i64;
                }
                assert!(
                    total_disp > 5000,
                    "Presets {} and {} are too similar (disp={total_disp})",
                    head_positions[i].0.name(),
                    head_positions[j].0.name()
                );
            }
        }
    }

    #[test]
    fn mirror_pose_lr_is_exact_3d_reflection_and_involution() {
        let orig = PosePreset::HeroAction.pose_data();
        let ev_orig = EvaluatedPose::evaluate(&orig);

        let mut mirrored = orig;
        mirrored.mirror_lr();
        let ev_mir = EvaluatedPose::evaluate(&mirrored);

        // Every joint's 3D world position must reflect across X=0 with L/R partner swapped
        for i in 0..JOINT_COUNT {
            let partner = JOINT_SPECS[i].mirror;
            let p_orig = ev_orig.pos[partner];
            let p_mir = ev_mir.pos[i];
            assert_eq!(
                p_mir.x, -p_orig.x,
                "joint {} X mirror mismatch: {} vs -{}",
                JOINT_SPECS[i].name, p_mir.x, p_orig.x
            );
            assert_eq!(
                p_mir.y, p_orig.y,
                "joint {} Y mirror mismatch: {} vs {}",
                JOINT_SPECS[i].name, p_mir.y, p_orig.y
            );
            assert_eq!(
                p_mir.z, p_orig.z,
                "joint {} Z mirror mismatch: {} vs {}",
                JOINT_SPECS[i].name, p_mir.z, p_orig.z
            );
        }

        // Mirroring a second time must restore exact original angles
        let mut back = mirrored;
        back.mirror_lr();
        assert_eq!(back, orig, "double mirror must be an exact involution");
    }

    #[test]
    fn camera_orbit_light_rotation_and_display_modes_change_rendered_pixels_with_caching() {
        let mut doc = PoseDocument::new();
        assert_eq!(doc.pose_name, "Hero Action");
        assert_eq!(doc.render_count, 1);

        // Calling ensure_rendered when clean must be a zero-cost cache hit
        doc.ensure_rendered();
        assert_eq!(doc.render_count, 1, "cached framebuffer should skip redundant renders");
        let base_pixels = doc.cached_img.pixels.clone();

        // Rotating key light must change shaded pixels & ground shadow
        doc.adjust_light(100, -20, true);
        doc.ensure_rendered();
        assert_eq!(doc.render_count, 2);
        let light_diff = base_pixels
            .iter()
            .zip(doc.cached_img.pixels.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            light_diff > 3000,
            "key light change should visibly alter mannequin shading & shadow (diff={light_diff})"
        );

        // Orbiting camera must change rendered pixels significantly
        let before_orbit = doc.cached_img.pixels.clone();
        doc.orbit_camera(45, 10, true);
        doc.ensure_rendered();
        let cam_diff = before_orbit
            .iter()
            .zip(doc.cached_img.pixels.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            cam_diff > 10_000,
            "camera orbit should visibly alter viewport (diff={cam_diff})"
        );

        // All 4 display modes must produce distinct visual renders
        let mut mode_renders = alloc::vec::Vec::new();
        for mode in DisplayMode::ALL {
            doc.set_display_mode(mode);
            doc.ensure_rendered();
            mode_renders.push((mode, doc.cached_img.pixels.clone()));
        }
        for i in 0..mode_renders.len() {
            for j in (i + 1)..mode_renders.len() {
                let d = mode_renders[i]
                    .1
                    .iter()
                    .zip(mode_renders[j].1.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(
                    d > 2500,
                    "display modes {:?} and {:?} must look visually distinct (diff={d})",
                    mode_renders[i].0,
                    mode_renders[j].0
                );
            }
        }
    }

    #[test]
    fn undo_redo_24_levels_and_joint_picking_on_stage() {
        let mut doc = PoseDocument::new();
        doc.ensure_rendered();

        // Picking a joint right at its projected 2D position must select it
        let head_2d = doc.joints_2d[J_HEAD];
        assert!(head_2d.visible, "Head joint must be visible on initial Hero Action stage");
        let picked = doc.pick_joint_at(head_2d.sx, head_2d.sy);
        assert_eq!(picked, Some(J_HEAD));
        assert_eq!(doc.selected_joint, J_HEAD);

        // Push 30 edits and verify undo stack caps at MAX_UNDO (24)
        for _ in 0..30 {
            doc.adjust_selected_axis(Axis::YawY, 5);
        }
        assert_eq!(doc.undo_stack.len(), MAX_UNDO);
        let latest = doc.pose.angles[J_HEAD].yaw;

        // Undo 5 times, then redo 5 times and verify exact restoration
        for _ in 0..5 {
            assert!(doc.undo());
        }
        assert_ne!(doc.pose.angles[J_HEAD].yaw, latest);
        assert_eq!(doc.redo_stack.len(), 5);
        for _ in 0..5 {
            assert!(doc.redo());
        }
        assert_eq!(doc.pose.angles[J_HEAD].yaw, latest);
    }

    #[test]
    fn exports_png_svg_and_pose_json_roundtrip_via_memory_fs() {
        let mut fs = MemoryFs::new();
        let mut doc = PoseDocument::new();
        doc.apply_pose_preset(PosePreset::SwordSlash);
        doc.apply_camera_preset(CameraPreset::LowAngle);
        doc.apply_light_preset(LightPreset::RimBack);
        doc.set_display_mode(DisplayMode::AnatomyProportions);
        doc.select_joint(J_R_ELBOW);
        doc.adjust_selected_axis(Axis::PitchX, -15);

        // 1. Export Studio Reference PNG & verify valid RGBA PNG decode
        let png_len = doc.export_png_to_fs(&mut fs).expect("PNG export");
        assert!(png_len > 1500);
        let png_bytes = fs.read_file(DEFAULT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        assert!(png_bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
        let decoded = decode_image(&png_bytes).expect("PNG decode roundtrip");
        assert_eq!(decoded.width, doc.cached_img.width);
        assert_eq!(decoded.height, doc.cached_img.height);

        // 2. Export Clean Vector Line-Art SVG & verify XML structure + layers
        let svg_len = doc.export_svg_to_fs(&mut fs).expect("SVG export");
        assert!(svg_len > 1500);
        let svg_bytes = fs.read_file(DEFAULT_SVG_PATH, 1024 * 1024).unwrap();
        let svg_str = core::str::from_utf8(&svg_bytes).unwrap();
        assert!(svg_str.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg_str.contains("id=\"proportions\""));
        assert!(svg_str.contains("id=\"limb-contours\""));
        assert!(svg_str.contains("id=\"skeleton\""));
        assert!(svg_str.contains("<ellipse"));
        assert!(svg_str.contains("<polygon"));
        assert!(svg_str.contains("</svg>"));

        // 3. Save & Load `.pose.json` round-trip
        let saved_pose = doc.pose;
        let saved_cam = doc.camera;
        let saved_light = doc.light;
        let saved_mode = doc.display_mode;
        let json_len = doc.save_pose_to_fs(&mut fs).expect(".pose.json save");
        assert!(json_len > 400);
        let raw_json = fs.read_file(DEFAULT_POSE_PATH, 256 * 1024).unwrap();
        assert!(core::str::from_utf8(&raw_json).unwrap().contains("posesketch-v1"));

        // Mutate document completely then reload from MemoryFs
        doc.apply_pose_preset(PosePreset::TPose);
        doc.apply_camera_preset(CameraPreset::Front);
        doc.set_display_mode(DisplayMode::WireSkeleton);
        assert_ne!(doc.pose, saved_pose);

        doc.load_pose_from_fs(&fs).expect(".pose.json load");
        assert_eq!(doc.pose, saved_pose);
        assert_eq!(doc.camera, saved_cam);
        assert_eq!(doc.light, saved_light);
        assert_eq!(doc.display_mode, saved_mode);
    }

    #[test]
    fn semantic_tree_invariants_and_action_routing() {
        let mut fs = MemoryFs::new();
        let mut doc = PoseDocument::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(total_nodes <= 96, "node count {total_nodes} exceeds 96");
        assert!(
            (35..=80).contains(&interactive),
            "interactive control count {interactive} outside 35..=80"
        );

        let ctl = tree.find(NID_APP_CTL).expect("app_control");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "PoseSketch Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);

        let stage = tree.find(NID_STAGE).expect("stage canvas");
        assert_eq!(stage.role, Role::Canvas);
        assert_ne!(stage.states & (CAP_COMMAND | CAP_SCROLL), 0);

        let jlist = tree.find(NID_JOINTS_LIST).expect("joints scrollarea");
        assert_eq!(jlist.role, Role::ScrollArea);
        assert_ne!(jlist.states & CAP_SCROLL, 0);
        assert_eq!(tree.find(NID_JOINT_BASE).unwrap().parent_id, NID_JOINTS_LIST);

        for sid in [
            NID_CAM_YAW_SLIDER,
            NID_CAM_PITCH_SLIDER,
            NID_CAM_ZOOM_SLIDER,
            NID_LIGHT_AZ_SLIDER,
            NID_LIGHT_EL_SLIDER,
            NID_PITCH_SLIDER,
            NID_YAW_SLIDER,
            NID_ROLL_SLIDER,
        ] {
            let sn = tree.find(sid).expect("slider node");
            assert_eq!(sn.role, Role::Slider);
            assert_ne!(sn.states & CAP_ADJUST, 0);
        }

        let ids: BTreeSet<u32> = tree.nodes().iter().map(|n| n.id).collect();
        assert_eq!(ids.len(), total_nodes, "duplicate semantic node IDs");

        // Exercise every major semantic action group and verify state mutation + Ok outcome
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_POSE_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose_name, "Running");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JOINT_BASE + J_L_ELBOW as u32, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_joint, J_L_ELBOW);

        let before_p = doc.pose.angles[J_L_ELBOW].pitch;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PITCH_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose.angles[J_L_ELBOW].pitch, before_p + 15);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_YAW_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ROLL_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET_JOINT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose.angles[J_L_ELBOW].pitch, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STEP_TOGGLE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.angle_step, 5);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MIRROR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET_POSE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose_name, "Standing");

        // Camera, light, display mode, toggles
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAM_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAM_YAW_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LIGHT_AZ_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LIGHT_EL_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LIGHT_PRESET_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.display_mode, DisplayMode::AnatomyProportions);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRID_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.grid_visible);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HANDLES_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_handles);

        // Stage direct commands & file exports through semantic actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("pose jump")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose_name, "Jump");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/hero_custom.pose.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.file_path, "/home/hero_custom.pose.json");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Semantic tree after mutations must remain valid v3 and change fingerprint
        let tree2 = build_semantic_tree(&doc);
        tree2.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(tree.fingerprint(), tree2.fingerprint());
    }

    #[test]
    fn layout_controls_are_strictly_in_bounds_and_non_overlapping() {
        use crate::layout::{self, UiTarget};
        let doc = PoseDocument::new();
        let tree = build_semantic_tree(&doc);
        let nodes = tree.nodes();

        // Check every pointer-clickable interactive node center hits a valid UiTarget
        for n in nodes {
            if (n.states & ST_INTERACTIVE) != 0
                && !matches!(
                    n.id,
                    NID_APP_CTL
                        | NID_JOINTS_LIST
                        | NID_CAM_YAW_SLIDER
                        | NID_CAM_PITCH_SLIDER
                        | NID_CAM_ZOOM_SLIDER
                        | NID_LIGHT_AZ_SLIDER
                        | NID_LIGHT_EL_SLIDER
                )
            {
                let cx = (n.rect.left + n.rect.right) / 2;
                let cy = (n.rect.top + n.rect.bottom) / 2;
                assert!(
                    layout::hit_ui(cx, cy).is_some(),
                    "interactive node {} ('{}') center ({cx},{cy}) did not hit any UiTarget",
                    n.id,
                    n.label
                );
            }
        }

        // Pairwise check that NO two nodes overlap anywhere in the window
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let inter = nodes[i].rect.intersect(nodes[j].rect);
                assert!(
                    inter.is_empty(),
                    "controls {} ('{}') and {} ('{}') overlap at {:?}",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[j].id,
                    nodes[j].label,
                    inter
                );
            }
        }

        // Verify stage hit returns Stage
        assert_eq!(layout::hit_ui(400, 300), Some(UiTarget::Stage));
    }

    #[test]
    fn semantic_node_count_and_stage_commands_verified() {
        let mut fs = MemoryFs::new();
        let mut doc = PoseDocument::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.len(), 78, "expected exactly 78 semantic nodes");
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(interactive, 77, "expected exactly 77 interactive controls");

        // Verify all NID_STAGE direct commands
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("orbit 60 22")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.camera.yaw_deg, doc.camera.pitch_deg), (60, 22));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("light -45 60")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.light.azimuth_deg, doc.light.elevation_deg), (-45, 60));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("joint 5 10 -20 5")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_joint, 5);
        assert_eq!(doc.pose.angles[5], crate::skeleton::JointAngles::new(10, -20, 5));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("mode wire")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.display_mode, DisplayMode::WireSkeleton);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("pose crouch")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose_name, "Crouch");
    }

    #[test]
    fn v3_app_ctl_commands_sliders_scroll_and_set_value_fallback() {
        let mut fs = MemoryFs::new();
        let mut doc = PoseDocument::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("pose running")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose_name, "Running");

        // Joint select, set, adjust, reset, mirror, step
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("joint.select head")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_joint, J_HEAD);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("joint.set head 15 -25 10")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose.angles[J_HEAD], crate::skeleton::JointAngles::new(15, -25, 10));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("joint.adjust pitch +10")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose.angles[J_HEAD].pitch, 25);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("joint.reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose.angles[J_HEAD], crate::skeleton::JointAngles::ZERO);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mirror")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("step 5")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.angle_step, 5);

        // Camera & Light presets, orbit, zoom, display mode, grid, handles
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("camera.preset side")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.camera.yaw_deg, 85);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("camera.orbit dyaw=-20 dpitch=10")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.camera.yaw_deg, doc.camera.pitch_deg), (65, 18));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("camera.zoom 140%")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.camera.zoom_pct, 140);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("light.preset rim")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.light.azimuth_deg, 145);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("light.set daz=-15 del=10")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.light.azimuth_deg, doc.light.elevation_deg), (130, 38));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mode 7.5h")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.display_mode, DisplayMode::AnatomyProportions);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("grid off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.grid_visible);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("handles off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_handles);

        // Sliders Adjust & SetValue + Scroll on NID_JOINTS_LIST and NID_STAGE
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PITCH_SLIDER, SemanticAction::Adjust("=35")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pose.angles[doc.selected_joint].pitch, 35);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_YAW_SLIDER, SemanticAction::Adjust("-20")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ROLL_SLIDER, SemanticAction::Adjust("+15")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAM_YAW_SLIDER, SemanticAction::Adjust("=45")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.camera.yaw_deg, 45);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAM_PITCH_SLIDER, SemanticAction::Adjust("+10")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAM_ZOOM_SLIDER, SemanticAction::Adjust("=120%")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.camera.zoom_pct, 120);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LIGHT_AZ_SLIDER, SemanticAction::Adjust("=30")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.light.azimuth_deg, 30);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LIGHT_EL_SLIDER, SemanticAction::Adjust("=60")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.light.elevation_deg, 60);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JOINTS_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.camera.yaw_deg, 60);

        // File ops + help, schema, status
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("path /home/cmd_test.pose.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("load")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.png")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.svg")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("pose"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        for bad in ["", "unknown", "pose bogus", "joint.select 99", "step 7", "mode xray"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut fs = MemoryFs::new();
        let mut doc = PoseDocument::new();
        let tree = build_semantic_tree(&doc);
        let mut logger = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("posesketch"));

        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("pose jump")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.pose_name, "Jump");
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "PoseSketch Control");

        assert_logger_bounded_and_redacted(&mut logger);
        doc.sem_log = logger;
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = PoseDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"posesketch\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&PoseDocument::new())"
        );
    }
}
