//! Comprehensive host unit & external-interop test suite for ShotCraft.

use std::fs;
use std::path::Path;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticAction,
    SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_CHECKED, ST_INTERACTIVE, ST_SELECTED,
};
use studio_io::{decode_image, encode_bmp, encode_png, encode_ppm, FsBackend, MemoryFs, RgbaImage};

use crate::codec::{export_annotated_pdf, export_shot_json, import_shot_json};
use crate::engine::{layout, AppState, WIN_H, WIN_W};
use crate::model::{
    apply_mosaic_8x8, apply_redact_bar, composite_mockup, generate_demo_capture, Annotation,
    Backdrop, MockupConfig, ShotDoc, Tool, ANNOTATION_COLORS, DEMO_H, DEMO_W, MAX_HISTORY,
    WINDOW_CHROME_H,
};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
    NID_ANN_LIST, NID_APPLY_CALLOUT, NID_APP_CTL, NID_BACKDROP_BASE, NID_CALLOUT_TEXT, NID_CANVAS,
    NID_CHROME_TOGGLE, NID_CLEAR_ALL, NID_COLOR_BASE, NID_EXP_PDF, NID_EXP_PNG, NID_FILENAME,
    NID_FILE_LIST, NID_PADDING_BASE, NID_RADIUS_BASE, NID_REDO, NID_RESET_DEMO, NID_SAVE_JSON,
    NID_SCAN_FILES, NID_SHADOW_TOGGLE, NID_STROKE_PILL, NID_STROKE_PLUS, NID_TOOL_BASE, NID_UNDO,
    NID_ZOOM_FIT,
};

#[test]
fn demo_capture_and_starter_annotations_loaded_on_launch() {
    let state = AppState::new();
    assert_eq!(state.doc.capture.width, DEMO_W);
    assert_eq!(state.doc.capture.height, DEMO_H);
    assert_eq!(state.doc.annotations.len(), 3);
    assert_eq!(state.doc.annotations[0].kind, Tool::Step);
    assert_eq!(state.doc.annotations[0].number, 1);
    assert_eq!(state.doc.annotations[1].kind, Tool::Arrow);
    assert_eq!(state.doc.annotations[2].kind, Tool::Mosaic);

    // Default mockup: OceanDusk, padding=28, radius=16, chrome=true (+26), shadow=true
    assert_eq!(state.composite.width, DEMO_W + 28 * 2);
    assert_eq!(state.composite.height, DEMO_H + WINDOW_CHROME_H + 28 * 2);
}

#[test]
fn privacy_mosaic_actually_averages_8x8_blocks_and_redact_blacks_out() {
    // Build a deterministic 32x16 test pattern where every 8x8 tile has distinct half-colors
    let mut img = RgbaImage::new(32, 16, RgbaImage::pack(20, 40, 60, 255)).unwrap();
    for y in 0..8 {
        for x in 0..8 {
            // Top half (32 px): (200, 100, 40), Bottom half (32 px): (40, 200, 120)
            // Exact average = (120, 150, 80)!
            let px = if y < 4 {
                RgbaImage::pack(200, 100, 40, 255)
            } else {
                RgbaImage::pack(40, 200, 120, 255)
            };
            img.set(x, y, px);
        }
    }
    // Second 8x8 block [8..16) x [0..8): alternating (10, 20, 30) and (90, 60, 110) -> avg (50, 40, 70)
    for y in 0..8 {
        for x in 8..16 {
            let px = if (x + y) % 2 == 0 {
                RgbaImage::pack(10, 20, 30, 255)
            } else {
                RgbaImage::pack(90, 60, 110, 255)
            };
            img.set(x, y, px);
        }
    }

    let before_untouched = img.get(20, 12);
    apply_mosaic_8x8(&mut img, 0, 0, 16, 8);

    // Every pixel in first 8x8 block must equal exact mean (120, 150, 80)
    let expected_b0 = RgbaImage::pack(120, 150, 80, 255);
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(img.get(x, y), expected_b0, "block 0 pixel ({x},{y}) not averaged");
        }
    }
    // Every pixel in second 8x8 block must equal exact mean (50, 40, 70)
    let expected_b1 = RgbaImage::pack(50, 40, 70, 255);
    for y in 0..8 {
        for x in 8..16 {
            assert_eq!(img.get(x, y), expected_b1, "block 1 pixel ({x},{y}) not averaged");
        }
    }
    // Outside region must remain completely untouched
    assert_eq!(img.get(20, 12), before_untouched);

    // Verify Solid Redact Bar permanently blacks out every pixel in target rect to #000000
    apply_redact_bar(&mut img, 16, 0, 30, 10);
    let pure_black = RgbaImage::pack(0, 0, 0, 255);
    for y in 0..10 {
        for x in 16..30 {
            assert_eq!(img.get(x, y), pure_black, "redact pixel ({x},{y}) not blacked out");
        }
    }
    assert_eq!(img.get(31, 15), before_untouched);
}

