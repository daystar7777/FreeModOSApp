//! Comprehensive host unit & external-interop test suite for PhotoStudio Pro.

use std::env;
use std::fs;
use std::path::Path;

use app_semantic::{Role, SemanticAction, SemanticOutcome, ST_SELECTED};
use studio_io::{decode_image, encode_bmp, encode_png, FsBackend, MemoryFs};

use crate::canvas::{
    composite_pixel, hsv_to_rgb, pack_argb, rgb_to_hsv, unpack_argb, BlendMode, Document,
    FilterKind, Layer, LayerAdjustments, SelectionRect, Tool,
};
use crate::engine::{layout, AdjField, AppState, InspectorTab, WIN_H, WIN_W};
use crate::psd::{packbits_decode_row, packbits_encode_row, read_psd, write_psd, write_psd_with_compression};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, NID_ADJ_INC_BASE, NID_ADJ_RESET, NID_BLEND_MODE,
    NID_CANVAS, NID_EXP_BMP, NID_EXP_PDF, NID_EXP_PNG, NID_FILENAME, NID_FILTER_BASE,
    NID_LAYER_ADD, NID_LAYER_ITEM_BASE, NID_MASK_TOGGLE, NID_OPACITY_MINUS, NID_SAVE_PSD,
    NID_TAB_ADJUST, NID_TAB_LAYERS, NID_UNDO,
};

#[test]
fn psd_packbits_rle_roundtrip() {
    let cases: Vec<Vec<u8>> = vec![
        vec![42u8; 320],
        (0..255u8).collect(),
        vec![1, 1, 1, 1, 2, 3, 4, 5, 5, 5, 5, 5, 6, 7, 7, 8, 9, 9, 9],
        vec![0u8; 1],
        (0..512).map(|i| if (i / 17) % 2 == 0 { 0xAA } else { (i & 0xFF) as u8 }).collect(),
    ];
    for row in cases {
        let mut enc = Vec::new();
        packbits_encode_row(&row, &mut enc);
        let dec = packbits_decode_row(&enc, row.len()).expect("packbits decode failed");
        assert_eq!(dec, row);
    }
}

#[test]
fn psd_multilayer_rle_and_raw_roundtrip_all_blend_modes() {
    let w = 48u32;
    let h = 32u32;
    let mut layers = Vec::new();

    for (i, &mode) in BlendMode::ALL.iter().enumerate() {
        let mut layer = Layer::new(
            (i + 1) as u32,
            format!("Mode_{}", mode.label()),
            w,
            h,
            pack_argb(((i * 31) % 256) as u8, ((i * 67) % 256) as u8, ((i * 97) % 256) as u8, 220),
        );
        layer.blend_mode = mode;
        layer.opacity = ((i as u8) * 12 + 16).min(100);
        layer.visible = i != 2; // Layer 2 hidden
        layer.locked = i == 0;
        // Put varied pixel pattern on row 0..h
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                layer.pixels[idx] = pack_argb(
                    ((x * 5 + i as u32 * 19) & 0xFF) as u8,
                    ((y * 7 + i as u32 * 13) & 0xFF) as u8,
                    (((x + y) * 3) & 0xFF) as u8,
                    if (x + y) % 5 == 0 { 180 } else { 255 },
                );
            }
        }
        // Attach a layer mask on layer 3
        if i == 3 {
            let mut m = vec![255u8; (w * h) as usize];
            for y in 0..h {
                for x in 0..w {
                    m[(y * w + x) as usize] = if x < w / 2 { 255 } else { 64 };
                }
            }
            layer.mask = Some(m);
        }
        layers.push(layer);
    }

    let doc = Document::from_layers(w, h, layers);

    for use_rle in [true, false] {
        let bytes = write_psd_with_compression(&doc, use_rle);
        assert!(bytes.starts_with(b"8BPS"));

        let parsed = read_psd(&bytes).expect("read_psd failed");
        assert_eq!(parsed.width, w);
        assert_eq!(parsed.height, h);
        assert_eq!(parsed.layers.len(), BlendMode::ALL.len());

        for (orig, got) in doc.layers.iter().zip(parsed.layers.iter()) {
            assert_eq!(got.name, orig.name);
            assert_eq!(got.blend_mode, orig.blend_mode);
            assert_eq!(got.visible, orig.visible);
            assert_eq!(got.locked, orig.locked);
            assert!((got.opacity as i16 - orig.opacity as i16).abs() <= 1);
            assert_eq!(got.pixels, orig.pixels);
            assert_eq!(got.mask, orig.mask);
        }
    }
}

