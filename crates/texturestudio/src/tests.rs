//! Comprehensive host unit & interop test suite for TextureStudio Pro.
//!
//! Covers pure-Rust `no_std` math helpers, seamless UV wrap painting across borders,
//! Sobel Height-to-Normal baking, Cook-Torrance 3D PBR lighting across all 4 meshes,
//! Procedural Smart Generators + 16-level Undo/Redo, 4-map PNG PBR export,
//! Wavefront OBJ+MTL export, Semantic UI tree + action dispatch, and interop sample generation.

use std::fs;
use std::path::Path;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, NID_APP_CTL, SCHEMA_JSON_MAX, ST_CHECKED, ST_INTERACTIVE,
    ST_SELECTED,
};
use studio_io::{decode_image, encode_png, FsBackend, MemoryFs};

use crate::engine::{layout, AppState, FocusArea, WIN_H, WIN_W};
use crate::math::{asin_f32, atan2_f32, cos_f32, sin_f32, sqrt_f32, PI};
use crate::mesh3d::{build_obj_and_mtl, render_pbr_preview, Camera3D, MeshKind};
use crate::pbr::{pack_rgba, unpack_rgba, Channel, MaterialPreset, PbrMaps, TEX_SIZE};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_BRUSH_PLUS,
    NID_BRUSH_SLIDER, NID_CANVAS_2D, NID_CHANNEL_BASE, NID_EXPORT_PREFIX, NID_EXP_ALL,
    NID_EXP_OBJ, NID_EXP_PBR, NID_GEN_BAKE_NORMAL, NID_GEN_EDGE_WEAR, NID_GEN_GRIME,
    NID_GEN_PANEL_GRID, NID_MATERIALS_LIST, NID_MATERIAL_BASE, NID_MESH_BASE, NID_NORM_STRENGTH,
    NID_ORB_RIGHT, NID_REDO, NID_UNDO, NID_VAL_SLIDER, NID_VIEWPORT_3D, NID_WRAP_MODE,
};

#[test]
fn pure_rust_nostd_math_accuracy() {
    for deg in (-360..=360).step_by(15) {
        let rad = (deg as f32) * (PI / 180.0);
        assert!((sin_f32(rad) - rad.sin()).abs() < 1e-4, "sin mismatch at {deg} deg");
        assert!((cos_f32(rad) - rad.cos()).abs() < 1e-4, "cos mismatch at {deg} deg");
    }
    for &v in &[0.0f32, 0.01, 0.25, 1.0, 2.0, 9.0, 123.456] {
        assert!((sqrt_f32(v) - v.sqrt()).abs() < 1e-4, "sqrt mismatch at {v}");
    }
    for &(y, x) in &[(1.0f32, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0), (0.2, 0.9), (-0.8, 0.1)] {
        assert!((atan2_f32(y, x) - y.atan2(x)).abs() < 2e-4, "atan2 mismatch ({y},{x})");
    }
    for &s in &[-1.0f32, -0.5, 0.0, 0.5, 1.0] {
        assert!((asin_f32(s) - s.asin()).abs() < 2e-4, "asin mismatch at {s}");
    }
}

#[test]
fn seamless_uv_wrap_painting_crosses_edges_cleanly() {
    let mut maps = PbrMaps::new_blank();
    let gold = MaterialPreset::GoldFoil.props().albedo;

    // Paint right across the x=255 -> x=0 seam and y=255 -> y=0 seam with wrap=true
    maps.stroke_segment(252, 252, 260, 260, 8, true, true, Channel::AllPbr, MaterialPreset::GoldFoil, gold, 200);

    // Both sides of the seam must receive Gold Foil (high metallic, low roughness, golden albedo)
    for &(ux, uy) in &[(254usize, 254usize), (255, 255), (0, 0), (3, 3)] {
        let idx = PbrMaps::idx(ux, uy);
        let (r, g, b, _) = unpack_rgba(maps.albedo[idx]);
        assert!(r > 180 && g > 140 && b < 110, "expected gold at ({ux},{uy}), got ({r},{g},{b})");
        assert!(maps.metallic[idx] > 210, "expected high metallic at ({ux},{uy}), got {}", maps.metallic[idx]);
        assert!(maps.roughness[idx] < 90, "expected low roughness at ({ux},{uy}), got {}", maps.roughness[idx]);
    }

    // With wrap=false, painting near x=254 must NOT bleed across to x=0
    let mut clamped = PbrMaps::new_blank();
    clamped.stroke_segment(254, 128, 254, 128, 8, true, false, Channel::Albedo, MaterialPreset::GoldFoil, pack_rgba(255, 0, 0, 255), 200);
    assert_eq!(unpack_rgba(clamped.albedo[PbrMaps::idx(254, 128)]).0, 255);
    assert_eq!(clamped.albedo[PbrMaps::idx(0, 128)], pack_rgba(128, 138, 152, 255));
}

