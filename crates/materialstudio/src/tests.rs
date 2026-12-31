//! Comprehensive host unit & interop test suite for MaterialStudio Pro.

use std::fs;
use std::path::Path;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_CHECKED,
    ST_INTERACTIVE, ST_SELECTED,
};
use studio_io::{decode_image, encode_png, FsBackend, MemoryFs, RgbaImage};

use crate::engine::{layout, AppState, WIN_H, WIN_W};
use crate::graph::{MaterialGraph, NodeKind, NodeParams, ParamField, PresetKind};
use crate::math::{asinf, atan2f, cosf, powf, sinf, sqrtf, PI};
use crate::mgraph::{parse_mgraph_json, serialize_mgraph_json};
use crate::pbr::{build_2d_preview, render_pbr_sphere};
use crate::proc_eval::{
    evaluate_graph, gen_brick_wall, gen_checker_tiles, gen_gradient, gen_marble_veins,
    gen_perlin_fbm, gen_voronoi, gen_wood_grain, sobel_height_to_normal, PbrChannel,
};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_FLT_BASE,
    NID_ADD_GEN_BASE, NID_APP_CTL, NID_CHANNEL_BASE, NID_DEL_NODE, NID_EXPORT_PBR, NID_FILENAME,
    NID_GRAPH, NID_GRAPH_NODE_BASE, NID_LIGHT_SLIDER, NID_LOAD_MGRAPH, NID_MAP2D_PREVIEW,
    NID_PARAM_INC_BASE, NID_PARAM_SLIDER_BASE, NID_PRESET_BASE, NID_REDO, NID_SAVE_MGRAPH,
    NID_SPHERE_PREVIEW, NID_TILE_2X2, NID_TOGGLE_RES, NID_UNDO,
};

#[test]
fn pure_rust_no_std_math_accuracy() {
    assert!((sqrtf(9.0) - 3.0).abs() < 1e-5);
    assert!((sqrtf(2.0) - 1.414_213_5).abs() < 1e-5);
    assert_eq!(sqrtf(-1.0), 0.0);

    for deg in (-360..=360).step_by(15) {
        let rad = (deg as f32) * (PI / 180.0);
        assert!((sinf(rad) - rad.sin()).abs() < 1e-4, "sinf mismatch at {deg}");
        assert!((cosf(rad) - rad.cos()).abs() < 1e-4, "cosf mismatch at {deg}");
    }
    assert!((atan2f(1.0, 1.0) - PI / 4.0).abs() < 2e-3);
    assert!((asinf(0.5) - PI / 6.0).abs() < 2e-3);
    assert!((powf(2.0, 3.0) - 8.0).abs() < 0.05);
}