#[test]
fn psd_showcase_roundtrip_and_flat_psd_fallback() {
    let doc = Document::new_showcase();
    let bytes = write_psd(&doc);
    let back = read_psd(&bytes).expect("showcase psd roundtrip failed");
    assert_eq!(back.width, doc.width);
    assert_eq!(back.height, doc.height);
    assert_eq!(back.layers.len(), 4);
    assert_eq!(back.layers[0].name, "Sky Gradient");
    assert_eq!(back.layers[1].name, "Mountains");
    assert_eq!(back.layers[2].name, "Glow Orb");
    assert_eq!(back.layers[2].blend_mode, BlendMode::Screen);
    assert_eq!(back.layers[3].name, "Badge Overlay");
    assert!(back.layers[3].mask.is_some());
    assert_eq!(back.composite(), doc.composite());

    // Construct a minimal flat PSD (0 layers, 3-channel RGB merged image raw)
    let mut flat = Vec::new();
    flat.extend_from_slice(b"8BPS");
    flat.extend_from_slice(&1u16.to_be_bytes());
    flat.extend_from_slice(&[0u8; 6]);
    flat.extend_from_slice(&3u16.to_be_bytes()); // RGB 3 channels
    flat.extend_from_slice(&4u32.to_be_bytes()); // H=4
    flat.extend_from_slice(&4u32.to_be_bytes()); // W=4
    flat.extend_from_slice(&8u16.to_be_bytes());
    flat.extend_from_slice(&3u16.to_be_bytes());
    flat.extend_from_slice(&0u32.to_be_bytes()); // Color mode data
    flat.extend_from_slice(&0u32.to_be_bytes()); // Image resources
    flat.extend_from_slice(&0u32.to_be_bytes()); // Layer & mask info = empty
    flat.extend_from_slice(&0u16.to_be_bytes()); // Raw merged image
    flat.extend_from_slice(&[200u8; 16]); // R
    flat.extend_from_slice(&[100u8; 16]); // G
    flat.extend_from_slice(&[50u8; 16]); // B

    let flat_doc = read_psd(&flat).expect("flat psd decode failed");
    assert_eq!(flat_doc.width, 4);
    assert_eq!(flat_doc.height, 4);
    assert_eq!(flat_doc.layers.len(), 1);
    assert_eq!(flat_doc.layers[0].pixels[0], pack_argb(200, 100, 50, 255));
}