#[test]
fn sobel_height_to_normal_generation_orientation_and_wrap() {
    let mut maps = PbrMaps::new_blank();
    // Flat height -> neutral OpenGL normal (128, 128, 255)
    assert_eq!(maps.normal[PbrMaps::idx(64, 64)], pack_rgba(128, 128, 255, 255));

    // Stamp a raised hemispherical rivet at center (128, 128) and bake Sobel normal
    maps.stamp_rivet(128, 128, 14, true);
    maps.bake_normal_map();

    // Center apex of dome should point mostly outward (+Z, B > 220)
    let (_, _, center_b, _) = unpack_rgba(maps.normal[PbrMaps::idx(128, 128)]);
    assert!(center_b > 220, "dome apex should point outward, got B={center_b}");

    // Left slope (x < 128): height rises toward +x -> normal tilts LEFT (R < 110)
    let (left_r, _, _, _) = unpack_rgba(maps.normal[PbrMaps::idx(118, 128)]);
    // Right slope (x > 128): height falls toward +x -> normal tilts RIGHT (R > 146)
    let (right_r, _, _, _) = unpack_rgba(maps.normal[PbrMaps::idx(138, 128)]);
    assert!(left_r < 110 && right_r > 146, "expected horizontal normal tilt, got left_r={left_r} right_r={right_r}");

    // Top slope (y < 128): height rises downward -> OpenGL normal tilts UP (G > 146)
    let (_, top_g, _, _) = unpack_rgba(maps.normal[PbrMaps::idx(128, 118)]);
    // Bottom slope (y > 128): height falls downward -> OpenGL normal tilts DOWN (G < 110)
    let (_, bot_g, _, _) = unpack_rgba(maps.normal[PbrMaps::idx(128, 138)]);
    assert!(top_g > 146 && bot_g < 110, "expected vertical normal tilt, got top_g={top_g} bot_g={bot_g}");
}

#[test]
fn pbr_3d_lighting_renders_all_4_meshes_and_responds_to_light_and_material() {
    let maps = PbrMaps::new_scifi_alloy_starter();
    let cam = Camera3D::default();

    let mut renders = Vec::new();
    for &mesh in &MeshKind::ALL {
        let img = render_pbr_preview(&maps, mesh, cam, 96);
        assert_eq!((img.width, img.height), (96, 96));
        // Must have strong tonal dynamic range (lit metallic highlights vs dark studio backdrop)
        let mut min_luma = 255u32;
        let mut max_luma = 0u32;
        for &px in &img.pixels {
            let (r, g, b, _) = unpack_rgba(px);
            let luma = (r as u32 * 3 + g as u32 * 6 + b as u32) / 10;
            min_luma = min_luma.min(luma);
            max_luma = max_luma.max(luma);
        }
        assert!(
            max_luma - min_luma > 90,
            "mesh {:?} render lacks PBR highlight contrast (min={min_luma}, max={max_luma})",
            mesh
        );
        renders.push((mesh, img));
    }

    // All 4 meshes must produce distinct silhouettes/renders
    for i in 0..renders.len() {
        for j in (i + 1)..renders.len() {
            assert_ne!(
                renders[i].1.pixels, renders[j].1.pixels,
                "meshes {:?} and {:?} should render distinctly",
                renders[i].0, renders[j].0
            );
        }
    }

    // Rotating key light changes 3D shaded pixels significantly
    let mut cam_rot = cam;
    cam_rot.light_azim_deg = 160;
    let img_rot = render_pbr_preview(&maps, MeshKind::Sphere, cam_rot, 96);
    assert_ne!(img_rot.pixels, renders[0].1.pixels);
}