#[test]
fn all_seven_annotation_tools_render_distinctly_on_capture() {
    let base = generate_demo_capture();
    let plain_mockup = MockupConfig {
        backdrop: Backdrop::SlateStudio,
        padding: 0,
        corner_radius: 0,
        window_chrome: false,
        soft_shadow: false,
    };
    let clean = composite_mockup(&base, &[], plain_mockup, "Clean");

    let cases: Vec<Annotation> = vec![
        Annotation {
            id: 1, kind: Tool::Arrow, x0: 20, y0: 20, x1: 120, y1: 60,
            color: ANNOTATION_COLORS[0], stroke: 4, number: 0, text: String::new(),
        },
        Annotation {
            id: 2, kind: Tool::Step, x0: 60, y0: 60, x1: 60, y1: 60,
            color: ANNOTATION_COLORS[2], stroke: 3, number: 2, text: String::new(),
        },
        Annotation {
            id: 3, kind: Tool::Rect, x0: 20, y0: 40, x1: 160, y1: 120,
            color: ANNOTATION_COLORS[3], stroke: 3, number: 0, text: String::new(),
        },
        Annotation {
            id: 4, kind: Tool::Highlight, x0: 20, y0: 146, x1: 240, y1: 162,
            color: ANNOTATION_COLORS[1], stroke: 3, number: 0, text: String::new(),
        },
        Annotation {
            id: 5, kind: Tool::Text, x0: 40, y0: 90, x1: 40, y1: 90,
            color: ANNOTATION_COLORS[4], stroke: 3, number: 0, text: String::from("Deploy OK"),
        },
        Annotation {
            id: 6, kind: Tool::Mosaic, x0: 88, y0: 162, x1: 296, y1: 186,
            color: ANNOTATION_COLORS[1], stroke: 3, number: 0, text: String::new(),
        },
        Annotation {
            id: 7, kind: Tool::Redact, x0: 88, y0: 162, x1: 296, y1: 186,
            color: ANNOTATION_COLORS[0], stroke: 3, number: 0, text: String::new(),
        },
    ];

    for ann in &cases {
        let rendered = composite_mockup(&base, core::slice::from_ref(ann), plain_mockup, "Test");
        let diff_px = clean
            .pixels
            .iter()
            .zip(rendered.pixels.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            diff_px >= 40,
            "Tool {:?} changed too few pixels ({diff_px})",
            ann.kind
        );
    }

    // Also verify auto-incrementing numbered step callouts 1 -> 2 -> ... -> 9
    let mut doc = ShotDoc::new_demo();
    doc.clear_annotations();
    for expected in 1u8..=9u8 {
        let id = doc
            .add_annotation(Annotation {
                id: 0, kind: Tool::Step, x0: 20 + expected as i32 * 25, y0: 50,
                x1: 20, y1: 50, color: ANNOTATION_COLORS[0], stroke: 3, number: 0, text: String::new(),
            })
            .unwrap();
        let added = doc.annotations.iter().find(|a| a.id == id).unwrap();
        assert_eq!(added.number, expected);
    }
}

