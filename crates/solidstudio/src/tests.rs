//! Comprehensive host unit & external-interop test suite for SolidStudio Pro.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, CAP_COMMAND, CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    ST_SELECTED,
};
use studio_io::{decode_image, encode_png, FsBackend, MemoryFs};

use crate::engine::{layout, AppState, InspectorTab, WIN_H, WIN_W};
use crate::formats::{read_obj, read_stl, read_stl_ascii, read_stl_binary, write_obj, write_stl_ascii, write_stl_binary};
use crate::math3d::{abs_f32, cos_f32, sin_f32, sqrt_f32, Vec3, PI};
use crate::model::{
    compute_mesh_mass, gen_box, gen_cone, gen_cylinder, gen_prism, gen_sphere, gen_torus, gen_tube,
    CadScene, ParamField, PrimitiveKind, Tri,
};
use crate::render3d::{CameraPreset, OrbitCamera, ShadingMode, ViewportRenderer, VIEWPORT_H, VIEWPORT_W};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
    NID_APP_CTL, NID_CAM_FRONT, NID_CAM_TOP, NID_EXP_ASC_STL, NID_EXP_BIN_STL, NID_EXP_OBJ,
    NID_EXP_PNG, NID_FILENAME, NID_IMP_OBJ, NID_IMP_STL, NID_MATERIAL_BASE, NID_ORBIT_RIGHT,
    NID_PARAM_INC_BASE, NID_PART_ARRAY, NID_PART_DELETE, NID_PART_DUP, NID_PART_ITEM_BASE,
    NID_PART_LIST, NID_PART_MIRROR_X, NID_PRIM_BASE, NID_REDO, NID_SHADE_BASE, NID_TAB_FILES,
    NID_TAB_PARAMS, NID_UNDO, NID_VIEWPORT,
};

fn quantize_vertex(v: Vec3) -> (i64, i64, i64) {
    (
        (v.x * 1000.0).round() as i64,
        (v.y * 1000.0).round() as i64,
        (v.z * 1000.0).round() as i64,
    )
}

/// Verify that a triangle mesh is closed, manifold, and consistently outward-wound:
/// every directed edge `(a -> b)` has an exact opposite `(b -> a)`, and signed volume > 0.
fn assert_closed_manifold_outward(tris: &[Tri], label: &str) {
    assert!(!tris.is_empty(), "{label} has no triangles");
    let mut directed: HashMap<((i64, i64, i64), (i64, i64, i64)), usize> = HashMap::new();
    let mut signed_vol6 = 0.0f32;
    for t in tris {
        signed_vol6 += t.v[0].dot(t.v[1].cross(t.v[2]));
        let q = [quantize_vertex(t.v[0]), quantize_vertex(t.v[1]), quantize_vertex(t.v[2])];
        for &(a, b) in &[(q[0], q[1]), (q[1], q[2]), (q[2], q[0])] {
            assert_ne!(a, b, "{label} has degenerate zero-length edge");
            *directed.entry((a, b)).or_insert(0) += 1;
        }
    }
    assert!(
        signed_vol6 > 0.0,
        "{label} signed volume is not outward positive: {signed_vol6}"
    );
    for (&(a, b), &cnt) in &directed {
        assert_eq!(cnt, 1, "{label} non-manifold duplicate directed edge");
        let rev = directed.get(&(b, a)).copied().unwrap_or(0);
        assert_eq!(rev, 1, "{label} open boundary or inverted winding on edge {a:?}->{b:?}");
    }
}

#[test]
fn pure_rust_no_std_math_accuracy() {
    for deg in (-360..=360).step_by(15) {
        let rad = (deg as f32) * PI / 180.0;
        let s = sin_f32(rad);
        let c = cos_f32(rad);
        assert!((s - rad.sin()).abs() < 1e-5, "sin({deg}) mismatch: {s} vs {}", rad.sin());
        assert!((c - rad.cos()).abs() < 1e-5, "cos({deg}) mismatch: {c} vs {}", rad.cos());
    }
    for &x in &[0.0f32, 0.25, 1.0, 2.0, 9.0, 144.0, 12345.67] {
        let sq = sqrt_f32(x);
        assert!((sq - x.sqrt()).abs() <= 1e-4 * x.sqrt().max(1.0), "sqrt({x}) mismatch");
    }
}