#[test]
fn smart_generators_and_16_level_undo_redo() {
    let mut maps = PbrMaps::new_scifi_alloy_starter();
    let orig_albedo = maps.albedo.clone();
    let orig_height = maps.height.clone();

    maps.apply_smart_edge_wear();
    assert_ne!(maps.albedo, orig_albedo);
    let after_wear = maps.albedo.clone();

    maps.apply_smart_grime_noise();
    assert_ne!(maps.albedo, after_wear);
    let after_grime = maps.albedo.clone();

    maps.apply_smart_panel_grid();
    assert_ne!(maps.albedo, after_grime);
    assert_ne!(maps.height, orig_height);

    // Undo all 3 smart generators back to exact starter maps
    assert!(maps.undo());
    assert_eq!(maps.albedo, after_grime);
    assert!(maps.undo());
    assert_eq!(maps.albedo, after_wear);
    assert!(maps.undo());
    assert_eq!(maps.albedo, orig_albedo);
    assert_eq!(maps.height, orig_height);

    // Redo restores forward
    assert!(maps.redo());
    assert_eq!(maps.albedo, after_wear);

    // 16-level Undo ring cap verification
    for i in 0..20 {
        maps.push_undo();
        maps.roughness[i] = (i * 11) as u8;
    }
    assert_eq!(maps.undo_len(), 16);
}

#[test]
fn export_4_map_pbr_png_pack_and_decode_roundtrip() {
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    state.set_export_prefix("alloy_hull");

    let paths = state.export_pbr_pngs(&mut fs).expect("export_pbr_pngs");
    assert_eq!(paths.len(), 4);
    assert_eq!(paths[0], "/home/alloy_hull_albedo.png");
    assert_eq!(paths[1], "/home/alloy_hull_roughness.png");
    assert_eq!(paths[2], "/home/alloy_hull_metallic.png");
    assert_eq!(paths[3], "/home/alloy_hull_normal.png");

    for path in &paths {
        let raw = fs.read_file(path, 4 * 1024 * 1024).expect("read exported png");
        assert!(raw.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]), "invalid PNG signature for {path}");
        let img = decode_image(&raw).expect("decode_image failed");
        assert_eq!((img.width, img.height), (TEX_SIZE as u32, TEX_SIZE as u32));
    }

    // Normal map PNG must have average blue channel > 200 (tangent-space +Z dominance)
    let norm_raw = fs.read_file(&paths[3], 4 * 1024 * 1024).unwrap();
    let norm_img = decode_image(&norm_raw).unwrap();
    let mean_b: u64 = norm_img.pixels.iter().map(|&p| unpack_rgba(p).2 as u64).sum::<u64>() / (norm_img.pixels.len() as u64);
    assert!(mean_b > 200, "expected tangent-space normal map +Z blue dominance, got {mean_b}");
}