#[test]
fn presentation_mockup_backdrops_chrome_shadow_padding_and_transparency() {
    let base = generate_demo_capture();
    let mut corner_colors = Vec::new();
    for &bg in &Backdrop::ALL {
        let cfg = MockupConfig {
            backdrop: bg,
            padding: 28,
            corner_radius: 16,
            window_chrome: true,
            soft_shadow: true,
        };
        let out = composite_mockup(&base, &[], cfg, "Mockup");
        assert_eq!(out.width, DEMO_W + 56);
        assert_eq!(out.height, DEMO_H + WINDOW_CHROME_H + 56);
        let corner = out.get(2, 2);
        if bg == Backdrop::Transparent {
            assert_eq!(RgbaImage::unpack(corner).3, 0, "Transparent backdrop corner must have alpha=0");
        } else {
            assert_eq!(RgbaImage::unpack(corner).3, 255, "Gradient backdrop {:?} corner must be opaque", bg);
            corner_colors.push(corner);
        }
        // Traffic light red button inside window chrome at (pad + 14, pad + 13)
        let (tr, tg, tb, ta) = RgbaImage::unpack(out.get(28 + 14, 28 + 13));
        assert_eq!(ta, 255);
        assert!(tr > 220 && tg < 120 && tb < 120, "Red traffic light expected in window chrome");
    }
    // All 5 gradient backdrops must produce distinct corner colors
    for i in 0..corner_colors.len() {
        for j in (i + 1)..corner_colors.len() {
            assert_ne!(corner_colors[i], corner_colors[j]);
        }
    }

    // Verify disabling chrome shrinks height by WINDOW_CHROME_H and disabling shadow changes shadow pixels
    let with_shadow = composite_mockup(
        &base,
        &[],
        MockupConfig {
            backdrop: Backdrop::SlateStudio,
            padding: 40,
            corner_radius: 8,
            window_chrome: false,
            soft_shadow: true,
        },
        "NoChrome",
    );
    let no_shadow = composite_mockup(
        &base,
        &[],
        MockupConfig {
            backdrop: Backdrop::SlateStudio,
            padding: 40,
            corner_radius: 8,
            window_chrome: false,
            soft_shadow: false,
        },
        "NoChrome",
    );
    assert_eq!(with_shadow.height, DEMO_H + 80);
    assert_eq!(no_shadow.height, DEMO_H + 80);
    // Pixel right below the bottom edge of the card must be darker with soft shadow enabled
    let sx = 40 + DEMO_W / 2;
    let sy = 40 + DEMO_H + 4;
    let (sr, sg, sb, _) = RgbaImage::unpack(with_shadow.get(sx, sy));
    let (nr, ng, nb, _) = RgbaImage::unpack(no_shadow.get(sx, sy));
    assert!(sr + sg + sb < nr + ng + nb, "Soft shadow must darken backdrop under card");
}

#[test]
fn undo_redo_supports_24_levels_and_bounds_stack() {
    let mut state = AppState::new();
    state.clear_all(); // pushes 1
    assert_eq!(state.doc.annotations.len(), 0);

    // Push 30 annotations — undo stack must cap cleanly at MAX_HISTORY (24)
    for i in 0..30 {
        state.commit_drag_annotation(Tool::Rect, 10 + i * 4, 10, 40 + i * 4, 30);
    }
    assert_eq!(state.doc.annotations.len(), 30);
    assert_eq!(state.doc.undo_len(), MAX_HISTORY);

    // Undo all 24 levels
    for step in 0..MAX_HISTORY {
        assert!(state.undo(), "undo failed at step {step}");
    }
    assert_eq!(state.doc.annotations.len(), 30 - MAX_HISTORY);
    assert!(!state.undo());
    assert_eq!(state.doc.redo_len(), MAX_HISTORY);

    // Redo all 24 levels back to 30 annotations
    for step in 0..MAX_HISTORY {
        assert!(state.redo(), "redo failed at step {step}");
    }
    assert_eq!(state.doc.annotations.len(), 30);
    assert!(!state.redo());
}