#[test]
fn primitives_manifold_triangle_counts_and_analytic_volumes() {
    // 1. Box (20 x 30 x 40) -> 12 tris, V = 24000, A = 5200
    let box_tris = gen_box(20.0, 30.0, 40.0);
    assert_eq!(box_tris.len(), 12);
    assert_closed_manifold_outward(&box_tris, "Box");
    let (v, a, bb) = compute_mesh_mass(&box_tris);
    assert!((v - 24_000.0).abs() < 1.0, "box vol={v}");
    assert!((a - 5_200.0).abs() < 1.0, "box area={a}");
    assert_eq!(bb.size(), Vec3::new(20.0, 30.0, 40.0));

    // 2. Cylinder (R=15, H=20, segs=32) -> 128 tris, V ≈ pi*15^2*20
    let cyl_tris = gen_cylinder(15.0, 20.0, 32);
    assert_eq!(cyl_tris.len(), 128);
    assert_closed_manifold_outward(&cyl_tris, "Cylinder");
    let (vc, _, _) = compute_mesh_mass(&cyl_tris);
    let expected_cyl = PI * 15.0 * 15.0 * 20.0;
    assert!((vc - expected_cyl).abs() / expected_cyl < 0.015, "cyl vol={vc} vs {expected_cyl}");

    // 3. Sphere (R=12, rings=14, segs=24) -> 2*24*13 = 624 tris
    let sph_tris = gen_sphere(12.0, 14, 24);
    assert_eq!(sph_tris.len(), 2 * 24 * 13);
    assert_closed_manifold_outward(&sph_tris, "Sphere");
    let (vs, _, _) = compute_mesh_mass(&sph_tris);
    let expected_sph = (4.0 / 3.0) * PI * 12.0 * 12.0 * 12.0;
    assert!((vs - expected_sph).abs() / expected_sph < 0.05, "sph vol={vs} vs {expected_sph}");

    // 4. Frustum Cone & Pointed Cone
    let frustum = gen_cone(18.0, 6.0, 24.0, 24);
    assert_eq!(frustum.len(), 96);
    assert_closed_manifold_outward(&frustum, "Frustum");
    let (vf, _, _) = compute_mesh_mass(&frustum);
    let expected_fr = (PI * 24.0 / 3.0) * (18.0 * 18.0 + 18.0 * 6.0 + 6.0 * 6.0);
    assert!((vf - expected_fr).abs() / expected_fr < 0.02, "frustum vol={vf}");

    let pointed = gen_cone(15.0, 0.0, 20.0, 24);
    assert_eq!(pointed.len(), 48);
    assert_closed_manifold_outward(&pointed, "PointedCone");

    // 5. Torus (R=20, r=5, 24x16) -> 768 tris, V ≈ 2 * pi^2 * R * r^2
    let tor_tris = gen_torus(20.0, 5.0, 24, 16);
    assert_eq!(tor_tris.len(), 2 * 24 * 16);
    assert_closed_manifold_outward(&tor_tris, "Torus");
    let (vt, _, _) = compute_mesh_mass(&tor_tris);
    let expected_tor = 2.0 * PI * PI * 20.0 * 25.0;
    assert!((vt - expected_tor).abs() / expected_tor < 0.06, "torus vol={vt} vs {expected_tor}");

    // 6. HexPrism (R=10, H=15, 6 sides) -> 24 tris
    let hex_tris = gen_prism(10.0, 15.0, 6);
    assert_eq!(hex_tris.len(), 24);
    assert_closed_manifold_outward(&hex_tris, "HexPrism");
    let (vh, _, _) = compute_mesh_mass(&hex_tris);
    let expected_hex = 1.5 * 3.0f32.sqrt() * 100.0 * 15.0;
    assert!((vh - expected_hex).abs() < 2.0, "hex vol={vh} vs {expected_hex}");

    // 7. Tube (Ro=20, Ri=10, H=26, 24 segs) -> 192 tris, V ≈ pi*(400-100)*26
    let tube_tris = gen_tube(20.0, 10.0, 26.0, 24);
    assert_eq!(tube_tris.len(), 192);
    assert_closed_manifold_outward(&tube_tris, "Tube");
    let (vtb, _, _) = compute_mesh_mass(&tube_tris);
    let expected_tube = PI * (400.0 - 100.0) * 26.0;
    assert!((vtb - expected_tube).abs() / expected_tube < 0.02, "tube vol={vtb}");
}