#[test]
fn seamless_tileable_generators_continuity_and_variance() {
    let sz = 64usize;
    let generators: [(&str, Vec<f32>, bool); 7] = [
        ("PerlinFbm", gen_perlin_fbm(sz, &NodeParams::default_for(NodeKind::PerlinFbm)), true),
        ("Voronoi", gen_voronoi(sz, &NodeParams::default_for(NodeKind::Voronoi)), true),
        ("BrickWall", gen_brick_wall(sz, &NodeParams::default_for(NodeKind::BrickWall)), false),
        ("CheckerTiles", gen_checker_tiles(sz, &NodeParams::default_for(NodeKind::CheckerTiles)), false),
        ("WoodGrain", gen_wood_grain(sz, &NodeParams::default_for(NodeKind::WoodGrain)), true),
        ("MarbleVeins", gen_marble_veins(sz, &NodeParams::default_for(NodeKind::MarbleVeins)), true),
        ("Gradient", gen_gradient(sz, &NodeParams::default_for(NodeKind::Gradient)), true),
    ];

    for (name, buf, is_continuous) in generators {
        assert_eq!(buf.len(), sz * sz);
        let min_v = buf.iter().copied().fold(f32::INFINITY, f32::min);
        let max_v = buf.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_v - min_v > 0.25,
            "generator {name} lacks contrast (min={min_v}, max={max_v})"
        );
        for &v in &buf {
            assert!((0.0..=1.0).contains(&v), "generator {name} out of [0,1]: {v}");
        }

        // Verify seamless wrap continuity:
        // 1. Seam jump (0 <-> sz-1) must never exceed max interior column/row step (no artificial cliff).
        // 2. For continuous generators, seam jump must also match the adjacent 1-pixel steps.
        let mut h_seam = 0.0f32;
        let mut h_adj = 0.0f32;
        let mut v_seam = 0.0f32;
        let mut v_adj = 0.0f32;
        for i in 0..sz {
            h_seam += (buf[i * sz] - buf[i * sz + (sz - 1)]).abs();
            h_adj += 0.5
                * ((buf[i * sz + 1] - buf[i * sz]).abs()
                    + (buf[i * sz + (sz - 1)] - buf[i * sz + (sz - 2)]).abs());
            v_seam += (buf[i] - buf[(sz - 1) * sz + i]).abs();
            v_adj += 0.5
                * ((buf[sz + i] - buf[i]).abs()
                    + (buf[(sz - 1) * sz + i] - buf[(sz - 2) * sz + i]).abs());
        }
        h_seam /= sz as f32;
        h_adj /= sz as f32;
        v_seam /= sz as f32;
        v_adj /= sz as f32;

        let mut h_max_inner = 0.0f32;
        let mut v_max_inner = 0.0f32;
        for k in 1..sz {
            let mut hs = 0.0f32;
            let mut vs = 0.0f32;
            for i in 0..sz {
                hs += (buf[i * sz + k] - buf[i * sz + k - 1]).abs();
                vs += (buf[k * sz + i] - buf[(k - 1) * sz + i]).abs();
            }
            h_max_inner = h_max_inner.max(hs / sz as f32);
            v_max_inner = v_max_inner.max(vs / sz as f32);
        }

        assert!(
            h_seam <= h_max_inner * 1.15 + 0.02,
            "generator {name} horizontal seam exceeds max interior step: seam={h_seam:.4}, max_inner={h_max_inner:.4}"
        );
        assert!(
            v_seam <= v_max_inner * 1.15 + 0.02,
            "generator {name} vertical seam exceeds max interior step: seam={v_seam:.4}, max_inner={v_max_inner:.4}"
        );
        if is_continuous {
            assert!(
                h_seam <= h_adj * 1.6 + 0.03,
                "continuous generator {name} horizontal seam mismatch: seam={h_seam:.4}, adj={h_adj:.4}"
            );
            assert!(
                v_seam <= v_adj * 1.6 + 0.03,
                "continuous generator {name} vertical seam mismatch: seam={v_seam:.4}, adj={v_adj:.4}"
            );
        }
    }
}