#[test]
fn png_encode_decode_roundtrip_and_home_pictures_scanner_loader() {
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    // Create sample PNG, BMP, and PPM captures in /home/Pictures and /home
    let mut pic = RgbaImage::new(48, 32, RgbaImage::pack(30, 90, 170, 255)).unwrap();
    pic.set(10, 12, RgbaImage::pack(240, 80, 50, 255));
    fs.insert_file("/home/Pictures/screen_a.png", &encode_png(&pic));
    fs.insert_file("/home/Pictures/screen_b.bmp", &encode_bmp(&pic));
    fs.insert_file("/home/capture_c.ppm", &encode_ppm(&pic));
    fs.insert_file("/home/ignore_me.txt", b"not an image");

    state.scan_capture_files(&fs);
    assert_eq!(state.files.len(), 3);
    assert!(state.files.iter().any(|f| f.path == "/home/Pictures/screen_a.png" && f.badge == "PNG"));
    assert!(state.files.iter().any(|f| f.path == "/home/Pictures/screen_b.bmp" && f.badge == "BMP"));
    assert!(state.files.iter().any(|f| f.path == "/home/capture_c.ppm" && f.badge == "PPM"));

    // Load PNG capture via studio_io::decode_image
    state.open_file_path("/home/Pictures/screen_a.png", &fs).unwrap();
    assert_eq!((state.doc.capture.width, state.doc.capture.height), (48, 32));
    assert_eq!(state.doc.capture.get(10, 12), RgbaImage::pack(240, 80, 50, 255));
    assert!(!state.doc.is_demo);

    // Export composited PNG and round-trip decode
    let png_path = state.export_png(&mut fs).unwrap();
    let png_bytes = fs.read_file(&png_path, 4 * 1024 * 1024).unwrap();
    let decoded = decode_image(&png_bytes).unwrap();
    assert_eq!(decoded, state.composite);

    // Also load BMP and PPM cleanly
    state.open_file_path("/home/Pictures/screen_b.bmp", &fs).unwrap();
    assert_eq!((state.doc.capture.width, state.doc.capture.height), (48, 32));
    state.open_file_path("/home/capture_c.ppm", &fs).unwrap();
    assert_eq!((state.doc.capture.width, state.doc.capture.height), (48, 32));
}

#[test]
fn shot_json_lossless_roundtrip_and_utf8_callout_labels() {
    let mut state = AppState::new();
    state.set_backdrop(Backdrop::CyberViolet);
    state.set_padding(40);
    state.set_corner_radius(8);
    state.toggle_window_chrome(); // false
    state.doc.callout_text = String::from("API 키 마스킹 완료 \"v1\"");
    state.apply_or_insert_callout();
    state.commit_drag_annotation(Tool::Redact, 20, 186, 200, 204);

    let json = export_shot_json(&state.doc);
    let mut restored = ShotDoc::new_demo();
    restored.clear_annotations();
    import_shot_json(&json, &mut restored).expect("import_shot_json failed");

    assert_eq!(restored.mockup, state.doc.mockup);
    assert_eq!(restored.annotations, state.doc.annotations);
    assert_eq!(restored.callout_text, state.doc.callout_text);
    assert_eq!(restored.source_name, state.doc.source_name);
    assert_eq!(restored.next_id, state.doc.next_id);
}

#[test]
fn annotated_pdf_14_export_structure_valid() {
    let state = AppState::new();
    let pdf = export_annotated_pdf(&state.doc, &state.composite);
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    assert!(pdf.len() > 1500, "PDF too small: {} bytes", pdf.len());
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/Type /Page"));
    assert!(text.contains("/Subtype /Image"));
    assert!(text.contains("/FlateDecode"));
    assert!(text.contains("ShotCraft"));
}