#[test]
fn compositor_blend_modes_masks_and_adjustments() {
    // Check blend mode algebra on opaque pixels
    let dst = pack_argb(120, 80, 200, 255);
    assert_eq!(composite_pixel(dst, 200, 100, 50, 255, BlendMode::Normal), pack_argb(200, 100, 50, 255));
    assert_eq!(composite_pixel(dst, 255, 0, 255, 255, BlendMode::Multiply), pack_argb(120, 0, 200, 255));
    assert_eq!(composite_pixel(dst, 0, 255, 0, 255, BlendMode::Screen), pack_argb(120, 255, 200, 255));
    assert_eq!(composite_pixel(dst, 120, 200, 100, 255, BlendMode::Difference), pack_argb(0, 120, 100, 255));
    assert_eq!(composite_pixel(dst, 50, 150, 250, 255, BlendMode::Darken), pack_argb(50, 80, 200, 255));
    assert_eq!(composite_pixel(dst, 50, 150, 250, 255, BlendMode::Lighten), pack_argb(120, 150, 250, 255));

    // Overlay & SoftLight brighten light backdrop and darken dark backdrop
    let ov_dark = BlendMode::Overlay.blend_channel(64, 64);
    let ov_light = BlendMode::Overlay.blend_channel(200, 200);
    assert!(ov_dark < 64);
    assert!(ov_light > 200);
    let sl_dark = BlendMode::SoftLight.blend_channel(128, 32);
    let sl_light = BlendMode::SoftLight.blend_channel(128, 224);
    assert!(sl_dark < 128);
    assert!(sl_light > 128);

    // Layer mask test: left half masked out (0), right half visible (255)
    let mut doc = Document::new_blank(16, 16, pack_argb(10, 20, 30, 255));
    doc.add_layer(Some(String::from("MaskedRed")));
    doc.active_mut().pixels.fill(pack_argb(240, 20, 20, 255));
    let mut mask = vec![255u8; 16 * 16];
    for y in 0..16 {
        for x in 0..8 {
            mask[y * 16 + x] = 0;
        }
    }
    doc.active_mut().mask = Some(mask);
    let comp = doc.composite();
    assert_eq!(comp.get(2, 2), pack_argb(10, 20, 30, 255));
    assert_eq!(comp.get(12, 2), pack_argb(240, 20, 20, 255));

    // Non-destructive adjustments + HSV roundtrip
    let (h, s, v) = rgb_to_hsv(220, 90, 40);
    let (r2, g2, b2) = hsv_to_rgb(h, s, v);
    assert!((r2 as i16 - 220).abs() <= 2);
    assert!((g2 as i16 - 90).abs() <= 2);
    assert!((b2 as i16 - 40).abs() <= 2);

    let adj = LayerAdjustments {
        brightness: 25,
        contrast: 20,
        saturation: -50,
        hue_shift: 120,
        gamma_pct: 150,
    };
    let lut = adj.build_channel_lut();
    let (ar, ag, ab) = adj.apply_rgb_with_lut(200, 60, 60, &lut);
    assert_ne!((ar, ag, ab), (200, 60, 60));
    doc.active_mut().adjustments = adj;
    let comp_adj = doc.composite();
    assert_ne!(comp_adj.get(12, 2), comp.get(12, 2));
}