#[test]
fn export_wavefront_obj_and_mtl_for_all_meshes() {
    for &mesh in &MeshKind::ALL {
        let (obj, mtl) = build_obj_and_mtl(mesh, "mat");
        assert!(obj.contains("mtllib mat.mtl\n"), "OBJ missing mtllib for {:?}", mesh);
        assert!(obj.contains("usemtl mat_pbr\n"), "OBJ missing usemtl for {:?}", mesh);
        assert!(obj.lines().filter(|l| l.starts_with("v ")).count() >= 24, "OBJ missing vertices");
        assert!(obj.lines().filter(|l| l.starts_with("vt ")).count() >= 4, "OBJ missing UVs");
        assert!(obj.lines().filter(|l| l.starts_with("vn ")).count() >= 6, "OBJ missing normals");
        assert!(obj.lines().filter(|l| l.starts_with("f ")).count() >= 12, "OBJ missing faces");

        assert!(mtl.contains("newmtl mat_pbr\n"));
        assert!(mtl.contains("map_Kd mat_albedo.png\n"));
        assert!(mtl.contains("map_Pr mat_roughness.png\n"));
        assert!(mtl.contains("map_Pm mat_metallic.png\n"));
        assert!(mtl.contains("norm mat_normal.png\n"));
        assert!(mtl.contains("map_Bump -bm 1.0 mat_normal.png\n"));
    }

    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    state.set_mesh(MeshKind::Torus);
    state.set_export_prefix("mat");
    let (obj_p, mtl_p) = state.export_obj_mtl(&mut fs).expect("export_obj_mtl");
    assert_eq!(obj_p, "/home/mat.obj");
    assert_eq!(mtl_p, "/home/mat.mtl");
    assert!(fs.read_file(&obj_p, 1024 * 1024).unwrap().len() > 1000);
    assert!(fs.read_file(&mtl_p, 1024 * 1024).unwrap().len() > 150);
}

#[test]
fn semantic_tree_exposes_36_plus_controls_and_full_agentic_workflow() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);
    let interactive_count = tree.nodes().iter().filter(|n| (n.states & ST_INTERACTIVE) != 0).count();
    assert!(
        interactive_count >= 36,
        "expected >= 36 interactive semantic controls, got {interactive_count}"
    );
    assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
    assert_eq!(tree.find(NID_VIEWPORT_3D).unwrap().role, Role::Canvas);
    assert_eq!(tree.find(NID_CANVAS_2D).unwrap().role, Role::Canvas);
    assert_eq!(tree.find(NID_BRUSH_SLIDER).unwrap().role, Role::Slider);
    assert_eq!(tree.find(NID_VAL_SLIDER).unwrap().role, Role::Slider);
    assert_eq!(tree.find(NID_MATERIALS_LIST).unwrap().role, Role::List);
    assert_eq!(tree.find(NID_MATERIAL_BASE).unwrap().parent_id, NID_MATERIALS_LIST);
    assert_eq!(tree.find(NID_EXPORT_PREFIX).unwrap().role, Role::Textbox);
    assert_ne!(tree.find(NID_WRAP_MODE).unwrap().states & ST_CHECKED, 0);

    // Switch mesh to Torus via semantic ID
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_MESH_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.mesh, MeshKind::Torus);

    // Select Material Preset (Neon Emission Strip = index 4) & increase brush size
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_MATERIAL_BASE + 4, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.material, MaterialPreset::NeonEmission);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_BRUSH_PLUS, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.brush_size, 14);

    // Paint across UV seam via NID_CANVAS_2D SetValue
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS_2D, SemanticAction::SetValue("stroke 250,128,262,128")),
        SemanticOutcome::Ok
    );
    assert!(state.maps.emission[PbrMaps::idx(0, 128)] > 200);

    // Toggle Wrap mode, run Smart Generators, orbit 3D viewport, switch channel
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_WRAP_MODE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert!(!state.wrap_mode);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_GEN_EDGE_WEAR, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_GEN_GRIME, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_GEN_PANEL_GRID, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_GEN_BAKE_NORMAL, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_ORB_RIGHT, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT_3D, SemanticAction::SetValue("light 120,45")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.cam.light_azim_deg, 120);

    // Undo / Redo via semantic controls
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

    // Switch to Height/Normal channel and check selected state in refreshed tree
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_CHANNEL_BASE + 4, SemanticAction::Select), SemanticOutcome::Ok);
    let tree2 = build_semantic_tree(&state, &l);
    tree2.assert_valid_v3(WIN_W, WIN_H);
    assert_ne!(tree2.find(NID_CHANNEL_BASE + 4).unwrap().states & ST_SELECTED, 0);

    // Set export prefix and export full 6-file pack (4 PBR PNGs + OBJ + MTL)
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXPORT_PREFIX, SemanticAction::SetValue("agent_mat")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PBR, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_OBJ, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_ALL, SemanticAction::Invoke), SemanticOutcome::Ok);
    for expected in [
        "/home/agent_mat_albedo.png",
        "/home/agent_mat_roughness.png",
        "/home/agent_mat_metallic.png",
        "/home/agent_mat_normal.png",
        "/home/agent_mat.obj",
        "/home/agent_mat.mtl",
    ] {
        assert!(fs.read_file(expected, 4 * 1024 * 1024).is_ok(), "missing {expected}");
    }
}

