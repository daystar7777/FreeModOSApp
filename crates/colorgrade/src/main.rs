//! ColorGrade — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! color grading, live video scopes & `.cube` 3D LUT workstation.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod grade;
mod layout;
mod model;
mod scopes;
mod semantic;
mod showcase;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::ColorGradeDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format, string::String};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, encode_bmp, encode_png, encode_ppm, FsBackend, MemoryFs, RgbaImage};

    use crate::engine::{ColorGradeDoc, DEFAULT_CUBE_PATH, DEFAULT_PNG_PATH, DEFAULT_PROJ_PATH, MAX_UNDO};
    use crate::grade::{
        bake_cube_lut, bake_default_cube_lut, build_tone_curve_lut, exposure_gain_q12,
        wheel_xy_to_rgb_delta, GradePipeline,
    };
    use crate::layout::{self, UiTarget, WIN_H, WIN_W};
    use crate::model::{
        parse_decimal_to_q12, push_q12_decimal, CubeLut, GradeState, PresetId, PrimaryParam,
        ScopeMode, WheelId, CURVE_POINTS, LUT_DEFAULT_SIZE, Q12,
    };
    use crate::scopes::{rgb_to_cbcr_centered, ScopeBuffers, HISTO_BINS, PARADE_BINS, PARADE_COLS};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, primary_nid, schema_json, wheel_nid, COMMANDS,
        NID_APP_CTL, NID_BYPASS_TOGGLE, NID_CURVE_DEC, NID_CURVE_GRAPH, NID_CURVE_INC,
        NID_CURVE_PT_BASE, NID_CURVE_RESET, NID_EXPORT_CUBE, NID_EXPORT_PNG, NID_IMPORT_CUBE,
        NID_LOAD_PROJ, NID_LUT_TOGGLE, NID_OPEN_IMG, NID_PATH_INPUT, NID_PRESET_BASE, NID_REDO,
        NID_RELOAD_DEMO, NID_RESET_ALL, NID_SAVE_PROJ, NID_SCOPES_VIEW, NID_SCOPE_BASE, NID_UNDO,
        NID_VIEWPORT, NID_WIPE_TOGGLE, PRIM_OFF_DEC, PRIM_OFF_INC, PRIM_OFF_SLIDER,
        WHEEL_OFF_DISC, WHEEL_OFF_LM, WHEEL_OFF_LP, WHEEL_OFF_LUMA, WHEEL_OFF_RESET, WHEEL_OFF_XM,
        WHEEL_OFF_XP, WHEEL_OFF_YM, WHEEL_OFF_YP,
    };
    use crate::showcase::{generate_cinema_still, PREVIEW_H, PREVIEW_W};

    #[test]
    fn showcase_initializes_hdr_sunset_skin_macbeth_with_teal_orange_and_dual_scopes() {
        let doc = ColorGradeDoc::new();
        assert_eq!((doc.source_full.width, doc.source_full.height), (PREVIEW_W, PREVIEW_H));
        assert_eq!((doc.preview_graded.width, doc.preview_graded.height), (PREVIEW_W, PREVIEW_H));
        assert_eq!(doc.grade.preset, Some(PresetId::TealOrange));
        assert_eq!(doc.scope_mode, ScopeMode::Dual);
        assert!(!doc.wipe_enabled);
        assert!(!doc.bypass);
        assert_eq!(doc.preview_graded_bgrx.len(), (PREVIEW_W * PREVIEW_H * 4) as usize);
        assert_eq!(doc.preview_src_bgrx.len(), (PREVIEW_W * PREVIEW_H * 4) as usize);

        // Graded Teal & Orange preview must differ visibly from ungraded showcase
        assert_ne!(doc.preview_graded.pixels, doc.preview_src.pixels);

        // Verify HDR dynamic range (sky zenith dark indigo vs bright setting sun + Macbeth white)
        let raw = generate_cinema_still();
        let zenith = RgbaImage::unpack(raw.get(20, 6));
        let sun = RgbaImage::unpack(raw.get(166, 104));
        assert!(sun.0 > 240 && sun.1 > 230, "sun disc should be luminous HDR highlight: {sun:?}");
        assert!(zenith.2 > zenith.0 && zenith.0 < 40, "zenith should be deep twilight indigo: {zenith:?}");

        // Verify Macbeth White (col 6, row 1) vs Black (col 11, row 1) patches exist at bottom
        let mac_white = RgbaImage::unpack(raw.get(224, 224));
        let mac_black = RgbaImage::unpack(raw.get(395, 224));
        assert!(mac_white.0 > 230 && mac_white.1 > 230 && mac_white.2 > 230);
        assert!(mac_black.0 < 65 && mac_black.1 < 65 && mac_black.2 < 65);

        // Skin-tone swatches + sphere should populate the Vectorscope skin-tone I-line!
        assert!(
            doc.scopes.skin_hits > 500,
            "expected skin-tone I-line scatter hits, got {}",
            doc.scopes.skin_hits
        );
    }

    #[test]
    fn q12_grading_pipeline_neutral_exposure_primaries_wheels_and_curve() {
        // 1. Neutral grade must be exact identity across RGB cube
        let neutral = GradePipeline::compile(&GradeState::neutral());
        for &r in &[0u8, 32, 96, 128, 192, 255] {
            for &g in &[0u8, 64, 160, 255] {
                for &b in &[0u8, 80, 200, 255] {
                    let (or, og, ob) = neutral.grade_u8_rgb(r, g, b, None);
                    assert_eq!((or, og, ob), (r, g, b), "neutral must preserve ({r},{g},{b})");
                }
            }
        }

        // 2. Exposure stops: -100 => 0.25x, -50 => 0.5x, 0 => 1.0x, +50 => 2.0x, +100 => 4.0x
        assert_eq!(exposure_gain_q12(-100), 1024);
        assert_eq!(exposure_gain_q12(-50), 2048);
        assert_eq!(exposure_gain_q12(0), 4096);
        assert_eq!(exposure_gain_q12(50), 8192);
        assert_eq!(exposure_gain_q12(100), 16384);

        // 3. Temperature + warms R and cools B; Tint + boosts R/B and reduces G
        let mut warm = GradeState::neutral();
        warm.set_primary(PrimaryParam::Temperature, 60);
        let wp = GradePipeline::compile(&warm);
        let (wr, wg, wb) = wp.grade_u8_rgb(128, 128, 128, None);
        assert!(wr > wg && wg > wb, "warm temp must yield R > G > B: ({wr},{wg},{wb})");

        let mut mag = GradeState::neutral();
        mag.set_primary(PrimaryParam::Tint, 60);
        let mp = GradePipeline::compile(&mag);
        let (mr, mg, mb) = mp.grade_u8_rgb(128, 128, 128, None);
        assert!(mr > mg && mb > mg, "magenta tint must reduce G vs R/B: ({mr},{mg},{mb})");

        // 4. Saturation -100 must yield exact monochrome (R == G == B)
        let mut bw = GradeState::neutral();
        bw.set_primary(PrimaryParam::Saturation, -100);
        let bwp = GradePipeline::compile(&bw);
        let (br, bg, bb) = bwp.grade_u8_rgb(240, 120, 30, None);
        assert_eq!(br, bg);
        assert_eq!(bg, bb);

        // 5. 3-Way Color Wheel isolation:
        //    Lift affects black strongly, white = 0; Gain affects white strongly, black = 0;
        //    Gamma affects midtone (128), black = 0, white = 255!
        let (dr, dg, db) = wheel_xy_to_rgb_delta(60, 0);
        assert!(dr > 0 && dg < 0 && db < 0 && (dr + dg + db).abs() <= 1);

        let mut lift_g = GradeState::neutral();
        lift_g.lift.x = 60;
        let lp = GradePipeline::compile(&lift_g);
        let lift_black = lp.grade_u8_rgb(0, 0, 0, None);
        let lift_white = lp.grade_u8_rgb(255, 255, 255, None);
        assert!(lift_black.0 > 20, "Lift +X must warm shadows: {lift_black:?}");
        assert_eq!(lift_white, (255, 255, 255), "Lift must keep pure white anchored");

        let mut gain_g = GradeState::neutral();
        gain_g.gain.x = 60;
        let gp = GradePipeline::compile(&gain_g);
        let gain_black = gp.grade_u8_rgb(0, 0, 0, None);
        let gain_hi = gp.grade_u8_rgb(200, 200, 200, None);
        assert_eq!(gain_black, (0, 0, 0), "Gain must keep pure black anchored");
        assert!(gain_hi.0 > gain_hi.2 + 30, "Gain +X must warm highlights: {gain_hi:?}");

        let mut gam_g = GradeState::neutral();
        gam_g.gamma.x = 60;
        let gmp = GradePipeline::compile(&gam_g);
        assert_eq!(gmp.grade_u8_rgb(0, 0, 0, None), (0, 0, 0));
        assert_eq!(gmp.grade_u8_rgb(255, 255, 255, None), (255, 255, 255));
        let gam_mid = gmp.grade_u8_rgb(128, 128, 128, None);
        assert!(gam_mid.0 > gam_mid.2 + 25, "Gamma +X must warm midtones: {gam_mid:?}");

        // 6. 5-Point Monotone Cubic Hermite Tone Curve
        let flat = build_tone_curve_lut(&[0; CURVE_POINTS]);
        assert_eq!(flat.len(), 257);
        assert_eq!(flat[0], 0);
        assert_eq!(flat[128], 2048);
        assert_eq!(flat[256], 4096);

        let s_curve = build_tone_curve_lut(&[0, -25, 0, 25, 0]);
        assert!(s_curve[64] < 1024, "shadow point pulled down");
        assert_eq!(s_curve[128], 2048, "midpoint anchored");
        assert!(s_curve[192] > 3072, "highlight point lifted");
        for i in 1..s_curve.len() {
            assert!(
                s_curve[i] >= s_curve[i - 1],
                "S-curve must remain monotone non-decreasing at {i}: {} < {}",
                s_curve[i],
                s_curve[i - 1]
            );
        }
    }

    #[test]
    fn all_6_cinema_presets_produce_distinct_looks() {
        let mut doc = ColorGradeDoc::new();
        let mut hashes: BTreeSet<u64> = BTreeSet::new();
        for pid in PresetId::ALL {
            doc.apply_preset(pid);
            assert_eq!(doc.grade.preset, Some(pid));
            // Quick FNV-1a over graded pixels
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for &px in &doc.preview_graded.pixels {
                h ^= px as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            assert!(hashes.insert(h), "preset {} duplicated another preset's output", pid.name());
        }
        assert_eq!(hashes.len(), 6);

        // Noir B&W must have zero chroma across the entire frame!
        doc.apply_preset(PresetId::NoirBw);
        for &px in &doc.preview_graded.pixels {
            let (r, g, b, _) = RgbaImage::unpack(px);
            assert_eq!(r, g);
            assert_eq!(g, b);
        }
    }

    #[test]
    fn live_video_scopes_exact_counts_parade_histogram_and_vectorscope() {
        let img = generate_cinema_still();
        let mut scopes = ScopeBuffers::new();
        scopes.compute_from_image(&img);

        let total_px = (img.width * img.height) as u32;
        assert_eq!(scopes.hist_y.len(), HISTO_BINS);
        assert_eq!(scopes.hist_y.iter().sum::<u32>(), total_px);
        assert_eq!(scopes.hist_r.iter().sum::<u32>(), total_px);
        assert_eq!(scopes.hist_g.iter().sum::<u32>(), total_px);
        assert_eq!(scopes.hist_b.iter().sum::<u32>(), total_px);

        let parade_r_sum: u32 = scopes.parade_r.iter().map(|&v| v as u32).sum();
        let parade_g_sum: u32 = scopes.parade_g.iter().map(|&v| v as u32).sum();
        let parade_b_sum: u32 = scopes.parade_b.iter().map(|&v| v as u32).sum();
        assert_eq!(scopes.parade_r.len(), PARADE_COLS * PARADE_BINS);
        assert_eq!(parade_r_sum, total_px);
        assert_eq!(parade_g_sum, total_px);
        assert_eq!(parade_b_sum, total_px);

        let vec_sum: u32 = scopes.vector_grid.iter().map(|&v| v as u32).sum();
        assert_eq!(vec_sum, total_px);
        assert!(scopes.mean_luma > 40 && scopes.mean_luma < 180);

        // Verify Cb/Cr skin-tone orientation (warm skin -> cb < 0, cr > 0)
        let (cb_skin, cr_skin) = rgb_to_cbcr_centered(210, 150, 115);
        assert!(cb_skin < -10 && cr_skin > 15, "skin Cb/Cr wrong quadrant: ({cb_skin},{cr_skin})");
        let (cb_gray, cr_gray) = rgb_to_cbcr_centered(128, 128, 128);
        assert!(cb_gray.abs() <= 1 && cr_gray.abs() <= 1, "neutral gray must center at (0,0)");
    }

    #[test]
    fn cube_3d_lut_17x17x17_export_parse_roundtrip_and_trilinear_lookup() {
        // Pure integer fixed-point formatter & parser precision check
        let mut s = String::new();
        push_q12_decimal(&mut s, 0);
        assert_eq!(s, "0.000000");
        s.clear();
        push_q12_decimal(&mut s, Q12);
        assert_eq!(s, "1.000000");
        s.clear();
        push_q12_decimal(&mut s, 2048);
        assert_eq!(s, "0.500000");
        assert_eq!(parse_decimal_to_q12("0.000000"), Some(0));
        assert_eq!(parse_decimal_to_q12("1.000000"), Some(Q12));
        assert_eq!(parse_decimal_to_q12("0.5"), Some(2048));
        assert_eq!(parse_decimal_to_q12("2.5e-1"), Some(1024));

        // Bake Teal & Orange 17x17x17 .cube LUT
        let grade = GradeState::from_preset(PresetId::TealOrange);
        let lut = bake_default_cube_lut(&grade, None);
        assert_eq!(lut.size, LUT_DEFAULT_SIZE);
        assert_eq!(lut.data.len(), 17 * 17 * 17);
        assert_eq!(lut.data.len(), 4913);

        // Verify R-fastest ordering on identity LUT
        let id_lut = CubeLut::identity(17, "Identity 17");
        assert_eq!(id_lut.data[id_lut.index(16, 0, 0)], [4096, 0, 0]);
        assert_eq!(id_lut.data[id_lut.index(0, 16, 0)], [0, 4096, 0]);
        assert_eq!(id_lut.data[id_lut.index(0, 0, 16)], [0, 0, 4096]);

        // Serialize to Adobe / DaVinci `.cube` format and verify headers + exact triplet count
        let cube_text = lut.to_cube_string();
        assert!(cube_text.contains("TITLE \"ColorGrade Teal & Orange\""));
        assert!(cube_text.contains("LUT_3D_SIZE 17"));
        assert!(cube_text.contains("DOMAIN_MIN 0.000000 0.000000 0.000000"));
        assert!(cube_text.contains("DOMAIN_MAX 1.000000 1.000000 1.000000"));

        let data_lines = cube_text
            .lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty()
                    && !t.starts_with('#')
                    && !t.starts_with("TITLE")
                    && !t.starts_with("LUT_3D_SIZE")
                    && !t.starts_with("DOMAIN_")
            })
            .count();
        assert_eq!(data_lines, 4913, "must emit exactly 17*17*17 = 4913 RGB triplets");

        // Parse back and verify exact round-trip fidelity (within <= 1 LSB in Q12)
        let parsed = CubeLut::parse_cube(&cube_text).expect("valid .cube must parse");
        assert_eq!(parsed.title, "ColorGrade Teal & Orange");
        assert_eq!(parsed.size, 17);
        assert_eq!(parsed.data.len(), 4913);
        for (a, b) in lut.data.iter().zip(parsed.data.iter()) {
            for ch in 0..3 {
                assert!(
                    (a[ch] as i32 - b[ch] as i32).abs() <= 1,
                    "round-trip Q12 drift at ch {ch}: {} vs {}",
                    a[ch],
                    b[ch]
                );
            }
        }

        // Verify trilinear lookup matches direct GradePipeline evaluation across sample RGBs!
        let pipe = GradePipeline::compile(&grade);
        for &(r, g, b) in &[
            (0, 0, 0),
            (64, 128, 192),
            (210, 150, 115),
            (255, 180, 60),
            (255, 255, 255),
        ] {
            let r12 = (r * Q12 + 127) / 255;
            let g12 = (g * Q12 + 127) / 255;
            let b12 = (b * Q12 + 127) / 255;
            let direct = pipe.grade_rgb_q12(r12, g12, b12, None);
            let trilin = parsed.sample_trilinear(r12, g12, b12);
            assert!((direct.0 - trilin.0).abs() <= 36, "R mismatch {direct:?} vs {trilin:?}");
            assert!((direct.1 - trilin.1).abs() <= 36, "G mismatch {direct:?} vs {trilin:?}");
            assert!((direct.2 - trilin.2).abs() <= 36, "B mismatch {direct:?} vs {trilin:?}");
        }

        // Reject malformed .cube inputs cleanly
        assert!(CubeLut::parse_cube("TITLE \"Bad\"\n0.0 0.0 0.0\n").is_err());
        assert!(CubeLut::parse_cube("LUT_3D_SIZE 3\n0.0 0.0 0.0\n").is_err());
        assert!(CubeLut::parse_cube("LUT_1D_SIZE 16\n").is_err());
        let tiny = bake_cube_lut(&grade, None, 5, "Small 5");
        assert_eq!(tiny.data.len(), 125);
        assert!(CubeLut::parse_cube(&tiny.to_cube_string()).is_ok());
    }

    #[test]
    fn fs_interop_png_bmp_ppm_import_export_cube_and_grade_json_roundtrip() {
        let mut fs = MemoryFs::new();
        let mut doc = ColorGradeDoc::new();

        // 1. Export graded PNG to /home/graded_output.png and decode back
        let out_png = doc.export_png_to_fs(&mut fs).expect("export png");
        assert_eq!(out_png, DEFAULT_PNG_PATH);
        let raw_png = fs.read_file(DEFAULT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let dec_png = decode_image(&raw_png).expect("valid PNG");
        assert_eq!(dec_png.width, PREVIEW_W);
        assert_eq!(dec_png.height, PREVIEW_H);
        assert_eq!(dec_png.pixels, doc.preview_graded.pixels);

        // 2. Export 17^3 .cube LUT -> Reset to Neutral -> Import .cube LUT -> verify look matches!
        let out_cube = doc.export_cube_to_fs(&mut fs).expect("export cube");
        assert_eq!(out_cube, DEFAULT_CUBE_PATH);
        let before_teal_mean = doc.scopes.mean_rgb;

        doc.reset_grade();
        assert_eq!(doc.grade.preset, Some(PresetId::Neutral));
        doc.file_path = String::from(DEFAULT_CUBE_PATH);
        doc.import_cube_from_fs(&fs).expect("import cube");
        assert!(doc.lut_enabled);
        assert!(doc.active_lut.is_some());
        let after_lut_mean = doc.scopes.mean_rgb;
        assert!((before_teal_mean.0 as i32 - after_lut_mean.0 as i32).abs() <= 2);
        assert!((before_teal_mean.1 as i32 - after_lut_mean.1 as i32).abs() <= 2);
        assert!((before_teal_mean.2 as i32 - after_lut_mean.2 as i32).abs() <= 2);

        // 3. Import custom external PNG, BMP, and PPM images (including >420x236 downscale fit!)
        let mut big = RgbaImage::new(640, 360, RgbaImage::pack(180, 110, 60, 255)).unwrap();
        big.set(10, 10, RgbaImage::pack(250, 200, 90, 255));
        fs.insert_file("/home/test_plate.png", &encode_png(&big));
        fs.insert_file("/home/test_plate.bmp", &encode_bmp(&big));
        fs.insert_file("/home/test_plate.ppm", &encode_ppm(&big));

        for path in ["/home/test_plate.png", "/home/test_plate.bmp", "/home/test_plate.ppm"] {
            doc.file_path = String::from(path);
            doc.open_image_from_fs(&fs).expect("import image");
            assert_eq!((doc.source_full.width, doc.source_full.height), (640, 360));
            assert!(doc.preview_src.width <= PREVIEW_W && doc.preview_src.height <= PREVIEW_H);
        }

        // Export full-res graded PNG from imported 640x360 plate!
        doc.file_path = String::from("/home/plate_graded.png");
        doc.export_png_to_fs(&mut fs).expect("export full-res graded png");
        let full_png = decode_image(&fs.read_file("/home/plate_graded.png", 4 * 1024 * 1024).unwrap()).unwrap();
        assert_eq!((full_png.width, full_png.height), (640, 360));

        // 4. `.grade.json` project save/load round-trip
        doc.apply_preset(PresetId::CyberNeon);
        doc.nudge_wheel(WheelId::Lift, 6, -4, 3);
        doc.set_primary(PrimaryParam::Exposure, 22, true);
        doc.set_curve_point(2, 18, true);
        doc.set_wipe_pct(65);
        doc.set_scope_mode(ScopeMode::Vector);
        let saved_grade = doc.grade.clone();

        doc.file_path = String::from(DEFAULT_PROJ_PATH);
        doc.save_project_to_fs(&mut fs).expect("save .grade.json");
        doc.reset_grade();
        doc.set_scope_mode(ScopeMode::Parade);
        doc.load_project_from_fs(&fs).expect("load .grade.json");
        assert_eq!(doc.grade, saved_grade);
        assert!(doc.wipe_enabled);
        assert_eq!(doc.wipe_pct, 65);
        assert_eq!(doc.scope_mode, ScopeMode::Vector);
    }

    #[test]
    fn undo_redo_24_levels_wipe_and_bypass() {
        let mut doc = ColorGradeDoc::new();
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        // Push 30 distinct edits; verify undo stack caps at MAX_UNDO (24)
        for step in 1..=30i16 {
            doc.set_primary(PrimaryParam::Exposure, step * 2, true);
        }
        assert_eq!(doc.undo_len(), MAX_UNDO);
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 60);

        // Undo 3 steps, then Redo 2 steps
        assert!(doc.undo());
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 58);
        assert!(doc.undo());
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 56);
        assert!(doc.undo());
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 54);
        assert!(doc.can_redo());
        assert!(doc.redo());
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 56);
        assert!(doc.redo());
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 58);

        // Bypass toggles graded pixels back to source without losing grade parameters
        doc.toggle_bypass();
        assert!(doc.bypass);
        assert_eq!(doc.preview_graded.pixels, doc.preview_src.pixels);
        doc.toggle_bypass();
        assert!(!doc.bypass);
        assert_ne!(doc.preview_graded.pixels, doc.preview_src.pixels);

        // Wipe split toggle & clamp
        doc.toggle_wipe();
        assert!(doc.wipe_enabled);
        doc.set_wipe_pct(120);
        assert_eq!(doc.wipe_pct, 95);
        doc.set_wipe_pct(0);
        assert_eq!(doc.wipe_pct, 5);
    }

    #[test]
    fn semantic_tree_invariants_and_full_action_routing() {
        let mut doc = ColorGradeDoc::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let total = tree.len();
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            total <= 96,
            "semantic tree has {total} nodes (must be <= 96)"
        );
        assert!(
            (35..=90).contains(&interactive),
            "expected 35..=90 interactive controls, got {interactive}"
        );
        assert_eq!(tree.find(NID_APP_CTL).unwrap().label, "ColorGrade Control");
        assert_eq!(tree.find(NID_VIEWPORT).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_CURVE_GRAPH).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_SCOPES_VIEW).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_CURVE_PT_BASE).unwrap().parent_id, NID_CURVE_GRAPH);
        assert_eq!(tree.find(NID_SCOPE_BASE).unwrap().parent_id, NID_SCOPES_VIEW);
        assert_eq!(tree.find(primary_nid(0, PRIM_OFF_SLIDER)).unwrap().role, Role::Slider);
        assert_eq!(tree.find(wheel_nid(0, WHEEL_OFF_LUMA)).unwrap().role, Role::Slider);
        assert_eq!(tree.find(wheel_nid(0, WHEEL_OFF_DISC)).unwrap().role, Role::Canvas);

        // Check unique IDs & center hit-testing alignment
        let ids: BTreeSet<u32> = tree.nodes().iter().map(|n| n.id).collect();
        assert_eq!(ids.len(), total);
        assert_eq!(
            layout::hit_ui(
                layout::wipe_rect().left + 10,
                layout::wipe_rect().top + 10
            ),
            Some(UiTarget::WipeToggle)
        );
        assert_eq!(
            layout::hit_ui(layout::wheel_center(1).0, layout::wheel_center(1).1),
            Some(UiTarget::WheelDisc(1))
        );

        // Exercise semantic actions across every functional group
        let h0 = tree.fingerprint();

        // 1. Preset switching via semantic Invoke
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.preset, Some(PresetId::Kodak2383));

        // 2. Scope switch to Vectorscope
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPE_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scope_mode, ScopeMode::Vector);

        // 3. 3-Way Color Wheel SetValue + steppers + reset
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                wheel_nid(0, WHEEL_OFF_DISC),
                SemanticAction::SetValue("-30,15,-5")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.grade.lift.x, doc.grade.lift.y, doc.grade.lift.luma), (-30, 15, -5));
        for off in [WHEEL_OFF_XM, WHEEL_OFF_XP, WHEEL_OFF_YM, WHEEL_OFF_YP, WHEEL_OFF_LM, WHEEL_OFF_LP] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, wheel_nid(1, off), SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
        }
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, wheel_nid(0, WHEEL_OFF_RESET), SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.grade.lift.x, doc.grade.lift.y, doc.grade.lift.luma), (0, 0, 0));

        // 4. Primary Slider SetValue + `-`/`+` steppers
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                primary_nid(0, PRIM_OFF_SLIDER),
                SemanticAction::SetValue("35")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 35);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, primary_nid(0, PRIM_OFF_INC), SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 45);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, primary_nid(0, PRIM_OFF_DEC), SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 35);

        // 5. Tone Curve SetValue, steppers, reset
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CURVE_PT_BASE + 2, SemanticAction::SetValue("24")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.curve[2], 24);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CURVE_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CURVE_DEC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CURVE_RESET, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.grade.curve, [0; CURVE_POINTS]);

        // 6. Wipe, Bypass, Viewport SetValue, Undo/Redo, Reset, Demo
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_WIPE_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.wipe_enabled);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::SetValue("wipe=72")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.wipe_pct, 72);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BYPASS_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.bypass);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

        // 7. Semantic I/O: Export PNG, Export .cube, Import .cube, Toggle LUT, Save/Load, Open Img
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CUBE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue(DEFAULT_CUBE_PATH)),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_CUBE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(doc.lut_enabled);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LUT_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.lut_enabled);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE_PROJ, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RESET_ALL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD_PROJ, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue(DEFAULT_PNG_PATH)),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OPEN_IMG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_DEMO, SemanticAction::Invoke), SemanticOutcome::Ok);

        let tree_after = build_semantic_tree(&doc);
        tree_after.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(h0, tree_after.fingerprint());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn nid_app_ctl_commands_set_value_fallback_and_adjust_scroll_cover_all_features() {
        let mut doc = ColorGradeDoc::new();
        let mut fs = MemoryFs::new();

        // Presets + SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("preset kodak_2383")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.preset, Some(PresetId::Kodak2383));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("preset cyber_neon")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.preset, Some(PresetId::CyberNeon));

        // Wheels, wheel.nudge, wheel.luma, primary, curve
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wheel lift x=-20 y=12 luma=-6")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.grade.lift.x, doc.grade.lift.y, doc.grade.lift.luma), (-20, 12, -6));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wheel.nudge lift dx=5 dy=-2 dl=4")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.grade.lift.x, doc.grade.lift.y, doc.grade.lift.luma), (-15, 10, -2));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wheel.luma gamma +10")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("primary exposure =25")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 25);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("primary exposure +15")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 40);

        // Adjust directly on Role::Slider and Role::Canvas controls
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, primary_nid(0, PRIM_OFF_SLIDER), SemanticAction::Adjust("-10")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.primary(PrimaryParam::Exposure), 30);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, wheel_nid(0, WHEEL_OFF_LUMA), SemanticAction::Adjust("+8")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.lift.luma, 6);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, wheel_nid(0, WHEEL_OFF_DISC), SemanticAction::Adjust("dx=5 dy=5")),
            SemanticOutcome::Ok
        );

        // Curve commands & Curve Graph Scroll/Adjust
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("curve mid =20")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.curve[2], 20);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("curve.select high")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_curve_pt, 3);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CURVE_GRAPH, SemanticAction::Adjust("+12")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CURVE_GRAPH, SemanticAction::Scroll("left")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_curve_pt, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("curve.reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grade.curve, [0; CURVE_POINTS]);

        // Scope, wipe, bypass, viewport Scroll/Adjust, scopes Scroll
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("scope vector")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scope_mode, ScopeMode::Vector);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPES_VIEW, SemanticAction::Scroll("next")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scope_mode, ScopeMode::Dual);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wipe 60")),
            SemanticOutcome::Ok
        );
        assert!(doc.wipe_enabled && doc.wipe_pct == 60);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.wipe_pct, 65);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bypass on")),
            SemanticOutcome::Ok
        );
        assert!(doc.bypass);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bypass off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.bypass);

        // I/O commands: path, export.png, export.cube, import.cube, lut, project.save/load, open, undo/redo, demo
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("path /home/cmd_out.png")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.file_path, "/home/cmd_out.png");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.png")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.cube /home/cmd.cube")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("import.cube /home/cmd.cube")),
            SemanticOutcome::Ok
        );
        assert!(doc.lut_enabled);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("lut off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.lut_enabled);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("project.save /home/cmd.grade.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("project.load /home/cmd.grade.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("open /home/cmd_out.png")),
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
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("demo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("preset"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        for bad in ["", "unknown_cmd", "preset bogus", "primary bogus +5", "scope bogus", "bypass maybe"] {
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
        let mut doc = ColorGradeDoc::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        let mut logger = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("colorgrade"));

        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("primary saturation +20")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "ColorGrade Control");

        assert_logger_bounded_and_redacted(&mut logger);
        doc.sem_log = logger;
    }

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("unescaped ctrl {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = ColorGradeDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"colorgrade\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_doc)"
        );
    }

    #[test]
    fn layout_coordinate_transforms_and_wheel_clamping() {
        // Color wheel clamping keeps extreme corners strictly within unit radius 100
        let mut w = crate::model::ColorWheel { x: 100, y: 100, luma: 80 };
        w.clamp_in_circle();
        let r2 = (w.x as i32) * (w.x as i32) + (w.y as i32) * (w.y as i32);
        assert!(r2 <= 10_000, "wheel must clamp inside radius 100: {w:?}");
        assert_eq!(w.luma, 50);

        // Screen <-> wheel coordinate round-trip
        let (sx, sy) = layout::wheel_xy_to_screen(0, -24, 18);
        let (rx, ry) = layout::screen_to_wheel_xy(0, sx, sy);
        assert!((rx - (-24)).abs() <= 4 && (ry - 18).abs() <= 4);

        // Screen <-> curve point coordinate round-trip
        let (cx, cy) = layout::curve_point_to_screen(2, 20);
        let (pt, off) = layout::screen_to_curve_point(cx, cy);
        assert_eq!(pt, 2);
        assert!((off - 20).abs() <= 5);

        // Primary slider extremes
        let sr = layout::primary_slider_rect(0);
        assert_eq!(layout::screen_to_primary_val(0, sr.left), -100);
        assert_eq!(layout::screen_to_primary_val(0, sr.right), 100);
        assert!(layout::screen_to_primary_val(0, (sr.left + sr.right) / 2).abs() <= 2);

        // Wipe split extremes
        assert_eq!(layout::screen_to_wipe_pct(layout::IMAGE_FRAME_RECT.left), 5);
        assert_eq!(layout::screen_to_wipe_pct(layout::IMAGE_FRAME_RECT.right), 95);
    }

    #[test]
    fn drag_coalesces_into_single_undo_entry_and_preserves_semantic_count() {
        let mut doc = ColorGradeDoc::new();
        assert_eq!(doc.undo_len(), 0);
        doc.begin_drag(crate::engine::ActiveDrag::Primary(PrimaryParam::Contrast));
        doc.set_primary(PrimaryParam::Contrast, 20, false);
        doc.set_primary(PrimaryParam::Contrast, 35, false);
        doc.set_primary(PrimaryParam::Contrast, 50, false);
        assert!(doc.finish_drag());
        assert_eq!(doc.undo_len(), 1, "continuous drag must coalesce into 1 undo step");
        assert_eq!(doc.grade.primary(PrimaryParam::Contrast), 50);

        assert!(doc.undo());
        assert_eq!(doc.grade.primary(PrimaryParam::Contrast), 18); // Teal & Orange original

        let tree = build_semantic_tree(&doc);
        assert_eq!(tree.len(), 85);
    }
}