#[test]
fn showcase_assembly_mass_properties_and_feature_tree_undo_redo() {
    let mut scene = CadScene::new_flange_showcase();
    assert_eq!(scene.parts.len(), 7);
    let (meshes, mass) = scene.evaluate();
    assert_eq!(meshes.len(), 7);
    assert_eq!(mass.visible_parts, 7);
    assert!(mass.triangle_count >= 900, "expected rich showcase mesh, got {}", mass.triangle_count);
    assert!(mass.volume_mm3 > 70_000.0, "unexpected low showcase volume: {}", mass.volume_mm3);
    assert!(mass.surface_area_mm2 > 15_000.0);
    let sz = mass.bbox.size();
    assert!((sz.x - 80.0).abs() < 1.0 && (sz.z - 80.0).abs() < 1.0 && sz.y > 40.0);

    // Operations: Add, Duplicate, Mirror X, Polar Array, Param step, Delete, 16-level Undo/Redo
    let base_count = scene.parts.len();
    assert!(scene.add_primitive(PrimitiveKind::Sphere).is_some());
    assert_eq!(scene.parts.len(), base_count + 1);
    assert!(scene.duplicate_selected().is_some());
    assert!(scene.mirror_selected_x().is_some());
    assert_eq!(scene.polar_array_selected(4), 3);
    assert!(scene.step_selected_param(ParamField::DimA, 1));
    assert!(scene.delete_selected());

    // Push past 16 undo steps to verify bounded history ring
    for _ in 0..20 {
        scene.step_selected_param(ParamField::PosY, 1);
    }
    assert_eq!(scene.undo_len(), 16);
    for _ in 0..16 {
        assert!(scene.undo());
    }
    assert!(!scene.undo());
    assert_eq!(scene.redo_len(), 16);
    assert!(scene.redo());
}