#[test]
fn write_verified_interop_artifacts_to_tmp() {
    let mut state = AppState::new();
    // Apply a Gold Foil seamless stroke + a Rivet Stamp + Neon Strip so the exported maps showcase every feature
    state.set_material(MaterialPreset::GoldFoil);
    state.paint_stroke(248, 36, 268, 36);
    state.set_material(MaterialPreset::NeonEmission);
    state.brush_size = 6;
    state.paint_stroke(40, 200, 110, 200);
    state.maps.stamp_rivet(180, 180, 9, true);
    state.maps.bake_normal_map();

    let dir = Path::new("/tmp/fmos_interop_v05/texturestudio");
    fs::create_dir_all(dir).expect("create /tmp/fmos_interop_v05/texturestudio");

    let albedo_png = encode_png(&state.maps.albedo_image());
    let rough_png = encode_png(&state.maps.roughness_image());
    let metal_png = encode_png(&state.maps.metallic_image());
    let normal_png = encode_png(&state.maps.normal_image());
    let (obj_txt, mtl_txt) = build_obj_and_mtl(MeshKind::Sphere, "mat");

    fs::write(dir.join("mat_albedo.png"), &albedo_png).expect("write mat_albedo.png");
    fs::write(dir.join("mat_roughness.png"), &rough_png).expect("write mat_roughness.png");
    fs::write(dir.join("mat_metallic.png"), &metal_png).expect("write mat_metallic.png");
    fs::write(dir.join("mat_normal.png"), &normal_png).expect("write mat_normal.png");
    fs::write(dir.join("mat.obj"), obj_txt.as_bytes()).expect("write mat.obj");
    fs::write(dir.join("mat.mtl"), mtl_txt.as_bytes()).expect("write mat.mtl");

    for fname in ["mat_albedo.png", "mat_roughness.png", "mat_metallic.png", "mat_normal.png"] {
        let raw = fs::read(dir.join(fname)).expect("read back png");
        let dec = decode_image(&raw).expect("decode_image roundtrip");
        assert_eq!((dec.width, dec.height), (256, 256));
    }
    assert!(fs::read_to_string(dir.join("mat.obj")).unwrap().contains("mtllib mat.mtl"));
    assert!(fs::read_to_string(dir.join("mat.mtl")).unwrap().contains("map_Kd mat_albedo.png"));
}