#[test]
fn height_to_normal_sobel_baking_flat_and_sloped() {
    let sz = 32usize;
    // 1. Flat height field => exact unit normal (0, 0, 1) everywhere
    let flat = vec![0.5f32; sz * sz];
    let n_flat = sobel_height_to_normal(&flat, sz, 6.0);
    for n in &n_flat {
        assert!(n[0].abs() < 1e-5 && n[1].abs() < 1e-5 && (n[2] - 1.0).abs() < 1e-5);
    }

    // 2. Smooth periodic cosine hill => non-zero horizontal slope normals, unit-length, +Z hemisphere
    let mut hill = vec![0.0f32; sz * sz];
    for y in 0..sz {
        for x in 0..sz {
            let u = (x as f32) / (sz as f32);
            hill[y * sz + x] = 0.5 + 0.5 * sinf(u * 2.0 * PI);
        }
    }
    let n_hill = sobel_height_to_normal(&hill, sz, 8.0);
    let mut max_nx = 0.0f32;
    for n in &n_hill {
        let len = sqrtf(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
        assert!((len - 1.0).abs() < 1e-3, "normal not unit length: {len}");
        assert!(n[2] > 0.0, "tangent normal Z must remain positive");
        max_nx = max_nx.max(n[0].abs());
    }
    assert!(max_nx > 0.4, "expected strong Sobel X slope, got {max_nx}");
    // Verify positive slope at x=0 yields negative nx
    assert!(n_hill[0][0] < -0.2);
}

#[test]
fn dag_evaluation_cycle_rejection_and_undo_redo() {
    let mut state = AppState::new();
    let initial_nodes = state.graph.nodes.len();
    let out_id = state.graph.output_node_id().expect("missing PBR Output");

    // Adding a generator and wiring it updates the graph cleanly
    let vor_id = state.add_node(NodeKind::Voronoi).expect("add voronoi");
    let blur_id = state.add_node(NodeKind::BoxBlur).expect("add blur");
    assert_eq!(state.graph.nodes.len(), initial_nodes + 2);
    assert!(state.connect_pins(vor_id, blur_id, 0));
    assert!(state.connect_pins(blur_id, out_id, 4)); // Height pin

    // Cycle attempt (blur -> voronoi is invalid because voronoi has no inputs,
    // so add a second filter to test real cycle rejection!)
    let inv_id = state.add_node(NodeKind::Invert).expect("add invert");
    assert!(state.connect_pins(blur_id, inv_id, 0));
    assert!(
        !state.connect_pins(inv_id, blur_id, 0),
        "cycle inv -> blur must be rejected"
    );

    // 16-level Undo/Redo restores node count and maps cleanly
    let after_add_count = state.graph.nodes.len();
    assert!(state.undo()); // undo connect blur->inv
    assert!(state.undo()); // undo add invert
    assert_eq!(state.graph.nodes.len(), after_add_count - 1);
    assert!(state.redo()); // redo add invert
    assert_eq!(state.graph.nodes.len(), after_add_count);

    // Deleting PBR Output sink is prevented
    state.select_node(out_id);
    assert!(!state.delete_selected_node());
}

#[test]
fn all_six_presets_evaluate_distinct_pbr_maps_and_3d_sphere() {
    let mut albedo_sigs = Vec::new();
    let mut mean_metallics = Vec::new();

    for preset in PresetKind::ALL {
        let g = MaterialGraph::from_preset(preset);
        let maps = evaluate_graph(&g);
        assert_eq!(maps.size, 128);
        assert_eq!(maps.albedo.width, 128);
        assert_eq!(maps.normal.height, 128);

        // Verify non-flat normal map (B channel predominant > 128, X/Y variation present)
        let mut r_min = 255u8;
        let mut r_max = 0u8;
        let mut b_sum = 0u64;
        for &px in &maps.normal.pixels {
            let (r, _g, b, a) = RgbaImage::unpack(px);
            assert_eq!(a, 255);
            r_min = r_min.min(r);
            r_max = r_max.max(r);
            b_sum += b as u64;
        }
        assert!(
            r_max - r_min >= 12,
            "preset {:?} normal map too flat ({r_min}..{r_max})",
            preset
        );
        assert!(b_sum / (maps.normal.pixels.len() as u64) > 180);

        // Compute average metallic & albedo signature
        let met_mean: u64 = maps
            .metallic
            .pixels
            .iter()
            .map(|&px| RgbaImage::unpack(px).0 as u64)
            .sum::<u64>()
            / (maps.metallic.pixels.len() as u64);
        mean_metallics.push((preset, met_mean));

        let alb_sig: u64 = maps
            .albedo
            .pixels
            .iter()
            .enumerate()
            .fold(0u64, |acc, (i, &px)| acc.wrapping_add((px as u64).wrapping_mul((i as u64) + 1)));
        assert!(!albedo_sigs.contains(&alb_sig), "duplicate preset albedo output");
        albedo_sigs.push(alb_sig);

        // Render 3D PBR Sphere and 2x2 tiled 2D preview cleanly
        let sphere = render_pbr_sphere(&maps, 96, 35);
        assert_eq!((sphere.width, sphere.height), (96, 96));
        assert_ne!(sphere.get(48, 48), sphere.get(0, 0));

        let tiled = build_2d_preview(&maps, PbrChannel::Albedo, true, 128);
        assert_eq!(tiled.get(10, 10), tiled.get(74, 74)); // exact 2x2 repeat!
    }

    // Verify Brushed Steel & Sci-Fi Armor are strongly metallic while Brick/Wood/Marble are dielectric
    let steel_m = mean_metallics.iter().find(|x| x.0 == PresetKind::BrushedSteel).unwrap().1;
    let brick_m = mean_metallics.iter().find(|x| x.0 == PresetKind::RedBrickWall).unwrap().1;
    let armor_m = mean_metallics.iter().find(|x| x.0 == PresetKind::SciFiVoronoiArmor).unwrap().1;
    assert!(steel_m > 200, "Brushed Steel should be metallic, got {steel_m}");
    assert!(armor_m > 180, "Sci-Fi Armor should be metallic, got {armor_m}");
    assert!(brick_m < 10, "Red Brick Wall should be dielectric, got {brick_m}");
}

#[test]
fn mgraph_json_roundtrip_preserves_graph_and_maps_bit_identically() {
    for preset in [PresetKind::RedBrickWall, PresetKind::CarraraMarble, PresetKind::SciFiVoronoiArmor] {
        let mut orig = MaterialGraph::from_preset(preset);
        orig.map_size = 128;
        orig.nodes[0].params.step(ParamField::Seed, 13);
        orig.move_node(orig.nodes[0].id, 22, 44);

        let json = serialize_mgraph_json(&orig);
        assert!(json.contains("\"format\": \"materialstudio-graph\""));
        let decoded = parse_mgraph_json(&json).expect("parse_mgraph_json failed");

        assert_eq!(decoded, orig);
        let m1 = evaluate_graph(&orig);
        let m2 = evaluate_graph(&decoded);
        assert_eq!(m1.albedo, m2.albedo);
        assert_eq!(m1.roughness, m2.roughness);
        assert_eq!(m1.metallic, m2.metallic);
        assert_eq!(m1.normal, m2.normal);
    }

    // Reject invalid JSON gracefully
    assert!(parse_mgraph_json("{\"format\":\"other\"}").is_err());
    assert!(parse_mgraph_json("{broken").is_err());
}

#[test]
fn four_map_pbr_png_pack_and_mgraph_io_via_memory_fs() {
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    state.set_filename("custom_brick");

    let mpath = state.save_mgraph(&mut fs).expect("save_mgraph");
    assert_eq!(mpath, "/home/custom_brick.mgraph.json");

    let paths = state.export_pbr_png_pack(&mut fs).expect("export_pbr_png_pack");
    assert_eq!(
        paths,
        vec![
            "/home/custom_brick_albedo.png",
            "/home/custom_brick_roughness.png",
            "/home/custom_brick_metallic.png",
            "/home/custom_brick_normal.png",
        ]
    );

    // Decode every PNG back with studio_io::decode_image and verify bit-exact equality
    let expected = [
        (&paths[0], &state.maps.albedo),
        (&paths[1], &state.maps.roughness),
        (&paths[2], &state.maps.metallic),
        (&paths[3], &state.maps.normal),
    ];
    for (path, orig_img) in expected {
        let raw = fs.read_file(path, 2 * 1024 * 1024).expect("read png");
        assert!(raw.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
        let dec = decode_image(&raw).expect("decode_image png");
        assert_eq!(&dec, orig_img);
    }

    // Mutate to another preset, then reload saved `.mgraph.json`
    let orig_albedo = state.maps.albedo.clone();
    state.load_preset(PresetKind::BrushedSteel);
    assert_ne!(state.maps.albedo, orig_albedo);
    state.set_filename("custom_brick");
    state.load_mgraph(&fs).expect("load_mgraph");
    assert_eq!(state.maps.albedo, orig_albedo);
}

#[test]
fn semantic_tree_exposes_38_plus_interactive_controls_and_actions() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);
    let interactive_count = tree
        .nodes()
        .iter()
        .filter(|n| (n.states & ST_INTERACTIVE) != 0)
        .count();
    assert!(
        interactive_count >= 38,
        "expected >= 38 interactive semantic controls, got {interactive_count}"
    );
    assert!(tree.len() <= 120);
    assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
    assert_eq!(tree.find(NID_GRAPH).unwrap().role, Role::Canvas);
    assert_eq!(tree.find(NID_FILENAME).unwrap().role, Role::Textbox);
    assert_eq!(tree.find(NID_GRAPH_NODE_BASE).unwrap().parent_id, NID_GRAPH);

    // Switch preset via semantic ID
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PRESET_BASE + 5, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active_preset, Some(PresetKind::SciFiVoronoiArmor));

    // Add Generator & Filter nodes
    let before = state.graph.nodes.len();
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ADD_GEN_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ADD_FLT_BASE + 2, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.nodes.len(), before + 2);

    // Increment Scale parameter via semantic ID
    let prev_scale = state.graph.selected().unwrap().params.scale;
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PARAM_INC_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected().unwrap().params.scale, prev_scale + 1);

    // Delete added filter node, then Undo & Redo
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_DEL_NODE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.nodes.len(), before + 1);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_UNDO, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.nodes.len(), before + 2);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_REDO, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.nodes.len(), before + 1);

    // Switch 2D channel preview to Normal and toggle 2x2 Tile Check
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CHANNEL_BASE + 3, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(state.preview_channel, PbrChannel::Normal);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TILE_2X2, SemanticAction::Toggle),
        SemanticOutcome::Ok
    );
    assert!(state.tile_2x2);

    let tree2 = build_semantic_tree(&state, &l);
    tree2.assert_valid_v3(WIN_W, WIN_H);
    assert_ne!(tree2.find(NID_TILE_2X2).unwrap().states & ST_CHECKED, 0);
    assert_ne!(tree2.find(NID_CHANNEL_BASE + 3).unwrap().states & ST_SELECTED, 0);

    // Toggle resolution (128 -> 256 -> 128) & run structured graph command
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TOGGLE_RES, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.map_size, 256);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TOGGLE_RES, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.map_size, 128);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_GRAPH, SemanticAction::SetValue("param seed 123")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected().unwrap().params.seed, 123);

    // Set material name, save .mgraph.json, export 4-map PNG pack, and load .mgraph.json
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_FILENAME, SemanticAction::SetValue("agent_armor")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_SAVE_MGRAPH, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXPORT_PBR, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_LOAD_MGRAPH, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(fs.read_file("/home/agent_armor.mgraph.json", 512 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_armor_albedo.png", 2 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_armor_roughness.png", 2 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_armor_metallic.png", 2 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_armor_normal.png", 2 * 1024 * 1024).is_ok());
}