#[test]
fn tools_brush_eraser_fill_shapes_select_crop_move_and_undo_redo() {
    let mut doc = Document::new_blank(64, 48, pack_argb(10, 10, 10, 255));
    let orig_comp = doc.composite();

    // 1. Brush stroke
    doc.push_undo_active_layer();
    doc.stroke_segment(4, 4, 24, 4, pack_argb(255, 0, 0, 255), 6, true, false);
    assert_eq!(doc.composite().get(14, 4), pack_argb(255, 0, 0, 255));

    // 2. Undo & Redo
    assert!(doc.undo());
    assert_eq!(doc.composite(), orig_comp);
    assert!(doc.redo());
    assert_eq!(doc.composite().get(14, 4), pack_argb(255, 0, 0, 255));

    // 3. Selection restricts flood fill
    doc.selection = Some(SelectionRect { x: 30, y: 10, w: 12, h: 12 });
    assert!(doc.flood_fill(35, 15, pack_argb(0, 200, 100, 255), 5));
    assert_eq!(doc.composite().get(35, 15), pack_argb(0, 200, 100, 255));
    assert_eq!(doc.composite().get(28, 15), pack_argb(10, 10, 10, 255)); // outside selection untouched!

    // 4. Shapes (rect, ellipse, line)
    doc.selection = None;
    assert!(doc.draw_rect_shape(2, 20, 18, 36, pack_argb(50, 100, 250, 255), true, 2));
    assert_eq!(doc.composite().get(10, 28), pack_argb(50, 100, 250, 255));
    assert!(doc.draw_ellipse_shape(24, 20, 44, 40, pack_argb(250, 200, 40, 255), true, 2));
    assert_eq!(doc.composite().get(34, 30), pack_argb(250, 200, 40, 255));
    assert!(doc.draw_line_shape(0, 45, 60, 45, pack_argb(255, 255, 255, 255), 2, true));
    assert_eq!(doc.composite().get(30, 45), pack_argb(255, 255, 255, 255));

    // 5. Eraser on layer mask
    doc.add_layer(Some(String::from("Overlay")));
    doc.active_mut().pixels.fill(pack_argb(255, 255, 0, 255));
    doc.toggle_or_add_mask();
    assert!(doc.editing_mask);
    doc.push_undo_active_layer();
    doc.stroke_segment(10, 28, 10, 28, pack_argb(0, 0, 0, 255), 8, true, true);
    assert_eq!(doc.active().mask.as_ref().unwrap()[28 * 64 + 10], 0);
    // Underlying blue rect shows through erased mask hole!
    assert_eq!(doc.composite().get(10, 28), pack_argb(50, 100, 250, 255));

    // 6. Move layer offset
    doc.editing_mask = false;
    doc.push_undo_active_layer();
    assert!(doc.offset_active_layer(5, 3));
    assert_eq!(unpack_argb(doc.active().pixels[0]).3, 0);

    // 7. Crop to selection + Undo restores original dimensions
    doc.selection = Some(SelectionRect { x: 8, y: 6, w: 32, h: 24 });
    assert!(doc.crop_to_selection());
    assert_eq!((doc.width, doc.height), (32, 24));
    assert!(doc.undo());
    assert_eq!((doc.width, doc.height), (64, 48));

    // 8. Merge down & Flatten
    let before_layers = doc.layers.len();
    assert!(doc.merge_down());
    assert_eq!(doc.layers.len(), before_layers - 1);
}

#[test]
fn filters_all_kernels_and_geometry_with_undo() {
    let mut doc = Document::new_showcase();
    doc.active_layer = 0; // Sky Gradient (opaque vibrant layer)
    let baseline = doc.active().pixels.clone();

    let pixel_filters = [
        FilterKind::GaussianBlur3,
        FilterKind::GaussianBlur5,
        FilterKind::Sharpen,
        FilterKind::Emboss,
        FilterKind::EdgeDetect,
        FilterKind::Grayscale,
        FilterKind::Sepia,
        FilterKind::Invert,
        FilterKind::AutoLevels,
    ];
    for f in pixel_filters {
        assert!(doc.apply_filter(f), "filter {:?} failed", f);
        assert_ne!(doc.active().pixels, baseline, "filter {:?} produced no change", f);
        assert!(doc.undo(), "undo failed after {:?}", f);
        assert_eq!(doc.active().pixels, baseline, "undo mismatch after {:?}", f);
    }

    // Geometry transforms
    let (ow, oh) = (doc.width, doc.height);
    assert!(doc.apply_filter(FilterKind::FlipH));
    assert!(doc.apply_filter(FilterKind::FlipV));
    assert!(doc.apply_filter(FilterKind::Rotate90Cw));
    assert_eq!((doc.width, doc.height), (oh, ow));
    assert!(doc.undo());
    assert_eq!((doc.width, doc.height), (ow, oh));
}