#[test]
fn pure_integer_q12_mesh_lut_cache_all_4_meshes_fast_and_non_blank() {
    use std::time::Instant;

    use crate::math::{asin_turns_q12, atan2_turns_q12, cos_q12, deg_to_turns_q12, sin_q12, Q12};
    use crate::mesh3d::{render_pbr_preview_cached, LightRig, MeshLutCache, PREVIEW_RES};

    // 1. Verify Q12 trig & inverse-trig helpers stay tight vs f64 reference
    for deg in (0..360).step_by(15) {
        let ph = deg_to_turns_q12(deg);
        let rad = (deg as f64) * core::f64::consts::PI / 180.0;
        let s_err = (sin_q12(ph) as f64 / Q12 as f64 - rad.sin()).abs();
        let c_err = (cos_q12(ph) as f64 / Q12 as f64 - rad.cos()).abs();
        assert!(s_err < 0.005, "sin_q12 err {s_err} at {deg} deg");
        assert!(c_err < 0.005, "cos_q12 err {c_err} at {deg} deg");
    }
    for &(y, x) in &[(4096i32, 4096i32), (4096, -4096), (-4096, 4096), (-4096, -4096), (1200, 3900)] {
        let got = (atan2_turns_q12(y, x) as f64 / Q12 as f64) * core::f64::consts::TAU;
        let exp = (y as f64).atan2(x as f64);
        assert!((got - exp).abs() < 0.02, "atan2_turns_q12 mismatch for ({y},{x}): got {got} exp {exp}");
    }
    for &s in &[-4096i32, -2048, 0, 2048, 4096] {
        let got = (asin_turns_q12(s) as f64 / Q12 as f64) * core::f64::consts::TAU;
        let exp = (s as f64 / Q12 as f64).asin();
        assert!((got - exp).abs() < 0.02, "asin_turns_q12 mismatch for {s}: got {got} exp {exp}");
    }

    // 2. Verify all 4 meshes build LUTs, cache properly, and shade cleanly & quickly
    let maps = PbrMaps::new_scifi_alloy_starter();
    let cam = Camera3D::default();
    let mut cache = MeshLutCache::new(PREVIEW_RES);

    let t0 = Instant::now();
    let mut cold_renders = Vec::new();
    for &mesh in &MeshKind::ALL {
        assert!(cache.get_cached(mesh, cam.yaw_deg, cam.pitch_deg).is_none());
        let img = render_pbr_preview_cached(&maps, mesh, cam, &mut cache);
        assert_eq!((img.width as usize, img.height as usize), (PREVIEW_RES, PREVIEW_RES));

        let lut = cache.get_cached(mesh, cam.yaw_deg, cam.pitch_deg).expect("LUT must now be cached");
        let hits = lut.pixels.iter().filter(|p| p.hit != 0).count();
        assert!(
            hits > (PREVIEW_RES * PREVIEW_RES) / 8,
            "mesh {:?} hit coverage too low ({hits}/{})",
            mesh,
            PREVIEW_RES * PREVIEW_RES
        );

        let mut min_luma = 255u32;
        let mut max_luma = 0u32;
        let mut non_bg_pixels = 0usize;
        for (px, mp) in img.pixels.iter().zip(lut.pixels.iter()) {
            let (r, g, b, a) = unpack_rgba(*px);
            assert_eq!(a, 255);
            let luma = (r as u32 * 3 + g as u32 * 6 + b as u32) / 10;
            min_luma = min_luma.min(luma);
            max_luma = max_luma.max(luma);
            if mp.hit != 0 && luma > 25 {
                non_bg_pixels += 1;
            }
        }
        assert!(
            max_luma - min_luma > 90 && non_bg_pixels > hits / 2,
            "mesh {:?} lacks non-blank PBR shading (min={min_luma}, max={max_luma}, lit={non_bg_pixels}/{hits})",
            mesh
        );
        cold_renders.push((mesh, img));
    }
    let cold_elapsed = t0.elapsed();
    assert!(
        cold_elapsed.as_millis() < 500,
        "cold build + shade of all 4 meshes took too long on host: {:?}",
        cold_elapsed
    );

    // 3. Cached re-renders across all 4 meshes & light rigs must match deterministically & reuse LUTs
    let t1 = Instant::now();
    for &(mesh, ref expected) in &cold_renders {
        assert!(cache.get_cached(mesh, cam.yaw_deg, cam.pitch_deg).is_some());
        let again = render_pbr_preview_cached(&maps, mesh, cam, &mut cache);
        assert_eq!(again.pixels, expected.pixels, "cached render mismatch for {:?}", mesh);

        let mut warm_cam = cam;
        warm_cam.rig = LightRig::WarmKey;
        let warm = render_pbr_preview_cached(&maps, mesh, warm_cam, &mut cache);
        assert_ne!(warm.pixels, expected.pixels, "rig change must affect shaded pixels for {:?}", mesh);
    }
    let cached_elapsed = t1.elapsed();
    assert!(
        cached_elapsed.as_millis() < 250,
        "cached re-render of 8 frames took too long on host: {:?}",
        cached_elapsed
    );

    // 4. All 4 meshes remain visually distinct
    for i in 0..cold_renders.len() {
        for j in (i + 1)..cold_renders.len() {
            assert_ne!(
                cold_renders[i].1.pixels, cold_renders[j].1.pixels,
                "meshes {:?} and {:?} must render distinctly",
                cold_renders[i].0, cold_renders[j].0
            );
        }
    }
}