#[test]
fn semantic_tree_invariants_45plus_controls_and_direct_commands() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);
    assert_eq!(tree.find(NID_APP_CTL).unwrap().label, "ShotCraft Control");

    let interactive_count = tree
        .nodes()
        .iter()
        .filter(|n| (n.states & ST_INTERACTIVE) != 0)
        .count();
    assert!(
        interactive_count >= 45,
        "Expected >= 45 interactive semantic controls, got {interactive_count}"
    );
    assert!(tree.len() <= app_semantic::MAX_NODES);

    // Direct annotation commands on canvas
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("arrow 30 40 140 80")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("step 260 60")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("rect 16 38 188 136")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("highlight 20 144 260 160")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("text 210 120 Verified")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("mosaic 88 162 296 186")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("redact 20 186 240 202")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.annotations.len(), 10);

    // Mockup, tool, color, stroke, callout, filename, undo/redo, exports via semantic acts
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_BACKDROP_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.doc.mockup.backdrop, Backdrop::SunsetRose);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_PADDING_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.doc.mockup.padding, 40);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_RADIUS_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.doc.mockup.corner_radius, 8);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_CHROME_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert!(!state.doc.mockup.window_chrome);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_SHADOW_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert!(!state.doc.mockup.soft_shadow);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_TOOL_BASE + 5, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.doc.active_tool, Tool::Mosaic);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_COLOR_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.doc.color_index, 3);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_STROKE_PLUS, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.doc.stroke_width, 4);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_CALLOUT_TEXT, SemanticAction::SetValue("PII Safe")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_APPLY_CALLOUT, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_FILENAME, SemanticAction::SetValue("demo_out")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_SCAN_FILES, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.files.len() >= 2);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

    // Revalidate tree after state mutations & populated file list
    let tree2 = build_semantic_tree(&state, &l);
    tree2.assert_valid_v3(WIN_W, WIN_H);
    assert_ne!(tree2.find(NID_BACKDROP_BASE + 1).unwrap().states & ST_SELECTED, 0);
    assert_eq!(tree2.find(NID_CHROME_TOGGLE).unwrap().states & ST_CHECKED, 0);

    // Clear & Reset
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_CLEAR_ALL, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.doc.annotations.is_empty());
    assert_eq!(handle_semantic_act(&mut state, &l, &mut fs, NID_RESET_DEMO, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.doc.annotations.len(), 3);
}