#[test]
fn png_bmp_pdf_psd_io_roundtrip_via_memory_fs() {
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    state.set_filename("studio_test.psd");

    let psd_path = state.save_psd(&mut fs).expect("save_psd");
    let png_path = state.export_png(&mut fs).expect("export_png");
    let bmp_path = state.export_bmp(&mut fs).expect("export_bmp");
    let pdf_path = state.export_pdf(&mut fs).expect("export_pdf");

    assert_eq!(psd_path, "/home/studio_test.psd");
    assert_eq!(png_path, "/home/studio_test.png");
    assert_eq!(bmp_path, "/home/studio_test.bmp");
    assert_eq!(pdf_path, "/home/studio_test.pdf");
    assert!(state.home_files.len() >= 3); // psd, png, bmp listed

    // PNG exact roundtrip
    let png_bytes = fs.read_file(&png_path, 4 * 1024 * 1024).unwrap();
    let dec_png = decode_image(&png_bytes).expect("decode_png");
    assert_eq!(dec_png, state.composite);

    // BMP dimensions & RGB roundtrip
    let bmp_bytes = fs.read_file(&bmp_path, 4 * 1024 * 1024).unwrap();
    let dec_bmp = decode_image(&bmp_bytes).expect("decode_bmp");
    assert_eq!((dec_bmp.width, dec_bmp.height), (state.doc.width, state.doc.height));

    // PDF valid 1.4 header & EOF
    let pdf_bytes = fs.read_file(&pdf_path, 4 * 1024 * 1024).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
    assert!(pdf_bytes.ends_with(b"%%EOF\n"));

    // Reopen saved PSD from MemoryFs
    let orig_comp = state.composite.clone();
    state.new_blank_doc();
    assert_eq!(state.doc.layers.len(), 1);
    state.open_path(&psd_path, &fs).expect("open saved psd");
    assert_eq!(state.doc.layers.len(), 4);
    assert_eq!(state.composite, orig_comp);

    // Reopen saved PNG from MemoryFs
    state.open_path(&png_path, &fs).expect("open saved png");
    assert_eq!(state.doc.layers.len(), 1);
    assert_eq!(state.composite, orig_comp);
}

#[test]
fn semantic_tree_invariants_and_agentic_workflow() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    // Validate tree on Layers tab
    let tree_layers = build_semantic_tree(&state, &l);
    tree_layers.assert_valid(WIN_W, WIN_H);
    assert!(tree_layers.len() <= 96);
    assert_eq!(tree_layers.find(NID_CANVAS).unwrap().role, Role::Document);
    assert_eq!(tree_layers.find(NID_FILENAME).unwrap().role, Role::Textbox);

    // Add a layer, change blend mode, step opacity, toggle mask
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_LAYER_ADD, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.layers.len(), 5);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_BLEND_MODE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.active().blend_mode, BlendMode::Multiply);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_OPACITY_MINUS, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.active().opacity, 90);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_MASK_TOGGLE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(state.doc.active().mask.is_some());

    // Toggle visibility of top layer via ListItem Toggle
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_LAYER_ITEM_BASE, SemanticAction::Toggle),
        SemanticOutcome::Ok
    );
    assert!(!state.doc.active().visible);
    // Re-show it
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_LAYER_ITEM_BASE, SemanticAction::Toggle),
        SemanticOutcome::Ok
    );
    assert!(state.doc.active().visible);

    // Paint primitives via NID_CANVAS SetValue
    state.doc.editing_mask = false;
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("color #FF3366")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("rect 10,10,40,30")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CANVAS, SemanticAction::SetValue("brush 20,20,60,60")),
        SemanticOutcome::Ok
    );

    // Apply a filter & undo via semantic IDs
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_FILTER_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_UNDO, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Switch to Adjust & Files tab and validate semantic tree
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_ADJUST, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(state.inspector_tab, InspectorTab::AdjustFiles);
    let tree_adj = build_semantic_tree(&state, &l);
    tree_adj.assert_valid(WIN_W, WIN_H);
    assert!(tree_adj.len() <= 96);
    assert_ne!(tree_adj.find(NID_TAB_ADJUST).unwrap().states & ST_SELECTED, 0);

    // Step Brightness + and reset
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ADJ_INC_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.doc.active().adjustments.brightness, 10);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ADJ_RESET, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(state.doc.active().adjustments.is_identity());

    // Set filename & save PSD, PNG, BMP, PDF
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_FILENAME, SemanticAction::SetValue("agent_art.psd")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.filename, "agent_art.psd");
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_SAVE_PSD, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PNG, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_BMP, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PDF, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(fs.read_file("/home/agent_art.psd", 4 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_art.png", 4 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_art.bmp", 4 * 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/agent_art.pdf", 4 * 1024 * 1024).is_ok());

    // Switch back to Layers tab & verify adjustment node returns NotFound when hidden
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TAB_LAYERS, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ADJ_RESET, SemanticAction::Invoke),
        SemanticOutcome::NotFound
    );
    let _ = (Tool::Brush, AdjField::Gamma);
}