#[test]
fn semantic_v3_commands_fallback_sliders_scroll_logger_and_schema() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    assert!(!state.sem_log.is_empty(), "startup app.start must be logged");

    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);

    // Exercise NID_APP_CTL command catalog
    for cmd in [
        "mesh cube",
        "mesh next",
        "channel rough",
        "material gold",
        "material 4",
        "brush.size +4",
        "brush.size max",
        "brush.size =10",
        "brush.hard on",
        "channel.value =180",
        "color #33CCFF",
        "color 2",
        "wrap off",
        "wrap on",
        "tile on",
        "grid on",
        "checker on",
        "gen.wear",
        "gen.grime",
        "gen.panels",
        "gen.bake",
        "normal.strength 3",
        "normal.strength next",
        "stroke 10,10,40,40",
        "stamp 128,128",
        "fill",
        "height.invert",
        "height.smooth",
        "albedo.sharpen",
        "uv.shift",
        "orbit 45,20",
        "orbit turntable",
        "light 135,30",
        "light rig",
        "cam.reset",
        "undo",
        "redo",
        "preset.blank",
        "preset.starter",
        "export.prefix cmd_tex",
        "export.pbr",
        "export.obj",
        "export.all",
        "help",
        "schema",
        "status",
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
            SemanticOutcome::Ok,
            "command {:?} should succeed",
            cmd
        );
    }

    // SetValue fallback on NID_APP_CTL via dispatch_action_logged
    let snap = build_semantic_tree(&state, &l);
    let mut log = std::mem::replace(&mut state.sem_log, SemanticLogger::new("texturestudio"));
    let out = dispatch_action_logged(
        NID_APP_CTL,
        21,
        Some(SemanticAction::SetValue("mesh torus")),
        &mut log,
        3000,
        Some(&snap),
        |nid, act| handle_semantic_act(&mut state, &l, &mut fs, nid, act),
    );
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(state.mesh, MeshKind::Torus);
    assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(log.last().unwrap().target, "TextureStudio Control");

    // Sliders (Adjust + SetValue), Scroll on Canvas, Focus
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_BRUSH_SLIDER, SemanticAction::Adjust("+6")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VAL_SLIDER, SemanticAction::Adjust("min")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.channel_value, 0);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VAL_SLIDER, SemanticAction::SetValue("220")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.channel_value, 220);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_NORM_STRENGTH, SemanticAction::Adjust("=2")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.maps.normal_strength, 2);

    let yaw0 = state.cam.yaw_deg;
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_VIEWPORT_3D, SemanticAction::Scroll("right")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.cam.yaw_deg, (yaw0 + 15).rem_euclid(360));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS_2D, SemanticAction::Scroll("up")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXPORT_PREFIX, SemanticAction::Focus),
        SemanticOutcome::Ok
    );
    assert_eq!(state.focus, FocusArea::PrefixBox);

    // Malformed commands return Unsupported cleanly
    for bad in ["", "bogus_verb", "mesh pyramid", "channel alpha", "material 99", "brush.size nope", "color 99"] {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {:?}",
            bad
        );
    }

    // Bounded & redacted logger invariant
    assert_logger_bounded_and_redacted(&mut log);

    // Schema JSON valid, bounded <= 8 KiB, and synced with checked-in semantic.schema.json
    let fresh = AppState::new();
    let json = schema_json(&fresh, &l);
    assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeded 8 KiB: {}", json.len());
    assert!(json.contains("\"app_id\":\"texturestudio\""));
    for cmd in COMMANDS {
        assert!(
            json.contains(&format!("\"verb\":\"{}\"", cmd.verb)),
            "schema missing verb {}",
            cmd.verb
        );
    }
    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(disk, json, "checked-in semantic.schema.json must match schema_json()");
}