#[test]
fn write_and_verify_brick_interop_artifacts() {
    let graph = MaterialGraph::from_preset(PresetKind::RedBrickWall);
    let maps = evaluate_graph(&graph);
    let json = serialize_mgraph_json(&graph);

    let dir = Path::new("/tmp/fmos_interop_v05/materialstudio");
    fs::create_dir_all(dir).expect("create /tmp/fmos_interop_v05/materialstudio");

    let files = [
        ("brick_albedo.png", encode_png(&maps.albedo)),
        ("brick_roughness.png", encode_png(&maps.roughness)),
        ("brick_metallic.png", encode_png(&maps.metallic)),
        ("brick_normal.png", encode_png(&maps.normal)),
    ];
    for (fname, bytes) in &files {
        let p = dir.join(fname);
        fs::write(&p, bytes).expect("write pbr png artifact");
        let raw = fs::read(&p).expect("read back png artifact");
        let dec = decode_image(&raw).expect("decode png artifact");
        assert_eq!((dec.width, dec.height), (128, 128));
    }

    let jpath = dir.join("brick.mgraph.json");
    fs::write(&jpath, json.as_bytes()).expect("write brick.mgraph.json");
    let read_json = fs::read_to_string(&jpath).expect("read brick.mgraph.json");
    let parsed = parse_mgraph_json(&read_json).expect("parse brick.mgraph.json");
    assert_eq!(parsed, graph);
}

