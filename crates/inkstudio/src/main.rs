//! InkStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! digital illustration, inking & manga studio (Clip Studio Paint / Krita style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod model;
mod semantic;
mod showcase;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::InkDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::format;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, encode_png, FsBackend, MemoryFs, RgbaImage};

    use crate::engine::{InkDocument, MAX_UNDO};
    use crate::export::{
        DEFAULT_BMP_PATH, DEFAULT_PDF_PATH, DEFAULT_PNG_PATH, DEFAULT_PROJECT_PATH,
        DEFAULT_SVG_PATH,
    };
    use crate::layout::{hit_ui, screen_to_canvas, UiTarget, CANVAS_RECT, WIN_H, WIN_W};
    use crate::model::{
        blend_pixel, rle_decode, rle_encode, BlendMode, BrushKind, PanelPreset, ScreentonePattern,
        SymmetryMode, CANVAS_H, CANVAS_LEN, CANVAS_W, INK_BLACK, LAYER_COLOR, LAYER_COUNT,
        LAYER_INK, LAYER_PAPER, LAYER_SKETCH, TRANSPARENT,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL,
        NID_BRUSH_BASE, NID_CANVAS, NID_CLEAR_LAYER, NID_EXPORT_BMP, NID_EXPORT_PDF,
        NID_EXPORT_PNG, NID_FLIP_H, NID_IMPORT_PNG, NID_LAYERS_LIST, NID_LAYER_BLEND_BASE,
        NID_LAYER_OPACITY_BASE, NID_LAYER_SEL_BASE, NID_LAYER_VIS_BASE, NID_LOAD, NID_NEW,
        NID_OPACITY_DEC, NID_OPACITY_INC, NID_OPACITY_SLIDER, NID_PANEL_BASE, NID_PATH_INPUT,
        NID_REDO, NID_RELOAD_DEMO, NID_SAVE, NID_SIZE_DEC, NID_SIZE_INC, NID_SIZE_SLIDER,
        NID_STAB_BASE, NID_SWATCH_BASE, NID_SWAP_COLOR, NID_SYM_MIRROR, NID_SYM_OFF,
        NID_SYM_RADIAL, NID_TONE_PATTERN, NID_UNDO,
    };

    #[test]
    fn showcase_initializes_4_rich_layers_and_cached_composite() {
        let mut doc = InkDocument::new();
        assert_eq!(doc.title, "Skyward Ch.01");
        assert_eq!(doc.layers.len(), LAYER_COUNT);
        assert_eq!(doc.layers[LAYER_PAPER].name, "Paper/BG");
        assert_eq!(doc.layers[LAYER_SKETCH].name, "Rough Sketch");
        assert_eq!(doc.layers[LAYER_COLOR].name, "Color & Tone");
        assert_eq!(doc.layers[LAYER_INK].name, "Ink Lineart");
        assert_eq!(doc.active_layer, LAYER_INK);
        assert_eq!(doc.panel_preset, PanelPreset::Action3Panel);
        assert!(doc.is_composite_cached(), "composite must be pre-warmed at startup");

        // All 4 layers must contain rich multi-layer illustration artwork
        assert_eq!(doc.layers[LAYER_PAPER].non_empty_count(), CANVAS_LEN);
        assert!(doc.layers[LAYER_SKETCH].non_empty_count() > 500);
        assert!(doc.layers[LAYER_COLOR].non_empty_count() > 40_000);
        assert!(doc.layers[LAYER_INK].non_empty_count() > 3_500);

        // Composited manga borders must be crisp sumi black on Action 3-Panel boundary
        let comp = doc.composite_pixels();
        assert_eq!(comp.len(), CANVAS_LEN);
        assert_eq!(comp[12 * CANVAS_W + 20], INK_BLACK);
    }

    #[test]
    fn all_six_brush_engines_paint_distinct_expressive_strokes() {
        let mut doc = InkDocument::new();
        doc.new_blank_page();
        doc.set_stabilizer(0);
        doc.set_brush_size(10);
        doc.set_brush_opacity(100);
        doc.set_swatch(8); // Crimson Ink

        // 1. G-Pen: crisp opaque core + tapered anti-aliased edge
        doc.set_brush(BrushKind::GPen);
        doc.draw_direct_stroke(40, 40, 120, 40);
        let mid_px = doc.layers[LAYER_INK].get(80, 40);
        assert_eq!(RgbaImage::unpack(mid_px).3, 255, "G-Pen core must be crisp full ink");

        // 2. Soft Airbrush: smooth radial falloff (center denser than outer halo)
        doc.clear_active_layer();
        doc.set_brush(BrushKind::Airbrush);
        doc.begin_stroke(100, 100, false);
        doc.finish_stroke();
        let a_center = RgbaImage::unpack(doc.layers[LAYER_INK].get(100, 100)).3;
        let a_edge = RgbaImage::unpack(doc.layers[LAYER_INK].get(108, 100)).3;
        assert!(a_center > a_edge && a_edge > 0, "Airbrush must fall off smoothly: center={a_center}, edge={a_edge}");

        // 3. Flat Marker: angled chisel semi-translucent Copic stroke
        doc.clear_active_layer();
        doc.set_brush(BrushKind::Marker);
        doc.begin_stroke(120, 120, false);
        doc.finish_stroke();
        let m_alpha = RgbaImage::unpack(doc.layers[LAYER_INK].get(120, 120)).3;
        assert!(m_alpha > 40 && m_alpha < 210, "Marker should be semi-translucent: alpha={m_alpha}");

        // 4. Watercolor: wet-edge pigment pooling ring stronger than soft interior
        doc.clear_active_layer();
        doc.set_brush(BrushKind::Watercolor);
        doc.set_brush_size(12);
        doc.begin_stroke(150, 150, false);
        doc.finish_stroke();
        let w_center = RgbaImage::unpack(doc.layers[LAYER_INK].get(150, 150)).3;
        let w_ring = RgbaImage::unpack(doc.layers[LAYER_INK].get(161, 150)).3;
        assert!(w_center > 0 && w_ring > w_center, "Watercolor should pool subtly at wet edge: center={w_center}, ring={w_ring}");

        // 5. Screentone: halftone dot & diagonal line patterns leave crisp negative space
        doc.clear_active_layer();
        doc.set_brush(BrushKind::Screentone);
        doc.set_brush_size(14);
        doc.tone_pattern = ScreentonePattern::Dot40;
        doc.begin_stroke(200, 160, false);
        doc.finish_stroke();
        let mut painted = 0usize;
        let mut empty = 0usize;
        for y in 150..=170 {
            for x in 190..=210 {
                if (doc.layers[LAYER_INK].get(x, y) >> 24) > 0 {
                    painted += 1;
                } else {
                    empty += 1;
                }
            }
        }
        assert!(painted > 20 && empty > 50, "Screentone must create halftone pattern (painted={painted}, empty={empty})");

        // Diagonal lines mode also produces crisp patterned tone
        doc.cycle_tone_pattern();
        doc.cycle_tone_pattern();
        assert_eq!(doc.tone_pattern, ScreentonePattern::DiagLines);
        assert!(ScreentonePattern::DiagLines.hit(0, 0));
        assert!(!ScreentonePattern::DiagLines.hit(2, 0));

        // 6. Eraser: cleanly removes painted ink alpha back to transparent
        doc.clear_active_layer();
        doc.set_brush(BrushKind::GPen);
        doc.set_brush_size(8);
        doc.begin_stroke(100, 100, false);
        doc.finish_stroke();
        assert_eq!(RgbaImage::unpack(doc.layers[LAYER_INK].get(100, 100)).3, 255);
        doc.set_brush(BrushKind::Eraser);
        doc.set_brush_size(10);
        doc.begin_stroke(100, 100, false);
        doc.finish_stroke();
        assert_eq!(doc.layers[LAYER_INK].get(100, 100), TRANSPARENT);
    }

    #[test]
    fn stroke_stabilizer_smooths_jittery_input_and_flushes_cleanly() {
        let mut raw_doc = InkDocument::new();
        raw_doc.new_blank_page();
        raw_doc.set_brush(BrushKind::GPen);
        raw_doc.set_brush_size(2);
        raw_doc.set_stabilizer(0);

        let mut stab_doc = InkDocument::new();
        stab_doc.new_blank_page();
        stab_doc.set_brush(BrushKind::GPen);
        stab_doc.set_brush_size(2);
        stab_doc.set_stabilizer(5);

        // Zig-zag noisy horizontal drag
        let pts = [
            (50, 100),
            (60, 118),
            (70, 82),
            (80, 118),
            (90, 82),
            (100, 100),
        ];
        raw_doc.begin_stroke(pts[0].0, pts[0].1, false);
        stab_doc.begin_stroke(pts[0].0, pts[0].1, false);
        for &(x, y) in &pts[1..] {
            raw_doc.continue_stroke(x, y);
            stab_doc.continue_stroke(x, y);
        }
        raw_doc.finish_stroke();
        stab_doc.finish_stroke();

        // Stabilizer=5 dampens the extreme +/-18px spike at y=118 / y=82!
        assert!(
            (raw_doc.layers[LAYER_INK].get(60, 118) >> 24) > 0,
            "raw stroke hits unsmoothed jitter peak"
        );
        assert_eq!(
            stab_doc.layers[LAYER_INK].get(60, 118) >> 24,
            0,
            "stabilizer=5 must smooth out sharp jitter spike"
        );
        // Both strokes reach the final endpoint cleanly
        assert!((stab_doc.layers[LAYER_INK].get(100, 100) >> 24) > 0);
    }

    #[test]
    fn vertical_mirror_and_radial_4way_symmetry_and_flip_h() {
        let mut doc = InkDocument::new();
        doc.new_blank_page();
        doc.set_brush(BrushKind::GPen);
        doc.set_brush_size(4);
        doc.set_stabilizer(0);
        doc.set_swatch(5); // Cobalt Sky

        // Vertical Mirror: (60, 70) -> also paints (339, 70)
        doc.set_symmetry(SymmetryMode::VerticalMirror);
        doc.begin_stroke(60, 70, false);
        doc.finish_stroke();
        let mx = (CANVAS_W as i32 - 1) - 60;
        let my = (CANVAS_H as i32 - 1) - 70;
        assert_ne!(doc.layers[LAYER_INK].get(60, 70), TRANSPARENT);
        assert_ne!(doc.layers[LAYER_INK].get(mx, 70), TRANSPARENT);
        assert_eq!(doc.layers[LAYER_INK].get(60, my), TRANSPARENT);

        // Radial 4-Way: paints all 4 quadrants around center
        doc.clear_active_layer();
        doc.set_symmetry(SymmetryMode::Radial4Way);
        doc.begin_stroke(60, 70, false);
        doc.finish_stroke();
        assert_ne!(doc.layers[LAYER_INK].get(60, 70), TRANSPARENT);
        assert_ne!(doc.layers[LAYER_INK].get(mx, 70), TRANSPARENT);
        assert_ne!(doc.layers[LAYER_INK].get(60, my), TRANSPARENT);
        assert_ne!(doc.layers[LAYER_INK].get(mx, my), TRANSPARENT);

        // Flip Canvas Horizontal (H) mirrors asymmetric stroke and restores on double flip
        doc.clear_active_layer();
        doc.set_symmetry(SymmetryMode::Off);
        doc.begin_stroke(40, 50, false);
        doc.finish_stroke();
        let orig = doc.layers[LAYER_INK].pixels.clone();
        doc.flip_canvas_horizontal();
        assert!(doc.flipped_h);
        assert_eq!(doc.layers[LAYER_INK].get(40, 50), TRANSPARENT);
        assert_ne!(doc.layers[LAYER_INK].get((CANVAS_W as i32 - 1) - 40, 50), TRANSPARENT);
        doc.flip_canvas_horizontal();
        assert!(!doc.flipped_h);
        assert_eq!(doc.layers[LAYER_INK].pixels, orig);
    }

    #[test]
    fn multiply_and_screen_layer_blending_and_manga_panel_presets() {
        // Pure-integer Multiply & Screen blend math checks
        let base = RgbaImage::pack(200, 100, 50, 255);
        let src = RgbaImage::pack(128, 200, 255, 255);
        let mul = blend_pixel(base, src, 100, BlendMode::Multiply);
        let (mr, mg, mb, ma) = RgbaImage::unpack(mul);
        assert_eq!(ma, 255);
        assert!((mr as i32 - 100).abs() <= 1 && (mg as i32 - 78).abs() <= 1 && mb == 50);

        let scr = blend_pixel(base, src, 100, BlendMode::Screen);
        let (sr, sg, sb, sa) = RgbaImage::unpack(scr);
        assert_eq!(sa, 255);
        assert!(sr > 200 && sg > 200 && sb == 255, "Screen must brighten: ({sr},{sg},{sb})");

        // All 4 Manga Panel Presets produce distinct crisp border/gutter layouts
        let mut doc = InkDocument::new();
        let mut hashes = BTreeSet::new();
        for preset in PanelPreset::ALL {
            doc.set_panel_preset(preset);
            let comp = doc.composite_pixels();
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for &px in comp.iter().step_by(7) {
                h ^= px as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            hashes.insert(h);
        }
        assert_eq!(hashes.len(), 4, "all 4 manga panel presets must render distinct gutters/borders");
    }

    #[test]
    fn sixteen_level_undo_redo_and_rle_roundtrip() {
        let mut doc = InkDocument::new();
        // Verify RLE lossless round-trip on rich showcase layers
        for layer in &doc.layers {
            let rle = rle_encode(&layer.pixels);
            assert!(rle.len() < CANVAS_LEN / 2, "RLE should compress showcase layer");
            let back = rle_decode(&rle, CANVAS_LEN);
            assert_eq!(back, layer.pixels);
        }

        doc.new_blank_page();
        doc.set_brush(BrushKind::GPen);
        doc.set_brush_size(4);
        doc.set_stabilizer(0);
        // Perform 20 strokes; undo stack caps at MAX_UNDO = 16
        for i in 0..20i32 {
            doc.begin_stroke(20 + i * 15, 100, false);
            doc.finish_stroke();
        }
        assert_eq!(doc.undo_depth(), MAX_UNDO);
        let after_20 = doc.layers[LAYER_INK].pixels.clone();

        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert!(doc.can_redo());

        let mut redone = 0usize;
        while doc.redo() {
            redone += 1;
        }
        assert_eq!(redone, MAX_UNDO);
        assert_eq!(doc.layers[LAYER_INK].pixels, after_20);
    }

    #[test]
    fn png_bmp_pdf_ink_json_export_and_png_import_via_memory_fs() {
        let mut doc = InkDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Export PNG & decode back identically
        let png_len = doc.export_png_to_fs(&mut fs).unwrap();
        assert!(png_len > 2000);
        let png_raw = fs.read_file(DEFAULT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let dec_png = decode_image(&png_raw).unwrap();
        assert_eq!((dec_png.width, dec_png.height), (CANVAS_W as u32, CANVAS_H as u32));
        assert_eq!(dec_png.pixels, doc.composite_pixels());

        // 2. Export BMP & decode back cleanly
        let bmp_len = doc.export_bmp_to_fs(&mut fs).unwrap();
        assert!(bmp_len > 100_000);
        let bmp_raw = fs.read_file(DEFAULT_BMP_PATH, 4 * 1024 * 1024).unwrap();
        let dec_bmp = decode_image(&bmp_raw).unwrap();
        assert_eq!((dec_bmp.width, dec_bmp.height), (CANVAS_W as u32, CANVAS_H as u32));

        // 3. Export Print-Ready PDF 1.4 Manga Page
        let pdf_len = doc.export_pdf_to_fs(&mut fs).unwrap();
        assert!(pdf_len > 2000);
        let pdf_raw = fs.read_file(DEFAULT_PDF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(pdf_raw.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_raw.ends_with(b"%%EOF\n"));
        let pdf_text = alloc::string::String::from_utf8_lossy(&pdf_raw);
        assert!(pdf_text.contains("/Subtype /Image"));
        assert!(pdf_text.contains("/FlateDecode"));

        // 4. `.ink.json` lossless multi-layer project round-trip
        doc.set_brush(BrushKind::Screentone);
        doc.set_brush_size(9);
        doc.set_brush_opacity(75);
        doc.set_stabilizer(4);
        doc.set_symmetry(SymmetryMode::VerticalMirror);
        doc.set_panel_preset(PanelPreset::FourKomaGrid);
        doc.cycle_layer_blend(LAYER_COLOR); // Normal -> Multiply
        doc.cycle_layer_opacity(LAYER_INK); // 100 -> 25
        let saved_len = doc.save_project_to_fs(&mut fs).unwrap();
        assert!(saved_len > 1000);
        let expected_ink = doc.layers[LAYER_INK].pixels.clone();

        let mut doc2 = InkDocument::new();
        doc2.new_blank_page();
        doc2.file_path = alloc::string::String::from(DEFAULT_PROJECT_PATH);
        doc2.load_project_from_fs(&fs).unwrap();
        assert_eq!(doc2.title, "Skyward Ch.01");
        assert_eq!(doc2.brush, BrushKind::Screentone);
        assert_eq!(doc2.brush_size, 9);
        assert_eq!(doc2.brush_opacity, 75);
        assert_eq!(doc2.stabilizer, 4);
        assert_eq!(doc2.symmetry, SymmetryMode::VerticalMirror);
        assert_eq!(doc2.panel_preset, PanelPreset::FourKomaGrid);
        assert_eq!(doc2.layers[LAYER_COLOR].blend, BlendMode::Multiply);
        assert_eq!(doc2.layers[LAYER_INK].opacity, 25);
        assert_eq!(doc2.layers[LAYER_INK].pixels, expected_ink);

        // 5. PNG Import (including rescaling from smaller PNG to 400x320)
        let small = RgbaImage::new(40, 32, RgbaImage::pack(220, 40, 120, 255)).unwrap();
        let small_png = encode_png(&small);
        fs.write_file("/home/import_test.png", &small_png).unwrap();
        doc2.file_path = alloc::string::String::from("/home/import_test.png");
        doc2.select_layer(LAYER_COLOR);
        doc2.import_png_from_fs(&fs).unwrap();
        assert_eq!(doc2.layers[LAYER_COLOR].get(200, 160), RgbaImage::pack(220, 40, 120, 255));
    }

    #[test]
    fn semantic_tree_invariants_and_full_action_routing() {
        let mut doc = InkDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);

        // Structural validation: unique IDs, non-empty labels, in-bounds 880x580, <= 96 nodes, v3 contract
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree.len() <= 96, "node count {} exceeds 96", tree.len());
        let ctl = tree.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "InkStudio Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(tree.find(NID_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_SIZE_SLIDER).unwrap().role, Role::Slider);
        assert_ne!(tree.find(NID_SIZE_SLIDER).unwrap().states & CAP_ADJUST, 0);
        assert_eq!(tree.find(NID_OPACITY_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_LAYERS_LIST).unwrap().role, Role::ScrollArea);
        assert_ne!(tree.find(NID_LAYERS_LIST).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(
            tree.find(NID_LAYER_SEL_BASE + LAYER_INK as u32).unwrap().parent_id,
            NID_LAYERS_LIST
        );
        let interactive_n = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive_n),
            "interactive count {} must be in 35..=80",
            interactive_n
        );

        // Verify coordinate hit-testing matches semantic rects cleanly
        assert_eq!(hit_ui(CANVAS_RECT.left + 10, CANVAS_RECT.top + 10), Some(UiTarget::Canvas));
        assert_eq!(screen_to_canvas(CANVAS_RECT.left + 10, CANVAS_RECT.top + 15), Some((10, 15)));

        // Exercise semantic actions across toolbar, brushes, stabilizer, symmetry, panels, layers, canvas
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEW, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BRUSH_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.brush, BrushKind::Airbrush);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BRUSH_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.brush, BrushKind::GPen);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SIZE_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.brush_size, 6);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SIZE_DEC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.brush_size, 4);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OPACITY_DEC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.brush_opacity, 85);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OPACITY_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.brush_opacity, 100);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_STAB_BASE + 4, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.stabilizer, 4);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_MIRROR, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.symmetry, SymmetryMode::VerticalMirror);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_RADIAL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.symmetry, SymmetryMode::Radial4Way);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_OFF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.symmetry, SymmetryMode::Off);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TONE_PATTERN, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SWATCH_BASE + 8, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SWAP_COLOR, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SWAP_COLOR, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PANEL_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.panel_preset, PanelPreset::FourKomaGrid);

        // Layer controls via semantic UI
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_SEL_BASE + LAYER_COLOR as u32, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.active_layer, LAYER_COLOR);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_VIS_BASE + LAYER_SKETCH as u32, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.layers[LAYER_SKETCH].visible);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_BLEND_BASE + LAYER_COLOR as u32, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.layers[LAYER_COLOR].blend, BlendMode::Multiply);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_OPACITY_BASE + LAYER_COLOR as u32, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.layers[LAYER_COLOR].opacity, 25);

        // Direct semantic canvas stroke command
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_SEL_BASE + LAYER_INK as u32, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("stroke 30 30 150 90")),
            SemanticOutcome::Ok
        );
        assert!(doc.layers[LAYER_INK].non_empty_count() > 50);

        // Flip, Undo, Redo, Clear, Reload Demo, Exports & Path input
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FLIP_H, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_LAYER, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_DEMO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_BMP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/test_save.ink.json")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Tree fingerprint changes reflect mutations & remains valid v3
        let tree_after = build_semantic_tree(&doc);
        tree_after.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(tree.fingerprint(), tree_after.fingerprint());
    }

    #[test]
    fn semantic_v3_commands_sliders_scroll_svg_export_and_logger_contract() {
        let mut doc = InkDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty());
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        // Sliders Adjust + SetValue
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SIZE_SLIDER, SemanticAction::Adjust("+6")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.brush_size, 10);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OPACITY_SLIDER, SemanticAction::Adjust("-25")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.brush_opacity, 75);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_LAYER_OPACITY_BASE + LAYER_COLOR as u32,
                SemanticAction::Adjust("=50%")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.layers[LAYER_COLOR].opacity, 50);

        // Scroll on NID_LAYERS_LIST and NID_CANVAS
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYERS_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_layer, LAYER_COLOR);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYERS_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_layer, LAYER_INK);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cursor_px, (220, 160));

        // NID_APP_CTL SetValue fallback + Command catalog
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("brush watercolor")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.brush, BrushKind::Watercolor);
        for cmd in [
            "size =12",
            "opacity =80",
            "stabilizer 4",
            "symmetry mirror",
            "tone lines",
            "swatch 8",
            "color #0EA5E9",
            "swap",
            "new",
            "panel 4koma",
            "layer.select color",
            "layer.visible 1 off",
            "layer.blend 2 multiply",
            "layer.opacity 2 75",
            "stroke 20 20 180 120",
            "dot 100 100",
            "flip",
            "undo",
            "redo",
            "layer.clear",
            "demo",
            "path /home/v3_test.ink.json",
            "save",
            "load",
            "export png",
            "export bmp",
            "export pdf",
            "export_svg",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {}",
                cmd
            );
        }

        // Verify exported SVG via MemoryFs
        let svg_raw = fs.read_file(DEFAULT_SVG_PATH, 4 * 1024 * 1024).unwrap();
        let svg_str = core::str::from_utf8(&svg_raw).unwrap();
        assert!(svg_str.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg_str.contains("data:image/png;base64,"));
        assert!(svg_str.contains("<g id=\"manga-panels\""));

        // Invalid commands cleanly return Unsupported
        for bad in ["", "bogus_cmd", "brush laser", "swatch 99", "export gif"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        // Logged dispatch + bounded/redacted semantic logger contract
        let pre_tree = build_semantic_tree(&doc);
        let mut log = SemanticLogger::new("inkstudio");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            99,
            Some(SemanticAction::SetValue("brush gpen")),
            &mut log,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(log.last().unwrap().target, "InkStudio Control");
        assert_logger_bounded_and_redacted(&mut doc.sem_log);

        // Verify schema_json <= 8 KiB, valid, contains every verb, and matches semantic.schema.json
        let fresh = InkDocument::new();
        let js = schema_json(&fresh);
        assert!(js.len() <= SCHEMA_JSON_MAX, "schema too large: {}B", js.len());
        assert!(js.contains("\"app_id\":\"inkstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(js.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, js, "semantic.schema.json must match schema_json()");
    }

    #[test]
    fn layout_rects_do_not_overlap_and_semantic_commands_validate_inputs() {
        let mut doc = InkDocument::new();
        let tree = build_semantic_tree(&doc);
        let nodes = tree.nodes();
        // Verify no two interactive controls overlap each other
        let interactive: alloc::vec::Vec<_> = nodes
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();
        for i in 0..interactive.len() {
            for j in (i + 1)..interactive.len() {
                let a = interactive[i];
                let b = interactive[j];
                let inter = a.rect.intersect(b.rect);
                assert!(
                    inter.is_empty(),
                    "overlapping interactive controls: {} ('{}') {:?} and {} ('{}') {:?}",
                    a.id, a.label, a.rect, b.id, b.label, b.rect
                );
            }
        }

        // Canvas command suite: dot, brush, panel, color, flip, clear, error checks
        assert!(doc.exec_canvas_command("brush marker").is_ok());
        assert_eq!(doc.brush, BrushKind::Marker);
        assert!(doc.exec_canvas_command("color #14B8A6").is_ok());
        assert_eq!(doc.fg_color, 0xFF14_B8A6);
        assert!(doc.exec_canvas_command("panel 2panel").is_ok());
        assert_eq!(doc.panel_preset, PanelPreset::TwoPanelSplit);
        assert!(doc.exec_canvas_command("dot 120 80").is_ok());
        assert!(doc.exec_canvas_command("flip").is_ok());
        assert!(doc.exec_canvas_command("clear").is_ok());
        assert!(doc.exec_canvas_command("stroke 10").is_err());
        assert!(doc.exec_canvas_command("unknown_cmd").is_err());

        // Size & opacity clamping
        doc.set_brush_size(99);
        assert_eq!(doc.brush_size, 24);
        doc.set_brush_size(0);
        assert_eq!(doc.brush_size, 1);
        doc.set_brush_opacity(200);
        assert_eq!(doc.brush_opacity, 100);
        doc.set_brush_opacity(1);
        assert_eq!(doc.brush_opacity, 15);
    }
}