#[test]
fn software_3d_zbuffer_render_all_shading_modes_and_views() {
    let scene = CadScene::new_flange_showcase();
    let (meshes, _) = scene.evaluate();
    let mut renderer = ViewportRenderer::new(VIEWPORT_W, VIEWPORT_H);
    let mut cam = OrbitCamera::default_iso();

    let mut mode_hashes = Vec::new();
    for mode in ShadingMode::ALL {
        renderer.render(&meshes, &cam, mode);
        // Check non-empty shaded pixels distinct from background gradient
        let mut distinct_colors = std::collections::HashSet::new();
        for &px in &renderer.image.pixels {
            distinct_colors.insert(px);
        }
        assert!(
            distinct_colors.len() >= 25,
            "mode {:?} rendered too few distinct colors ({})",
            mode,
            distinct_colors.len()
        );
        // Simple FNV-1a fingerprint to confirm each shading mode renders distinctly
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &px in &renderer.image.pixels {
            h ^= px as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        mode_hashes.push(h);
    }
    // Every shading mode produces a visually distinct framebuffer
    for i in 0..mode_hashes.len() {
        for j in (i + 1)..mode_hashes.len() {
            assert_ne!(mode_hashes[i], mode_hashes[j], "shading modes {i} and {j} identical");
        }
    }

    // Verify camera presets change rendered image
    cam.apply_preset(CameraPreset::Front);
    renderer.render(&meshes, &cam, ShadingMode::ShadedEdges);
    let front_px = renderer.image.pixels.clone();
    cam.apply_preset(CameraPreset::Top);
    renderer.render(&meshes, &cam, ShadingMode::ShadedEdges);
    assert_ne!(front_px, renderer.image.pixels);
}

#[test]
fn binary_stl_exact_roundtrip_and_volume_preservation() {
    let scene = CadScene::new_flange_showcase();
    let (meshes, orig_mass) = scene.evaluate();
    let bytes = write_stl_binary(&meshes);

    // Binary STL spec: 84 + 50 * N bytes, never starts with "solid "
    assert!(!bytes.starts_with(b"solid "));
    assert_eq!(bytes.len(), 84 + orig_mass.triangle_count * 50);

    let decoded = read_stl_binary(&bytes).expect("read_stl_binary failed");
    assert_eq!(decoded.len(), orig_mass.triangle_count);

    // Auto-detect reader must also succeed
    let (_, auto_dec) = read_stl(&bytes).expect("auto read_stl binary failed");
    assert_eq!(auto_dec.len(), orig_mass.triangle_count);

    let (vol, area, bb) = compute_mesh_mass(&decoded);
    assert!((vol - orig_mass.volume_mm3).abs() < 1.0, "vol mismatch {vol} vs {}", orig_mass.volume_mm3);
    assert!((area - orig_mass.surface_area_mm2).abs() < 1.0);
    assert!((bb.size().x - orig_mass.bbox.size().x).abs() < 1e-3);
}

#[test]
fn ascii_stl_exact_roundtrip_and_auto_detect() {
    let scene = CadScene::new_flange_showcase();
    let (meshes, orig_mass) = scene.evaluate();
    let bytes = write_stl_ascii(&meshes, "Flange_Assembly");
    let text = std::str::from_utf8(&bytes).expect("ASCII STL must be UTF-8");
    assert!(text.starts_with("solid Flange_Assembly\n"));
    assert!(text.trim_end().ends_with("endsolid Flange_Assembly"));

    let (name, decoded) = read_stl_ascii(&bytes).expect("read_stl_ascii failed");
    assert_eq!(name, "Flange_Assembly");
    assert_eq!(decoded.len(), orig_mass.triangle_count);

    let (auto_name, auto_dec) = read_stl(&bytes).expect("auto read_stl ascii failed");
    assert_eq!(auto_name, "Flange_Assembly");
    assert_eq!(auto_dec.len(), orig_mass.triangle_count);

    let (vol, _, _) = compute_mesh_mass(&decoded);
    assert!((vol - orig_mass.volume_mm3).abs() < 2.0, "ascii stl vol drift: {vol}");
}

#[test]
fn wavefront_obj_multi_object_roundtrip_and_quad_fan_triangulation() {
    let scene = CadScene::new_flange_showcase();
    let (meshes, orig_mass) = scene.evaluate();
    let obj_bytes = write_obj(&meshes);
    let text = std::str::from_utf8(&obj_bytes).expect("OBJ must be UTF-8");
    assert!(text.contains("o Base_Flange\n"));
    assert!(text.contains("o Central_Hub\n"));
    assert!(text.contains("o Top_Collar\n"));

    let groups = read_obj(&obj_bytes).expect("read_obj failed");
    assert_eq!(groups.len(), 7);
    assert_eq!(groups[0].0, "Base_Flange");
    assert_eq!(groups[1].0, "Central_Hub");
    assert_eq!(groups[2].0, "Top_Collar");

    let all_tris: Vec<Tri> = groups.into_iter().flat_map(|(_, t)| t).collect();
    assert_eq!(all_tris.len(), orig_mass.triangle_count);
    let (vol, _, _) = compute_mesh_mass(&all_tris);
    assert!((vol - orig_mass.volume_mm3).abs() < 2.0);

    // Also test quad + negative-index OBJ parsing
    let quad_obj = b"o QuadPlate\nv 0 0 0\nv 10 0 0\nv 10 10 0\nv 0 10 0\nf -4 -3 -2 -1\n";
    let qg = read_obj(quad_obj).expect("quad obj parse");
    assert_eq!(qg.len(), 1);
    assert_eq!(qg[0].1.len(), 2); // 1 quad -> 2 triangles
}

#[test]
fn semantic_ui_tree_invariants_and_full_agentic_workflow() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    // 1. Validate Parameters tab semantic tree v3 (>50 interactive controls, <=96 total)
    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);
    assert!(tree.len() <= 96, "tree too large: {}", tree.len());
    let interactive_count = tree.nodes().iter().filter(|n| (n.states & ST_INTERACTIVE) != 0).count();
    assert!(
        interactive_count >= 50,
        "expected >= 50 interactive controls, got {}",
        interactive_count
    );
    let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL must exist");
    assert_eq!(ctl.role, Role::Command);
    assert_eq!(ctl.label, "SolidStudio Control");
    assert_ne!(ctl.states & CAP_COMMAND, 0);
    assert_ne!(ctl.states & CAP_SET_VALUE, 0);
    assert_eq!(tree.find(NID_VIEWPORT).unwrap().role, Role::Canvas);
    assert_eq!(tree.find(NID_PART_LIST).unwrap().role, Role::ScrollArea);
    assert_eq!(
        tree.find(NID_PART_ITEM_BASE).unwrap().parent_id,
        NID_PART_LIST
    );
    assert_eq!(tree.find(NID_FILENAME).unwrap().role, Role::Textbox);

    // 2. Add Box, Cylinder, Sphere, Cone, Torus, Tube via semantic IDs
    let start_parts = state.scene.parts.len();
    for i in 0..7 {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_PRIM_BASE + i, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
    }
    assert_eq!(state.scene.parts.len(), start_parts + 7);

    // 3. Test Camera, Orbit, Shading, Parameters, Material, Mirror, Array, Delete, Undo/Redo
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_CAM_FRONT, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(abs_f32(state.camera.yaw_deg), 0.0);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_CAM_TOP, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.camera.pitch_deg, 85.0);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_ORBIT_RIGHT, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_SHADE_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.shading, ShadingMode::Wireframe);

    let prev_w = state.scene.selected().unwrap().dim_a;
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PARAM_INC_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.scene.selected().unwrap().dim_a > prev_w);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_MATERIAL_BASE + 5, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.scene.selected().unwrap().material_idx, 5);

    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PART_DUP, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PART_MIRROR_X, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PART_ARRAY, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PART_DELETE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

    // 4. Viewport SetValue command
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT, SemanticAction::SetValue("orbit 45,30")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.camera.yaw_deg, 45.0);

    // 5. Filename + Export Binary STL, ASCII STL, OBJ, PNG + Re-import STL & OBJ via MemoryFs
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_FILENAME, SemanticAction::SetValue("agent_part")),
        SemanticOutcome::Ok
    );
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_BIN_STL, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_ASC_STL, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_OBJ, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);

    assert!(fs.read_file("/home/agent_part.stl", 8 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_part_ascii.stl", 8 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_part.obj", 8 * 1024 * 1024).is_ok());
    let png = fs.read_file("/home/agent_part.png", 8 * 1024 * 1024).expect("png exported");
    let dec_png = decode_image(&png).expect("decode exported png");
    assert_eq!((dec_png.width, dec_png.height), (VIEWPORT_W, VIEWPORT_H));

    // Import back STL & OBJ
    let before_imp = state.scene.parts.len();
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_IMP_STL, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.scene.parts.len(), before_imp + 1);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_IMP_OBJ, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.scene.parts.len() > before_imp + 1);

    // 6. Switch to Files tab and validate semantic tree v3
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_FILES, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(state.inspector_tab, InspectorTab::Files);
    let files_tree = build_semantic_tree(&state, &l);
    files_tree.assert_valid_v3(WIN_W, WIN_H);
    assert_ne!(files_tree.find(NID_TAB_FILES).unwrap().states & ST_SELECTED, 0);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_PARAMS, SemanticAction::Select), SemanticOutcome::Ok);
}