#[test]
fn fixed_point_math_256px_eval_and_sphere_lut_accuracy() {
    use crate::math::{
        asin_turns_q12, atan2_turns_q12, cos_q12, isqrt_u32, sin_q12, smootherstep_q12, Q12,
    };
    use crate::pbr::{render_pbr_sphere_with_lut, SphereLut, SPHERE_RENDER_SIZE};

    assert_eq!(isqrt_u32(0), 0);
    assert_eq!(isqrt_u32(16_777_216), 4096);
    assert_eq!(isqrt_u32(100_000_000), 10_000);

    // Check sin_q12 / cos_q12 across full 360 degrees
    for deg in (0..360).step_by(15) {
        let phase = (deg * Q12) / 360;
        let rad = (deg as f32) * (PI / 180.0);
        let s_err = ((sin_q12(phase) as f32) / 4096.0 - rad.sin()).abs();
        let c_err = ((cos_q12(phase) as f32) / 4096.0 - rad.cos()).abs();
        assert!(s_err < 0.005, "sin_q12 error {s_err} at {deg} deg");
        assert!(c_err < 0.005, "cos_q12 error {c_err} at {deg} deg");
    }
    assert_eq!(atan2_turns_q12(4096, 4096), 512);
    assert_eq!(atan2_turns_q12(4096, 0), 1024);
    assert!((asin_turns_q12(2048) - 341).abs() <= 4); // PI/6 ~= 4096/12 = 341.3
    assert_eq!(smootherstep_q12(0), 0);
    assert_eq!(smootherstep_q12(2048), 2048);
    assert_eq!(smootherstep_q12(4096), 4096);

    // Evaluate all 6 presets at 256x256 and render 160x160 PBR sphere with cached SphereLut
    let lut = SphereLut::new(SPHERE_RENDER_SIZE);
    for preset in PresetKind::ALL {
        let mut g = MaterialGraph::from_preset(preset);
        g.map_size = 256;
        let maps = evaluate_graph(&g);
        assert_eq!(maps.size, 256);
        assert_eq!((maps.albedo.width, maps.albedo.height), (256, 256));
        assert_eq!((maps.normal.width, maps.normal.height), (256, 256));
        let sphere = render_pbr_sphere_with_lut(&maps, &lut, 45);
        assert_eq!((sphere.width, sphere.height), (SPHERE_RENDER_SIZE, SPHERE_RENDER_SIZE));
        assert_ne!(sphere.get(80, 80), sphere.get(0, 0));
    }
}

