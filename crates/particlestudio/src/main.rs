//! ParticleStudio — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 2D particle & VFX spritesheet editor.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
mod math;
mod model;
mod semantic;
mod sim;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::ParticleDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, FsBackend, MemoryFs, RgbaImage};

    use crate::engine::{
        ParticleDocument, DEFAULT_CONFIG_PATH, DEFAULT_FRAME_PATH, DEFAULT_GIF_PATH,
        DEFAULT_SHEET_PATH, FRAME_PNG_DIM, MAX_UNDO, SHEET_CELL_SIZE, SHEET_COLS, SHEET_ROWS,
    };
    use crate::layout::{
        bar_x_to_param_value, hit_ui, sim_to_stage, stage_to_sim, UiTarget, STAGE_RECT, WIN_H,
        WIN_W,
    };
    use crate::math::{cos_q10, eval_color_ramp, isqrt_u32, sin_q10};
    use crate::model::{
        from_emitter_json, to_emitter_json, BlendMode, ColorThemeId, EmitterConfig, EmitterJsonDoc,
        EmitterShape, ParamId, ParticleShape, PresetId, DEFAULT_FRAME, FRAME_COUNT,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_APP_CTL, NID_BLEND_MODE_BASE, NID_COLOR_THEME_BASE, NID_EMITTER_SHAPE_BASE,
        NID_EXPORT_GIF, NID_EXPORT_PNG, NID_EXPORT_SHEET, NID_FPS_12, NID_FPS_24, NID_FRAME_BASE,
        NID_LOAD, NID_LOOP, NID_NEXT_FRAME, NID_PARAM_DEC_BASE, NID_PARAM_INC_BASE,
        NID_PARAM_SLIDER_BASE, NID_PARTICLE_SHAPE_BASE, NID_PATH_INPUT, NID_PLAY_PAUSE,
        NID_PRESET_BASE, NID_PREV_FRAME, NID_REDO, NID_RESEED, NID_SAVE, NID_STAGE,
        NID_TIMELINE_SCROLL, NID_UNDO,
    };
    use crate::sim::{render_snapshot_rgba, simulate_frame, RenderBg};

    #[test]
    fn startup_opens_paused_at_peak_frame_12_fire_and_embers() {
        let mut doc = ParticleDocument::new();
        assert_eq!(doc.preset, PresetId::FireEmbers);
        assert_eq!(doc.current_frame, DEFAULT_FRAME);
        assert_eq!(doc.current_frame, 11, "Frame 12 of 24 is 0-based index 11");
        assert!(!doc.playing, "must open paused for <5ms startup/semantic responsiveness");
        assert_eq!(doc.fps, 24);
        assert!(doc.loop_playback);
        assert!(doc.checker_bg);
        assert!(
            doc.particle_count() >= 50,
            "Fire & Embers Frame 12 should have rich particle density, got {}",
            doc.particle_count()
        );

        // Verify bright glowing warm core pixels are rendered on stage
        let img = doc.stage_image();
        let warm_bright = img
            .pixels
            .iter()
            .filter(|&&px| {
                let (r, g, _b, _) = RgbaImage::unpack(px);
                r > 200 && g > 120
            })
            .count();
        assert!(
            warm_bright >= 600,
            "Fire & Embers Frame 12 should render a vivid glowing core, got {warm_bright} bright warm pixels"
        );
    }

    #[test]
    fn all_6_presets_render_rich_non_empty_frames() {
        for preset in PresetId::ALL {
            let cfg = EmitterConfig::preset(preset);
            // Check startup peak frame 12 (index 11) and sample frames across 0..23
            for &frame in &[0usize, 6, 11, 18, 23] {
                let snap = simulate_frame(&cfg, frame);
                assert!(
                    !snap.particles.is_empty(),
                    "preset {:?} frame {} had 0 live particles",
                    preset,
                    frame
                );
                let img = render_snapshot_rgba(&snap, &cfg, 128, 128, RenderBg::Transparent);
                let lit_pixels = img
                    .pixels
                    .iter()
                    .filter(|&&px| (px >> 24) > 16)
                    .count();
                assert!(
                    lit_pixels >= 80,
                    "preset {:?} frame {} rendered too sparse ({} lit pixels)",
                    preset,
                    frame,
                    lit_pixels
                );
            }
        }
    }

    #[test]
    fn deterministic_simulation_across_scrub_and_resimulate() {
        let cfg = EmitterConfig::preset(PresetId::MagicPortal);
        let snap_11_a = simulate_frame(&cfg, 11);
        let _snap_23 = simulate_frame(&cfg, 23);
        let _snap_0 = simulate_frame(&cfg, 0);
        let snap_11_b = simulate_frame(&cfg, 11);
        assert_eq!(snap_11_a, snap_11_b, "scrubbing back must yield bit-exact particles");

        let img_a = render_snapshot_rgba(&snap_11_a, &cfg, 128, 128, RenderBg::Checkerboard);
        let img_b = render_snapshot_rgba(&snap_11_b, &cfg, 128, 128, RenderBg::Checkerboard);
        assert_eq!(img_a.pixels, img_b.pixels, "rendered framebuffers must match bit-for-bit");

        // Different frames must evolve
        let snap_0 = simulate_frame(&cfg, 0);
        assert_ne!(snap_0.particles, snap_11_a.particles);
    }

    #[test]
    fn additive_vs_alpha_blending_and_all_particle_shapes_produce_distinct_output() {
        let mut cfg_add = EmitterConfig::preset(PresetId::FireEmbers);
        cfg_add.blend_mode = BlendMode::Additive;
        let mut cfg_alpha = cfg_add.clone();
        cfg_alpha.blend_mode = BlendMode::Alpha;

        let snap = simulate_frame(&cfg_add, 11);
        let img_add = render_snapshot_rgba(&snap, &cfg_add, 128, 128, RenderBg::SolidDark(14, 16, 26));
        let img_alpha = render_snapshot_rgba(&snap, &cfg_alpha, 128, 128, RenderBg::SolidDark(14, 16, 26));
        assert_ne!(
            img_add.pixels, img_alpha.pixels,
            "Additive and Alpha blend modes must produce visibly distinct images"
        );

        // Additive overlapping fire should achieve higher peak luminance than alpha alone
        let max_luma = |img: &RgbaImage| -> u32 {
            img.pixels
                .iter()
                .map(|&px| {
                    let (r, g, b, _) = RgbaImage::unpack(px);
                    r as u32 + g as u32 + b as u32
                })
                .max()
                .unwrap_or(0)
        };
        assert!(
            max_luma(&img_add) >= max_luma(&img_alpha),
            "Additive bloom should reach high peak energy"
        );

        // All 4 particle shapes must yield distinct rendered output
        let mut shape_hashes = BTreeSet::new();
        for shape in ParticleShape::ALL {
            let mut c = EmitterConfig::preset(PresetId::SparkBurst);
            c.particle_shape = shape;
            let s = simulate_frame(&c, 8);
            let img = render_snapshot_rgba(&s, &c, 96, 96, RenderBg::Transparent);
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for &px in &img.pixels {
                h ^= px as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            shape_hashes.insert(h);
        }
        assert_eq!(shape_hashes.len(), 4, "all 4 particle shapes must render distinctly");
    }

    #[test]
    fn emitter_parameter_mutations_origin_reseed_and_24_level_undo_redo() {
        let mut doc = ParticleDocument::new();
        let initial_cfg = doc.config.clone();

        // Test every numeric parameter nudge & bounds
        for param in ParamId::ALL {
            let before = doc.config.get_param(param);
            doc.nudge_param(param, 1);
            let after = doc.config.get_param(param);
            assert_ne!(before, after, "nudging {:?} should mutate value", param);
        }

        // Shape, blend, color theme, origin, reseed
        doc.set_emitter_shape(EmitterShape::Ring);
        assert_eq!(doc.config.emitter_shape, EmitterShape::Ring);
        doc.set_particle_shape(ParticleShape::Star);
        assert_eq!(doc.config.particle_shape, ParticleShape::Star);
        doc.set_blend_mode(BlendMode::Alpha);
        assert_eq!(doc.config.blend_mode, BlendMode::Alpha);
        doc.set_color_theme(ColorThemeId::Sakura);
        assert_eq!(doc.config.color_theme, ColorThemeId::Sakura);
        doc.set_origin(72, 96, true);
        assert_eq!((doc.config.origin_x, doc.config.origin_y), (72, 96));
        let seed_before = doc.config.seed;
        doc.reseed();
        assert_ne!(doc.config.seed, seed_before);

        // Undo/Redo stack works and caps cleanly at MAX_UNDO (24)
        assert!(doc.undo());
        assert_eq!(doc.config.seed, seed_before);
        assert!(doc.redo());
        assert_ne!(doc.config.seed, seed_before);

        // Push more than MAX_UNDO changes and confirm bounded history
        let mut doc2 = ParticleDocument::new();
        for i in 0..(MAX_UNDO + 8) {
            doc2.set_origin(20 + (i as i32 * 5), 120, true);
        }
        let mut undo_steps = 0usize;
        while doc2.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, MAX_UNDO, "undo stack must retain exact 24 levels");
        assert_ne!(initial_cfg.origin_x, 0);
    }

    #[test]
    fn exports_gif89a_spritesheet_6x4_png_frame_png_and_emitter_json_roundtrip() {
        let mut doc = ParticleDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Export Animated GIF89a (/home/vfx_preview.gif)
        let gif_bytes = doc.export_gif_to_fs(&mut fs).expect("GIF export");
        assert!(gif_bytes > 2048, "GIF89a should contain 24 rendered frames");
        let raw_gif = fs.read_file(DEFAULT_GIF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(raw_gif.starts_with(b"GIF89a"), "valid GIF89a header");
        assert_eq!(*raw_gif.last().unwrap(), 0x3B, "valid GIF trailer");
        assert!(
            raw_gif.windows(11).any(|w| w == b"NETSCAPE2.0"),
            "looping GIF must carry NETSCAPE2.0 application extension"
        );

        // 2. Export 6x4 PNG Spritesheet (/home/vfx_sheet.png)
        let sheet_len = doc.export_spritesheet_to_fs(&mut fs).expect("sheet export");
        assert!(sheet_len > 1024);
        let raw_sheet = fs.read_file(DEFAULT_SHEET_PATH, 4 * 1024 * 1024).unwrap();
        let dec_sheet = decode_image(&raw_sheet).expect("valid PNG spritesheet");
        assert_eq!(dec_sheet.width, SHEET_COLS * SHEET_CELL_SIZE);
        assert_eq!(dec_sheet.height, SHEET_ROWS * SHEET_CELL_SIZE);
        // Verify each of the 24 cells (6x4) has non-empty rendered particles
        for f in 0..FRAME_COUNT {
            let cx = (f as u32 % SHEET_COLS) * SHEET_CELL_SIZE;
            let cy = (f as u32 / SHEET_COLS) * SHEET_CELL_SIZE;
            let mut non_zero = 0usize;
            for y in 0..SHEET_CELL_SIZE {
                for x in 0..SHEET_CELL_SIZE {
                    if (dec_sheet.get(cx + x, cy + y) >> 24) > 16 {
                        non_zero += 1;
                    }
                }
            }
            assert!(
                non_zero >= 20,
                "spritesheet cell {f} at ({cx},{cy}) should contain rendered particles"
            );
        }

        // 3. Export Single Frame PNG (/home/vfx_frame.png)
        let frame_len = doc.export_frame_png_to_fs(&mut fs).expect("frame PNG export");
        assert!(frame_len > 512);
        let raw_frame = fs.read_file(DEFAULT_FRAME_PATH, 4 * 1024 * 1024).unwrap();
        let dec_frame = decode_image(&raw_frame).expect("valid single frame PNG");
        assert_eq!((dec_frame.width, dec_frame.height), (FRAME_PNG_DIM, FRAME_PNG_DIM));

        // 4. Round-trip Engine-Ready JSON Emitter Config (/home/vfx.emitter.json)
        doc.select_preset(PresetId::HealAura);
        doc.set_param_with_undo(ParamId::GravityY, -24, true);
        doc.set_origin(96, 164, true);
        doc.set_fps(12);
        doc.toggle_loop();
        let expected_cfg = doc.config.clone();

        doc.save_config_to_fs(&mut fs).expect("save emitter json");
        let saved_txt =
            String::from_utf8(fs.read_file(DEFAULT_CONFIG_PATH, 64 * 1024).unwrap()).unwrap();
        assert!(saved_txt.contains("\"particlestudio-emitter-v1\""));

        // Mutate document completely, then reload and assert exact match
        doc.select_preset(PresetId::Snowfall);
        doc.set_fps(24);
        doc.load_config_from_fs(&fs).expect("load emitter json");
        assert_eq!(doc.preset, PresetId::HealAura);
        assert_eq!(doc.fps, 12);
        assert!(!doc.loop_playback);
        assert_eq!(doc.config, expected_cfg);

        // Direct serializer/parser roundtrip check
        let jdoc = EmitterJsonDoc {
            preset: PresetId::SparkBurst,
            fps: 24,
            loop_playback: true,
            config: EmitterConfig::preset(PresetId::SparkBurst),
        };
        let back = from_emitter_json(&to_emitter_json(&jdoc)).unwrap();
        assert_eq!(back, jdoc);
    }

    #[test]
    fn semantic_tree_invariants_and_semantic_act_mutations() {
        let mut doc = ParticleDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree.len() <= app_semantic::MAX_NODES, "node count {} exceeds MAX_NODES", tree.len());
        let interactive_cnt = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (80..=115).contains(&interactive_cnt),
            "interactive control count {interactive_cnt} must be in 80..=115"
        );
        assert_eq!(tree.find(NID_STAGE).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_PARAM_SLIDER_BASE).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_TIMELINE_SCROLL).unwrap().role, Role::ScrollArea);

        // Verify semantic actions mutate visible state and return SemanticOutcome::Ok
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetId::MagicPortal);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EMITTER_SHAPE_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config.emitter_shape, EmitterShape::Line);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PARTICLE_SHAPE_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config.particle_shape, ParticleShape::PixelSquare);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BLEND_MODE_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config.blend_mode, BlendMode::Alpha);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COLOR_THEME_BASE + 5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config.color_theme, ColorThemeId::Sakura);

        let grav_before = doc.config.gravity_y;
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_INC_BASE + ParamId::GravityY as u32,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.config.gravity_y > grav_before);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_DEC_BASE + ParamId::GravityY as u32,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config.gravity_y, grav_before);

        // Frame scrubber, transport, FPS, Loop, Reseed
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FRAME_BASE + 5, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEXT_FRAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 6);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREV_FRAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FPS_12, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.fps, 12);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FPS_24, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.fps, 24);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOOP, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.loop_playback);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.playing);

        let old_seed = doc.config.seed;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESEED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_ne!(doc.config.seed, old_seed);

        // Stage SetValue + Path Input + Save/Load + Export + Undo/Redo
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_STAGE,
                SemanticAction::SetValue("origin 90 140")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.config.origin_x, doc.config.origin_y), (90, 140));

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/custom.emitter.json")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config_path, "/home/custom.emitter.json");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GIF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SHEET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke),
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

        // Tree remains completely valid after heavy mutation
        let tree2 = build_semantic_tree(&doc);
        tree2.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(tree.fingerprint(), tree2.fingerprint());
    }

    #[test]
    fn semantic_v3_commands_setvalue_fallback_sliders_scroll_and_logger() {
        let mut doc = ParticleDocument::new();
        let mut fs = MemoryFs::new();
        assert_eq!(doc.sem_log.last().unwrap().verb, "app.start");

        // NID_APP_CTL Command + SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("preset portal")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetId::MagicPortal);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("preset fire")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetId::FireEmbers);

        // Role::Slider Adjust + SetValue on emitter parameters
        let speed_before = doc.config.speed;
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_SLIDER_BASE + ParamId::Speed as u32,
                SemanticAction::Adjust("+16")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config.speed, speed_before + 16);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_SLIDER_BASE + ParamId::Speed as u32,
                SemanticAction::SetValue("=80")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.config.speed, 80);

        // Scroll & Adjust on Timeline ScrollArea + Stage Canvas
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_SCROLL, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 4);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Scroll("next")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Command("bg dark")),
            SemanticOutcome::Ok
        );
        assert!(!doc.checker_bg);

        // Exercise full command surface
        for cmd in [
            "preset sparks",
            "emitter ring",
            "shape star",
            "blend alpha",
            "theme sakura",
            "param gravity -12",
            "param drag max",
            "origin x=64 y=180",
            "bg checker",
            "play",
            "pause",
            "toggle_play",
            "pause",
            "frame 15",
            "frame prev",
            "fps 12",
            "fps 24",
            "loop off",
            "loop on",
            "reseed 123456",
            "undo",
            "redo",
            "path /home/v3_vfx.emitter.json",
            "save",
            "load",
            "export gif",
            "export sheet",
            "export png",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }
        assert!(fs.read_file(DEFAULT_GIF_PATH, 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_SHEET_PATH, 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_FRAME_PATH, 4 * 1024 * 1024).is_ok());

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown", "preset 99", "fps 60", "export mp4", "param bogus +1", "origin x=10"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        // dispatch_action_logged SetValue fallback + bounded & redacted logger check
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let mut dispatch_log = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("particlestudio"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            15,
            Some(SemanticAction::SetValue("frame 12")),
            &mut dispatch_log,
            3000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.current_frame, 11);
        let dom_log = core::mem::replace(&mut doc.sem_log, dispatch_log);
        merge_semantic_log(&mut doc.sem_log, &dom_log);
        assert!(doc.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = ParticleDocument::new();
        let js = schema_json(&doc);
        assert!(
            js.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            js.len()
        );
        assert!(js.contains("\"app_id\":\"particlestudio\""));
        assert!(js.contains("\"role\":\"canvas\""));
        assert!(js.contains("\"role\":\"slider\""));
        assert!(js.contains("\"role\":\"scrollarea\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                js.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, js,
            "checked-in semantic.schema.json must match schema_json(&ParticleDocument::new())"
        );
    }

    #[test]
    fn fixed_point_math_and_layout_hit_testing_invariants() {
        // Trig LUT checks
        assert_eq!(sin_q10(0), 0);
        assert_eq!(sin_q10(90), 1024);
        assert_eq!(sin_q10(180), 0);
        assert_eq!(sin_q10(270), -1024);
        assert_eq!(cos_q10(0), 1024);
        assert_eq!(cos_q10(180), -1024);
        assert_eq!(isqrt_u32(1024 * 1024), 1024);

        let b = [255, 240, 180];
        let m = [255, 110, 20];
        let d = [120, 20, 30];
        assert_eq!(eval_color_ramp(0, b, m, d), b);
        assert_eq!(eval_color_ramp(128, b, m, d), m);
        assert_eq!(eval_color_ramp(255, b, m, d), d);

        // Stage coordinate roundtrip
        let (sx, sy) = sim_to_stage(128, 196);
        assert!(STAGE_RECT.contains_point(sx, sy));
        let (rx, ry) = stage_to_sim(sx, sy).unwrap();
        assert!((rx - 128).abs() <= 1 && (ry - 196).abs() <= 1);
        assert_eq!(hit_ui(sx, sy), Some(UiTarget::Stage));

        // Parameter bar mapping bounds
        let v_min = bar_x_to_param_value(ParamId::GravityY, 0);
        let v_max = bar_x_to_param_value(ParamId::GravityY, 999);
        assert_eq!((v_min, v_max), (-40, 40));
    }

    #[test]
    fn semantic_interactive_rects_do_not_overlap_and_playback_loops_cleanly() {
        let mut doc = ParticleDocument::new();
        let tree = build_semantic_tree(&doc);
        let interactive: alloc::vec::Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();

        // No two interactive semantic nodes may overlap
        for i in 0..interactive.len() {
            for j in (i + 1)..interactive.len() {
                let inter = interactive[i].rect.intersect(interactive[j].rect);
                assert!(
                    inter.is_empty(),
                    "overlapping interactive semantic nodes {} ('{}') and {} ('{}'): {:?}",
                    interactive[i].id,
                    interactive[i].label,
                    interactive[j].id,
                    interactive[j].label,
                    inter
                );
            }
        }

        // Loop ON wraps Frame 24 -> Frame 1
        doc.select_frame(FRAME_COUNT - 1);
        doc.playing = true;
        doc.loop_playback = true;
        assert!(doc.step_playback());
        assert_eq!(doc.current_frame, 0);
        assert!(doc.playing);

        // Loop OFF stops cleanly at Frame 24
        doc.select_frame(FRAME_COUNT - 1);
        doc.loop_playback = false;
        assert!(doc.step_playback());
        assert_eq!(doc.current_frame, FRAME_COUNT - 1);
        assert!(!doc.playing);

        // Reject corrupt emitter JSON and invalid stage commands gracefully
        assert!(from_emitter_json("not json").is_err());
        assert!(from_emitter_json("{}").is_err());
        assert!(doc.exec_stage_command("frame 99").is_err());
        assert!(doc.exec_stage_command("unknown_cmd").is_err());
    }
}