#[test]
fn semantic_v3_commands_scroll_adjust_crop_logger_and_schema_sync() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    state.record_startup(10);

    // 1. SetValue fallback on NID_APP_CTL + full command coverage
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::SetValue("arrow 10 20 100 60")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.annotations.len(), 4);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("blur 40 40 120 90")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.annotations.len(), 5);
    assert_eq!(state.doc.annotations.last().unwrap().kind, Tool::Mosaic);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("tool redact")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.active_tool, Tool::Redact);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("color emerald")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.color_index, 3);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("stroke +2")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.stroke_width, 5);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("callout \"Redacted\"")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("backdrop cyber")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.mockup.backdrop, Backdrop::CyberViolet);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("padding 16")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.mockup.padding, 16);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("radius 8")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.mockup.corner_radius, 8);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("chrome off")),
        SemanticOutcome::Ok
    );
    assert!(!state.doc.mockup.window_chrome);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("shadow off")),
        SemanticOutcome::Ok
    );
    assert!(!state.doc.mockup.soft_shadow);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("move dx=10 dy=-5")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("duplicate")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("reorder up")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("select next")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("zoom =150")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.zoom_pct, 150);

    // 2. Scroll and Adjust on sliders, canvas, and scroll areas
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ZOOM_FIT, SemanticAction::Adjust("+25")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.zoom_pct, 175);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_STROKE_PILL, SemanticAction::Adjust("dec")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.stroke_width, 4);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::Scroll("out")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.zoom_pct, 150);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ANN_LIST, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.ann_scroll, 1);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ANN_LIST, SemanticAction::Scroll("top")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.ann_scroll, 0);

    // 3. Crop capture + export PNG/PDF/JSON + scan + open + help/schema/status
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("crop x=20 y=10 w=200 h=140")),
        SemanticOutcome::Ok
    );
    assert_eq!((state.doc.capture.width, state.doc.capture.height), (200, 140));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("filename cropped_shot")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("export.png")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("export.pdf")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("save.json")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("scan")),
        SemanticOutcome::Ok
    );
    assert!(state.files.len() >= 2);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_FILE_LIST, SemanticAction::Scroll("top")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("open 0")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("crop"));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("Schema v3"));
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("cropped_shot"));

    // 4. dispatch_action_logged + bounded & redacted logger contract
    let pre_tree = build_semantic_tree(&state, &l);
    let mut log = core::mem::replace(&mut state.sem_log, SemanticLogger::new("shotcraft"));
    let out = dispatch_action_logged(
        NID_APP_CTL,
        55,
        Some(SemanticAction::SetValue("reset")),
        &mut log,
        2000,
        Some(&pre_tree),
        |nid, act| handle_semantic_act(&mut state, &l, &mut fs, nid, act),
    );
    let domain = core::mem::replace(&mut state.sem_log, log);
    merge_semantic_log(&mut state.sem_log, &domain, 2000);
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(state.sem_log.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(state.sem_log.last().unwrap().target, "ShotCraft Control");
    assert_logger_bounded_and_redacted(&mut state.sem_log);

    // 5. semantic.schema.json bounded <= 8 KiB & synced with schema_json
    let fresh = AppState::new();
    let js = schema_json(&fresh, &l);
    assert!(js.len() <= SCHEMA_JSON_MAX, "shotcraft schema_json exceeded 8 KiB: {}", js.len());
    assert!(js.contains("\"app_id\":\"shotcraft\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(js.contains(&needle), "missing command verb {}", cmd.verb);
    }
    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(disk, js, "checked-in shotcraft/semantic.schema.json must match schema_json()");
}

#[test]
fn write_verified_v06_interop_artifacts() {
    let mut state = AppState::new();
    // Showcase a rich composition containing all starter annotations plus Highlight, Rect, Text, and Redact
    state.commit_drag_annotation(Tool::Rect, 12, 38, 188, 136);
    state.doc.color_index = 1; // Amber Gold
    state.commit_drag_annotation(Tool::Highlight, 18, 144, 266, 160);
    state.doc.color_index = 3; // Emerald
    state.doc.callout_text = String::from("Peak +28%");
    state.commit_drag_annotation(Tool::Text, 240, 42, 240, 42);
    state.commit_drag_annotation(Tool::Redact, 18, 186, 266, 204);

    let png_bytes = encode_png(&state.composite);
    let pdf_bytes = export_annotated_pdf(&state.doc, &state.composite);
    let json_text = export_shot_json(&state.doc);

    assert!(png_bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
    assert!(pdf_bytes.ends_with(b"%%EOF\n"));
    assert!(json_text.contains("\"shotcraft.project\""));

    // Verify round-trip before writing
    let dec = decode_image(&png_bytes).expect("decode_image failed on exported PNG");
    assert_eq!(dec, state.composite);
    let mut rt_doc = ShotDoc::new_demo();
    import_shot_json(&json_text, &mut rt_doc).expect("round-trip JSON failed");
    assert_eq!(rt_doc.annotations, state.doc.annotations);

    // Write verified external-interop artifacts for tools/verify_v06_interop.py
    let dir = Path::new("/tmp/fmos_interop_v06/shotcraft");
    fs::create_dir_all(dir).expect("create /tmp/fmos_interop_v06/shotcraft");
    fs::write(dir.join("annotated.png"), &png_bytes).expect("write annotated.png");
    fs::write(dir.join("annotated.pdf"), &pdf_bytes).expect("write annotated.pdf");
    fs::write(dir.join("project.shot.json"), json_text.as_bytes()).expect("write project.shot.json");
}

#[test]
fn row2_mockup_buttons_widened_non_overlapping_and_in_bounds() {
    let l = layout();
    let mut row2 = Vec::new();
    for &(bg, r) in &l.backdrop_btns {
        if bg != Backdrop::Transparent {
            assert!(r.width() >= 56, "backdrop {:?} too narrow for swatch+label: {}", bg, r.width());
        }
        row2.push(r);
    }
    for &(_, r) in &l.padding_btns { row2.push(r); }
    for &(_, r) in &l.radius_btns { row2.push(r); }
    assert!(l.btn_chrome.width() >= 84, "Chrome checkbox button too narrow: {}", l.btn_chrome.width());
    assert!(l.btn_shadow.width() >= 84, "Shadow checkbox button too narrow: {}", l.btn_shadow.width());
    row2.extend_from_slice(&[l.btn_chrome, l.btn_shadow, l.btn_select_mode]);

    for (i, r) in row2.iter().enumerate() {
        assert!(r.left >= l.mockup_bar.left && r.right <= l.mockup_bar.right, "row2[{i}] out of mockup_bar");
        for other in &row2[(i + 1)..] {
            assert!(r.intersect(*other).is_empty(), "row2 buttons overlap: {r:?} vs {other:?}");
        }
    }
}