#[test]
fn auto_layout_columns_pbr_output_pins_and_zero_hint_overlap() {
    use crate::graph::{GRAPH_H, GRAPH_W, HINT_RESERVE_H, NODE_W, OUTPUT_NODE_H};

    assert_eq!(OUTPUT_NODE_H, 108);
    let hint_top = GRAPH_H - 22;

    for preset in PresetKind::ALL {
        let mut g = MaterialGraph::from_preset(preset);

        // 1. Preset layout: ZERO nodes touch the bottom-right hint pill and PBR Output pins stay inside card
        for n in &g.nodes {
            let h = n.kind.height();
            assert!(
                n.y + h <= GRAPH_H - HINT_RESERVE_H,
                "preset {:?} node '{}' bottom {} encroaches hint zone (limit {})",
                preset,
                n.name,
                n.y + h,
                GRAPH_H - HINT_RESERVE_H
            );
            assert!(n.y + h < hint_top);
            if n.kind == NodeKind::PbrOutput {
                for pi in 0..5 {
                    let (_, py) = n.input_pin_pos(pi);
                    assert!(
                        py >= n.y + 26 && py <= n.y + OUTPUT_NODE_H - 14,
                        "PBR Output pin {pi} y={py} out of clean range [{}, {}]",
                        n.y + 26,
                        n.y + OUTPUT_NODE_H - 14
                    );
                }
            }
        }

        // 2. Auto-layout: verify intermediate filter nodes stay in col 1 (x == 130), no empty col 1,
        //    no node overlaps, and no overlap with bottom hint pill!
        g.auto_layout();

        let col1_count = g.nodes.iter().filter(|n| n.x == 130).count();
        assert!(
            col1_count >= 1,
            "preset {:?} auto_layout left column 1 empty!",
            preset
        );
        if preset == PresetKind::RedBrickWall {
            let weathered = g.find_node(3).expect("Weathered Hgt node #3");
            assert_eq!(
                weathered.x, 130,
                "Weathered Hgt must remain in column 1 (x=130), got x={}",
                weathered.x
            );
        }

        // Verify pairwise non-overlap and hint margin clearance after auto_layout
        for i in 0..g.nodes.len() {
            let a = &g.nodes[i];
            let ah = a.kind.height();
            assert!(a.x >= 6 && a.x + NODE_W <= GRAPH_W - 6);
            assert!(a.y >= 8 && a.y + ah <= GRAPH_H - HINT_RESERVE_H);
            for j in (i + 1)..g.nodes.len() {
                let b = &g.nodes[j];
                let bh = b.kind.height();
                let overlap_x = a.x < b.x + NODE_W && b.x < a.x + NODE_W;
                let overlap_y = a.y < b.y + bh && b.y < a.y + ah;
                assert!(
                    !(overlap_x && overlap_y),
                    "preset {:?} auto_layout overlap between '{}' and '{}'",
                    preset,
                    a.name,
                    b.name
                );
            }
        }

        // 3. move_node clamp must also protect the bottom hint zone
        let first_id = g.nodes[0].id;
        let first_h = g.nodes[0].kind.height();
        g.move_node(first_id, 400, 999);
        let moved = g.find_node(first_id).unwrap();
        assert!(moved.y + first_h <= GRAPH_H - HINT_RESERVE_H);
    }
}