#[test]
fn export_interop_samples_for_external_validation() {
    let state = AppState::new();
    let psd_bytes = write_psd(&state.doc);
    let png_bytes = encode_png(&state.composite);
    let bmp_bytes = encode_bmp(&state.composite);
    let pdf_bytes = state.build_pdf_bytes();

    assert!(psd_bytes.starts_with(b"8BPS"));
    assert!(png_bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
    assert!(bmp_bytes.starts_with(b"BM"));
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));

    if env::var("FMOS_DUMP_INTEROP").as_deref() == Ok("1") {
        let dir = Path::new("/tmp/fmos_interop_photostudio");
        fs::create_dir_all(dir).expect("create interop dir");
        fs::write(dir.join("sample.psd"), &psd_bytes).expect("write sample.psd");
        fs::write(dir.join("sample.png"), &png_bytes).expect("write sample.png");
        fs::write(dir.join("sample.bmp"), &bmp_bytes).expect("write sample.bmp");
        fs::write(dir.join("sample.pdf"), &pdf_bytes).expect("write sample.pdf");

        // Also dump an 8-blend-mode PSD to verify every PSD blend key in psd-tools
        let mut mode_layers = Vec::new();
        for (i, &mode) in BlendMode::ALL.iter().enumerate() {
            let mut l = Layer::new(
                (i + 1) as u32,
                format!("Blend_{}", mode.label()),
                64,
                48,
                pack_argb(((i * 31 + 40) % 256) as u8, ((i * 53 + 60) % 256) as u8, ((i * 71 + 80) % 256) as u8, 220),
            );
            l.blend_mode = mode;
            l.opacity = 85;
            l.visible = i != 5; // Test hidden layer flag on Difference
            mode_layers.push(l);
        }
        let modes_doc = Document::from_layers(64, 48, mode_layers);
        fs::write(dir.join("all_modes.psd"), write_psd(&modes_doc)).expect("write all_modes.psd");

        // Also validate decoding externally-generated PIL PNG & JPEG if present!
        let pil_png = dir.join("pil_test.png");
        if pil_png.exists() {
            let raw = fs::read(&pil_png).expect("read pil_test.png");
            let img = decode_image(&raw).expect("Rust decode_image failed on PIL PNG");
            assert_eq!((img.width, img.height), (64, 48));
            assert_eq!(img.get(8, 8), pack_argb(220, 40, 60, 255));
            assert_eq!(img.get(48, 32), pack_argb(30, 180, 240, 255));
        }
        let pil_jpg = dir.join("pil_test.jpg");
        if pil_jpg.exists() {
            let raw = fs::read(&pil_jpg).expect("read pil_test.jpg");
            let img = decode_image(&raw).expect("Rust decode_image failed on PIL JPEG");
            assert_eq!((img.width, img.height), (64, 48));
            // Verify opaque decode and strong crimson vs sky-cyan chromatic separation
            let (r, g, b, a) = unpack_argb(img.get(8, 8));
            assert_eq!(a, 255);
            assert!(
                r > 155 && r > g + 60 && r > b + 50,
                "unexpected JPEG crimson pixel ({r},{g},{b})"
            );
            let (r2, g2, b2, a2) = unpack_argb(img.get(48, 32));
            assert_eq!(a2, 255);
            assert!(
                b2 > 170 && g2 > r2 + 50 && b2 > g2,
                "unexpected JPEG cyan pixel ({r2},{g2},{b2})"
            );
        }
    }
}