#[test]
fn semantic_v3_commands_scroll_adjust_logger_and_schema_json() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    // Verify startup lifecycle log
    assert!(state.sem_log.entries().iter().any(|e| e.verb == "app.start"));

    // NID_APP_CTL Command + SetValue fallback covering CAD modeling, transforms, camera, export/import
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::SetValue("add torus")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.scene.parts.len(), 8);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("move x=12 y=25 z=-8")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.scene.selected().unwrap().pos, [12.0, 25.0, -8.0]);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("rotate x=15 y=45 z=30")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.scene.selected().unwrap().rot_deg, [15.0, 45.0, 30.0]);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("scale a=30 b=8")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.scene.selected().unwrap().dim_a, 30.0);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("param x +10")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.scene.selected().unwrap().pos[0], 22.0);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("material brass")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.scene.selected().unwrap().material().short, "Brass");

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("visibility off")
        ),
        SemanticOutcome::Ok
    );
    assert!(!state.scene.selected().unwrap().visible);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("visibility on")
        ),
        SemanticOutcome::Ok
    );
    assert!(state.scene.selected().unwrap().visible);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("camera top")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("orbit dyaw=20 dpitch=-10")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("zoom =150")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.camera.distance as i32, 150);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("shade xray")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.shading, ShadingMode::XRay);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("export stl name=cmd_part")
        ),
        SemanticOutcome::Ok
    );
    assert!(fs.read_file("/home/cmd_part.stl", 8 * 1024 * 1024).is_ok());

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("import stl")
        ),
        SemanticOutcome::Ok
    );

    // Scroll & Adjust on NID_VIEWPORT, NID_PART_LIST, and NID_PARAM_INC_BASE
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("right")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT, SemanticAction::Adjust("-20")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.camera.distance as i32, 130);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PART_LIST, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PARAM_INC_BASE, SemanticAction::Adjust("+5")),
        SemanticOutcome::Ok
    );

    // help, schema, status & invalid command rejection
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("Commands:"));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("Schema v3"));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("unknown_cmd")),
        SemanticOutcome::Unsupported
    );

    // dispatch_action_logged + bounded/redacted logger contract
    let pre = build_semantic_tree(&state, &l);
    let mut outer = core::mem::replace(&mut state.sem_log, SemanticLogger::new("solidstudio"));
    let out = dispatch_action_logged(
        NID_APP_CTL,
        99,
        Some(SemanticAction::SetValue("scene.demo")),
        &mut outer,
        2000,
        Some(&pre),
        |nid, act| handle_semantic_act(&mut state, &l, &mut fs, nid, act),
    );
    merge_semantic_log(&mut outer, &state.sem_log);
    state.sem_log = outer;
    assert_eq!(out, SemanticOutcome::Ok);
    assert!(state.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
    assert_logger_bounded_and_redacted(&mut state.sem_log);

    // schema_json valid, <= 8 KiB, contains every command verb, and matches checked-in file
    let fresh = AppState::new();
    let json = schema_json(&fresh, &l);
    assert!(json.len() <= SCHEMA_JSON_MAX, "schema_json too large: {}", json.len());
    assert!(json.contains("\"app_id\":\"solidstudio\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(json.contains(&needle), "missing verb {}", cmd.verb);
    }
    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(disk, json, "checked-in semantic.schema.json must match schema_json()");
}

#[test]
fn write_verified_sample_interop_artifacts() {
    let state = AppState::new();
    let bin_stl = write_stl_binary(&state.meshes);
    let asc_stl = write_stl_ascii(&state.meshes, "Mechanical_Flange_Assembly");
    let obj = write_obj(&state.meshes);
    let png = encode_png(&state.renderer.image);

    assert_eq!(bin_stl.len(), 84 + state.mass.triangle_count * 50);
    assert!(asc_stl.starts_with(b"solid Mechanical_Flange_Assembly\n"));
    assert!(obj.starts_with(b"# SolidStudio Pro Wavefront OBJ"));
    assert!(png.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));

    let dir = Path::new("/tmp/fmos_interop_v05/solidstudio");
    fs::create_dir_all(dir).expect("create /tmp/fmos_interop_v05/solidstudio");
    fs::write(dir.join("assembly_bin.stl"), &bin_stl).expect("write assembly_bin.stl");
    fs::write(dir.join("assembly_ascii.stl"), &asc_stl).expect("write assembly_ascii.stl");
    fs::write(dir.join("assembly.obj"), &obj).expect("write assembly.obj");
    fs::write(dir.join("render.png"), &png).expect("write render.png");

    // Re-read from disk to confirm valid persisted artifacts
    let dec_bin = read_stl_binary(&fs::read(dir.join("assembly_bin.stl")).unwrap()).unwrap();
    let (_, dec_asc) = read_stl_ascii(&fs::read(dir.join("assembly_ascii.stl")).unwrap()).unwrap();
    let dec_obj = read_obj(&fs::read(dir.join("assembly.obj")).unwrap()).unwrap();
    let dec_png = decode_image(&fs::read(dir.join("render.png")).unwrap()).unwrap();

    assert_eq!(dec_bin.len(), state.mass.triangle_count);
    assert_eq!(dec_asc.len(), state.mass.triangle_count);
    assert_eq!(dec_obj.len(), 7);
    assert_eq!((dec_png.width, dec_png.height), (VIEWPORT_W, VIEWPORT_H));
}