fn assert_valid_json(s: &str) {
    struct P<'a> {
        b: &'a [u8],
        i: usize,
    }
    impl<'a> P<'a> {
        fn ws(&mut self) {
            while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
                self.i += 1;
            }
        }
        fn peek(&self) -> Option<u8> {
            self.b.get(self.i).copied()
        }
        fn val(&mut self) {
            self.ws();
            match self.peek() {
                Some(b'{') => self.obj(),
                Some(b'[') => self.arr(),
                Some(b'"') => self.str(),
                Some(b'0'..=b'9' | b'-') => self.num(),
                Some(b't') if self.b[self.i..].starts_with(b"true") => self.i += 4,
                Some(b'f') if self.b[self.i..].starts_with(b"false") => self.i += 5,
                Some(b'n') if self.b[self.i..].starts_with(b"null") => self.i += 4,
                other => panic!("unexpected JSON byte {:?} at {}", other, self.i),
            }
        }
        fn obj(&mut self) {
            self.i += 1;
            self.ws();
            if self.peek() == Some(b'}') {
                self.i += 1;
                return;
            }
            loop {
                self.ws();
                self.str();
                self.ws();
                assert_eq!(self.peek(), Some(b':'));
                self.i += 1;
                self.val();
                self.ws();
                match self.peek() {
                    Some(b',') => self.i += 1,
                    Some(b'}') => {
                        self.i += 1;
                        return;
                    }
                    other => panic!("expected ',' or '}}' at {}: {:?}", self.i, other),
                }
            }
        }
        fn arr(&mut self) {
            self.i += 1;
            self.ws();
            if self.peek() == Some(b']') {
                self.i += 1;
                return;
            }
            loop {
                self.val();
                self.ws();
                match self.peek() {
                    Some(b',') => self.i += 1,
                    Some(b']') => {
                        self.i += 1;
                        return;
                    }
                    other => panic!("expected ',' or ']' at {}: {:?}", self.i, other),
                }
            }
        }
        fn str(&mut self) {
            assert_eq!(self.peek(), Some(b'"'));
            self.i += 1;
            while self.i < self.b.len() {
                match self.b[self.i] {
                    b'"' => {
                        self.i += 1;
                        return;
                    }
                    b'\\' => {
                        self.i += 1;
                        match self.peek() {
                            Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                self.i += 1
                            }
                            Some(b'u') => self.i += 5,
                            other => panic!("bad escape {:?} at {}", other, self.i),
                        }
                    }
                    c if c < 0x20 => panic!("control char {} at {}", c, self.i),
                    _ => self.i += 1,
                }
            }
            panic!("unterminated JSON string");
        }
        fn num(&mut self) {
            if self.peek() == Some(b'-') {
                self.i += 1;
            }
            let start = self.i;
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
            assert!(self.i > start, "bad JSON number at {}", self.i);
        }
    }
    let mut p = P {
        b: s.as_bytes(),
        i: 0,
    };
    p.val();
    p.ws();
    assert_eq!(p.i, p.b.len(), "trailing bytes in JSON at {}", p.i);
}

#[test]
fn semantic_v3_commands_sliders_scroll_and_setvalue_fallback() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);
    assert_ne!(tree.find(NID_APP_CTL).unwrap().states & CAP_COMMAND, 0);
    assert_eq!(tree.find(NID_PARAM_SLIDER_BASE).unwrap().role, Role::Slider);
    assert_ne!(tree.find(NID_PARAM_SLIDER_BASE).unwrap().states & CAP_ADJUST, 0);
    assert_eq!(tree.find(NID_LIGHT_SLIDER).unwrap().role, Role::Slider);
    assert_ne!(tree.find(NID_GRAPH).unwrap().states & CAP_SCROLL, 0);
    assert_ne!(tree.find(NID_SPHERE_PREVIEW).unwrap().states & CAP_ADJUST, 0);

    // Commands via NID_APP_CTL Command & SetValue fallback
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("preset steel")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active_preset, Some(PresetKind::BrushedSteel));

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::SetValue("node.add voronoi")),
        SemanticOutcome::Ok
    );
    let added_id = state.graph.selected_node;
    assert_eq!(state.graph.selected().unwrap().kind, NodeKind::Voronoi);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &l,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command(&format!("node.move id={} x=40 y=60", added_id))
        ),
        SemanticOutcome::Ok
    );
    assert_eq!((state.graph.selected().unwrap().x, state.graph.selected().unwrap().y), (40, 60));

    // Param slider Adjust & SetValue + param command
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PARAM_SLIDER_BASE, SemanticAction::Adjust("=12")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected().unwrap().params.scale, 12);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PARAM_SLIDER_BASE, SemanticAction::Adjust("+3")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected().unwrap().params.scale, 15);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("param octaves 5")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected().unwrap().params.octaves, 5);

    // Mode, palette, light slider & sphere scroll/adjust
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("mode 2")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected().unwrap().params.mode, 2);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("palette 7")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_LIGHT_SLIDER, SemanticAction::Adjust("=120")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.light_yaw_deg, 120);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_SPHERE_PREVIEW, SemanticAction::Scroll("right")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.light_yaw_deg, 145);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("light reset")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.light_yaw_deg, 32);

    // Graph canvas Scroll (nudge + cycle + auto-layout) & 2D map preview Scroll/Toggle
    let x_before = state.graph.selected().unwrap().x;
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_GRAPH, SemanticAction::Scroll("right")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected().unwrap().x, x_before + 20);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_GRAPH, SemanticAction::Scroll("next")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_GRAPH, SemanticAction::Scroll("prev")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.selected_node, added_id);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_MAP2D_PREVIEW, SemanticAction::Scroll("next")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.preview_channel, PbrChannel::Roughness);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_MAP2D_PREVIEW, SemanticAction::Toggle),
        SemanticOutcome::Ok
    );
    assert!(state.tile_2x2);

    // Wire, channel, tile, res, layout, name, save, load, export, undo, redo, delete
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("wire.output")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("wire.clear")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("channel metallic")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.preview_channel, PbrChannel::Metallic);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("tile off")),
        SemanticOutcome::Ok
    );
    assert!(!state.tile_2x2);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("res 256")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.graph.map_size, 256);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("res 128")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("layout")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("name v3_test")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("save")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("export")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("load")),
        SemanticOutcome::Ok
    );
    assert!(fs.read_file("/home/v3_test.mgraph.json", 512 * 1024).is_ok());
    assert!(fs.read_file("/home/v3_test_normal.png", 2 * 1024 * 1024).is_ok());

    // help, schema, status
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("preset"));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("Schema v3"));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("v3_test"));

    // Invalid commands cleanly return Unsupported
    for bad in ["", "nope", "preset moon", "node.add plasma", "param bogus 1", "channel uv", "res 512"] {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {:?}",
            bad
        );
    }

    build_semantic_tree(&state, &l).assert_valid_v3(WIN_W, WIN_H);
}

#[test]
fn semantic_logger_bounded_and_redacted_contract() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    assert!(!state.sem_log.is_empty());
    assert_eq!(state.sem_log.entries()[0].verb, "app.start");

    let tree = build_semantic_tree(&state, &l);
    let mut logger = std::mem::replace(
        &mut state.sem_log,
        app_semantic::SemanticLogger::new("materialstudio"),
    );
    let out = dispatch_action_logged(
        NID_APP_CTL,
        19,
        Some(SemanticAction::SetValue("channel normal")),
        &mut logger,
        1000,
        Some(&tree),
        |nid, act| handle_semantic_act(&mut state, &l, &mut fs, nid, act),
    );
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(state.preview_channel, PbrChannel::Normal);
    assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(logger.last().unwrap().verb, "command");
    assert_eq!(logger.last().unwrap().target, "MaterialStudio Control");

    assert_logger_bounded_and_redacted(&mut logger);
}

#[test]
fn semantic_schema_json_valid_bounded_and_synced() {
    let state = AppState::new();
    let l = layout();
    let json = schema_json(&state, &l);
    assert!(
        json.len() <= SCHEMA_JSON_MAX,
        "schema_json exceeded 8 KiB: {} bytes",
        json.len()
    );
    assert_valid_json(&json);
    assert!(json.contains("\"app_id\":\"materialstudio\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(json.contains(&needle), "schema_json missing verb {}", cmd.verb);
    }
    let disk = include_str!("../semantic.schema.json").trim();
    assert_valid_json(disk);
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(
        disk, json,
        "semantic.schema.json on disk must match schema_json(&AppState::new(), &layout())"
    );
}