#[test]
fn material_grid_2x4_unclipped_row2_non_overlapping_and_spawn_no_zfighting() {
    use crate::model::MATERIALS;

    let l = layout();
    // 1. All 8 materials use full unclipped names and 2x4 buttons >= 100px wide above filename_box
    let expected = ["Steel", "Cobalt", "Slate", "Brass", "Copper", "Emerald", "Crimson", "Ivory"];
    for (i, &name) in expected.iter().enumerate() {
        assert_eq!(MATERIALS[i].short, name);
        let r = l.mat_swatches[i];
        assert!(r.width() >= 100, "material button {i} too narrow: {}", r.width());
        assert!(r.bottom < l.filename_box.top, "material button {i} overlaps filename box");
    }
    for i in 0..8 {
        for j in (i + 1)..8 {
            assert!(l.mat_swatches[i].intersect(l.mat_swatches[j]).is_empty(), "material swatches {i},{j} overlap");
        }
    }

    // 2. Row 2 toolbar buttons strictly inside mode_bar and pairwise disjoint
    let mut row2 = Vec::new();
    for &(_, r) in &l.prim_btns { row2.push(r); }
    row2.extend_from_slice(&[
        l.btn_cam_iso, l.btn_cam_front, l.btn_cam_top, l.btn_cam_right, l.btn_cam_reset,
        l.btn_zoom_out, l.btn_zoom_in, l.btn_orbit_left, l.btn_orbit_right, l.btn_orbit_up,
    ]);
    for &(_, r) in &l.shade_btns { row2.push(r); }
    for (idx, r) in row2.iter().enumerate() {
        assert!(r.left >= l.mode_bar.left && r.right <= l.mode_bar.right, "row2[{idx}] out of mode_bar");
        for other in &row2[(idx + 1)..] {
            assert!(r.intersect(*other).is_empty(), "row2 buttons overlap: {r:?} vs {other:?}");
        }
    }

    // 3. Adding a Box to a blank scene spawns cleanly adjacent (no coplanar Z-fighting with origin box)
    let mut scene = CadScene::new_blank();
    scene.add_primitive(PrimitiveKind::Box).unwrap();
    let (meshes, _) = scene.evaluate();
    let (_, _, bb0) = compute_mesh_mass(&meshes[0].tris);
    let (_, _, bb1) = compute_mesh_mass(&meshes[1].tris);
    let sep_x = bb1.min.x > bb0.max.x || bb0.min.x > bb1.max.x;
    let sep_z = bb1.min.z > bb0.max.z || bb0.min.z > bb1.max.z;
    assert!(sep_x || sep_z, "added Box overlaps origin Box: {bb0:?} vs {bb1:?}");
}
