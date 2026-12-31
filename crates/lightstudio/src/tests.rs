//! Comprehensive host unit & industry-format interop test suite for LightStudio Pro.

use std::fs;
use std::path::Path;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, NID_APP_CTL,
    SCHEMA_JSON_MAX, ST_CHECKED, ST_INTERACTIVE, ST_SELECTED,
};
use studio_io::{decode_image, encode_bmp, encode_png, encode_ppm, FsBackend, MemoryFs, RgbaImage};

use crate::catalog::{CatalogFilter, ColorLabel, Flag, DEMO_H, DEMO_W};
use crate::develop::{
    build_tone_curve_lut, compute_histogram, develop_image, exposure_gain_q12, hsv_to_rgb,
    rgb_to_hsv, BasicSlider, CurvePoint, DevelopSettings, HslBand, Preset,
};
use crate::engine::{layout, AppState, InspectorTab, APPDATA_DIR, WIN_H, WIN_W};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_BASIC_INC_BASE,
    NID_BASIC_SLIDER_BASE, NID_COLOR_LABEL, NID_COPY_SET, NID_CURVE_INC_BASE,
    NID_CURVE_SLIDER_BASE, NID_EXP_BMP, NID_EXP_PDF, NID_EXP_PNG, NID_EXP_PPM, NID_FILES_SCROLL,
    NID_FILMSTRIP_SCROLL, NID_FILM_NEXT, NID_FILM_SLOT_BASE, NID_FILTER_PICKED, NID_FILTER_RATED3,
    NID_FLAG_PICK, NID_FLAG_REJECT, NID_HISTOGRAM, NID_HSL_BAND_BASE, NID_HSL_HUE_INC,
    NID_HSL_HUE_SLIDER, NID_HSL_SAT_INC, NID_HSL_SAT_SLIDER, NID_LOAD_XMP, NID_OPEN_HOME,
    NID_PASTE_SET, NID_PRESET_BASE, NID_REDO, NID_RESET_CURVE_HSL, NID_RESET_DEV, NID_SAVE_ALL_XMP,
    NID_SAVE_XMP, NID_SPLIT_TOGGLE, NID_STAR_BASE, NID_TAB_BASIC, NID_TAB_CURVE_HSL,
    NID_TAB_FILES, NID_UNDO, NID_VIEWPORT,
};
use crate::xmp::{fmt_ev_hundredths, parse_ev_hundredths, read_xmp, write_xmp};

#[test]
fn demo_catalog_has_six_distinct_high_detail_plates() {
    let state = AppState::new();
    assert_eq!(state.photos.len(), 6);
    for p in &state.photos {
        assert_eq!((p.original.width, p.original.height), (DEMO_W, DEMO_H));
        assert_eq!(p.original.pixels.len(), (DEMO_W * DEMO_H) as usize);
        assert!(p.thumbnail.width > 0 && p.thumbnail.height > 0);
        // Every demo plate should have genuine dynamic range (not flat)
        let h = compute_histogram(&p.original);
        let non_zero_bins = h.l_bins.iter().filter(|&&c| c > 0).count();
        assert!(
            non_zero_bins >= 12,
            "plate '{}' lacks tonal detail: {} bins",
            p.title,
            non_zero_bins
        );
    }
    // Verify all 6 plates are visually distinct
    for i in 0..state.photos.len() {
        for j in (i + 1)..state.photos.len() {
            assert_ne!(state.photos[i].original.pixels, state.photos[j].original.pixels);
        }
    }
}

#[test]
fn non_destructive_develop_math_and_original_immutability() {
    let mut state = AppState::new();
    let orig_snapshot = state.active().original.pixels.clone();
    let base_hist = compute_histogram(&state.active().original);

    // 1. Exposure gain fixed-point precision
    assert_eq!(exposure_gain_q12(-200), 1024);
    assert_eq!(exposure_gain_q12(-100), 2048);
    assert_eq!(exposure_gain_q12(0), 4096);
    assert_eq!(exposure_gain_q12(100), 8192);
    assert_eq!(exposure_gain_q12(200), 16384);

    // 2. Positive exposure brightens image; negative exposure darkens image
    state.set_basic_exact(BasicSlider::Exposure, 100);
    assert!(
        state.histogram.mean_luma > base_hist.mean_luma + 15,
        "exposure +1.0 EV should brighten ({} vs {})",
        state.histogram.mean_luma,
        base_hist.mean_luma
    );
    // Original pixels MUST remain bit-for-bit immutable!
    assert_eq!(state.active().original.pixels, orig_snapshot);

    state.set_basic_exact(BasicSlider::Exposure, -100);
    assert!(
        state.histogram.mean_luma + 15 < base_hist.mean_luma,
        "exposure -1.0 EV should darken"
    );

    // 3. White Balance Temperature warm (+) boosts red over blue; cool (-) boosts blue over red
    state.apply_preset(Preset::Reset);
    state.set_basic_exact(BasicSlider::Temperature, 60);
    let warm_r = state.histogram.mean_r;
    let warm_b = state.histogram.mean_b;
    state.set_basic_exact(BasicSlider::Temperature, -60);
    assert!(warm_r > state.histogram.mean_r + 10);
    assert!(state.histogram.mean_b > warm_b + 10);

    // 4. Clarity (local midtone contrast) and Vignette (corner darkening vs center preservation)
    let mut vig_set = DevelopSettings::default();
    vig_set.vignette = -80;
    let flat = RgbaImage::new(64, 64, RgbaImage::pack(180, 180, 180, 255)).unwrap();
    let vig_out = develop_image(&flat, &vig_set);
    let (cr, _, _, _) = RgbaImage::unpack(vig_out.get(32, 32));
    let (er, _, _, _) = RgbaImage::unpack(vig_out.get(0, 0));
    assert!(cr > er + 40, "vignette should darken corners ({er}) relative to center ({cr})");

    let mut clar_set = DevelopSettings::default();
    clar_set.clarity = 80;
    let dev_clar = develop_image(&state.active().original, &clar_set);
    assert_ne!(dev_clar.pixels, state.active().original.pixels);

    // 5. 3-Point Tone Curve LUT lifts shadows, midtones, highlights cleanly
    let mut curve_set = DevelopSettings::default();
    curve_set.curve_shadows = 30;
    curve_set.curve_midtones = 25;
    curve_set.curve_highlights = -20;
    let lut = build_tone_curve_lut(&curve_set);
    assert!(lut[64] > 78, "shadow lift should raise x=64 (got {})", lut[64]);
    assert!(lut[128] > 140, "midtone lift should raise x=128 (got {})", lut[128]);
    assert!(lut[192] < 185, "highlight drop should lower x=192 (got {})", lut[192]);

    // 6. 6-Channel HSL hue & saturation shift targets only the selected color band
    let (h, s, v) = rgb_to_hsv(40, 120, 240);
    let (rr, gg, bb) = hsv_to_rgb(h, s, v);
    assert!((rr as i32 - 40).abs() <= 4 && (gg as i32 - 120).abs() <= 4 && (bb as i32 - 240).abs() <= 4);

    let mut hsl_img = RgbaImage::new(4, 2, RgbaImage::pack(220, 40, 40, 255)).unwrap(); // Red pixel (0 deg)
    hsl_img.set(2, 0, RgbaImage::pack(40, 40, 230, 255)); // Pure Blue pixel (240 deg)
    let mut hsl_set = DevelopSettings::default();
    hsl_set.hsl_sat[HslBand::Blue.index()] = -100; // Desaturate ONLY blue
    let hsl_out = develop_image(&hsl_img, &hsl_set);
    let (r_red, g_red, b_red, _) = RgbaImage::unpack(hsl_out.get(0, 0));
    let (r_blu, g_blu, b_blu, _) = RgbaImage::unpack(hsl_out.get(2, 0));
    assert!(r_red > g_red + 120 && r_red > b_red + 120, "red pixel must stay saturated");
    assert_eq!(r_blu, g_blu);
    assert_eq!(g_blu, b_blu);

    // Original still completely untouched after all tests
    assert_eq!(state.active().original.pixels, orig_snapshot);
}

#[test]
fn presets_bw_monochrome_and_reset_identity() {
    let mut state = AppState::new();
    let orig = state.active().original.clone();

    for preset in Preset::CREATIVE {
        state.apply_preset(preset);
        assert_eq!(state.active().preset_label, preset.label());
        assert!(!state.active().settings.is_identity());
        assert_ne!(state.developed.pixels, orig.pixels);
    }

    // B&W High Contrast must produce strictly monochrome pixels (R == G == B)
    state.apply_preset(Preset::BwHighContrast);
    for &px in &state.developed.pixels {
        let (r, g, b, a) = RgbaImage::unpack(px);
        assert_eq!(a, 255);
        assert_eq!(r, g);
        assert_eq!(g, b);
    }

    // Reset returns bit-for-bit identical developed output to original
    state.apply_preset(Preset::Reset);
    assert!(state.active().settings.is_identity());
    assert_eq!(state.developed.pixels, orig.pixels);
}

#[test]
fn histogram_reflects_develop_changes_and_clipping() {
    let mut state = AppState::new();
    let base = state.histogram.clone();
    let total: u32 = base.l_bins.iter().sum();
    assert_eq!(total, DEMO_W * DEMO_H);

    // Push exposure +2.0 EV + whites +80 -> highlight clipping & mean brightness increase
    state.set_basic_exact(BasicSlider::Exposure, 200);
    state.set_basic_exact(BasicSlider::Whites, 80);
    assert!(state.histogram.mean_luma > base.mean_luma + 35);
    assert!(state.histogram.highlight_clip_pct >= base.highlight_clip_pct);

    // Push exposure -2.0 EV + blacks -80 -> shadow clipping & mean brightness decrease
    state.apply_preset(Preset::Reset);
    state.set_basic_exact(BasicSlider::Exposure, -200);
    state.set_basic_exact(BasicSlider::Blacks, -80);
    assert!(state.histogram.mean_luma + 35 < base.mean_luma);
    assert!(state.histogram.shadow_clip_pct >= base.shadow_clip_pct);
}

#[test]
fn undo_redo_16_level_history_and_copy_paste_settings_across_photos() {
    let mut state = AppState::new();

    // Perform 20 edits to test 16-level undo cap
    for i in 1..=20i16 {
        state.set_basic_exact(BasicSlider::Contrast, i * 4);
    }
    assert_eq!(state.active().undo_stack.len(), 16);
    assert_eq!(state.active().settings.contrast, 80);

    // Undo 3 steps & redo 2 steps
    assert!(state.undo());
    assert_eq!(state.active().settings.contrast, 76);
    assert!(state.undo());
    assert_eq!(state.active().settings.contrast, 72);
    assert!(state.undo());
    assert_eq!(state.active().settings.contrast, 68);
    assert!(state.redo());
    assert_eq!(state.active().settings.contrast, 72);
    assert!(state.redo());
    assert_eq!(state.active().settings.contrast, 76);

    // Apply Golden Hour on photo #0, copy settings, switch to photo #2, paste!
    state.apply_preset(Preset::GoldenHour);
    let golden = state.active().settings;
    state.copy_settings();
    assert_eq!(state.clipboard_settings, Some(golden));

    state.select_photo(2);
    assert!(state.active().settings.is_identity());
    assert!(state.paste_settings());
    assert_eq!(state.active().settings, golden);
    assert_eq!(state.active().preset_label, "Pasted");

    // Undo paste restores photo #2 cleanly
    assert!(state.undo());
    assert!(state.active().settings.is_identity());
}

#[test]
fn catalog_ratings_flags_color_labels_and_filters() {
    let mut state = AppState::new();
    assert_eq!(state.filtered_indices().len(), 6);

    // Switch filter to Picked
    state.set_filter(CatalogFilter::Picked);
    let picked_cnt = state.count_picked();
    assert!(picked_cnt >= 3);
    assert_eq!(state.filtered_indices().len(), picked_cnt);

    // Reject active photo & verify Picked count drops by 1
    state.set_flag(Flag::Rejected);
    assert_eq!(state.count_picked(), picked_cnt - 1);

    // Switch filter to Rated >= 3 and test rating mutation
    state.set_filter(CatalogFilter::All);
    state.select_photo(5); // Monochrome Study starts at 2 stars
    assert_eq!(state.active().rating, 2);
    let r3_before = state.count_rated3();
    state.set_rating(5);
    assert_eq!(state.count_rated3(), r3_before + 1);
    state.set_filter(CatalogFilter::Rated3Plus);
    assert!(state.filtered_indices().contains(&5));

    // Color label cycling covers all 6 states and wraps cleanly
    let start_lbl = state.active().color_label;
    for _ in 0..6 {
        state.cycle_color_label();
    }
    assert_eq!(state.active().color_label, start_lbl);
}

#[test]
fn xmp_sidecar_xml_roundtrip_and_external_adobe_parsing() {
    // Fixed-point EV formatting & parsing without floats
    assert_eq!(fmt_ev_hundredths(0), "0.00");
    assert_eq!(fmt_ev_hundredths(75), "+0.75");
    assert_eq!(fmt_ev_hundredths(-125), "-1.25");
    assert_eq!(parse_ev_hundredths("+0.75"), Some(75));
    assert_eq!(parse_ev_hundredths("-1.25"), Some(-125));
    assert_eq!(parse_ev_hundredths("1.5"), Some(150));

    let mut state = AppState::new();
    let mut s = Preset::VividLandscape.settings();
    s.temperature = 32;
    s.tint = -14;
    s.exposure = 85;
    s.contrast = 28;
    s.highlights = -35;
    s.shadows = 42;
    s.whites = 18;
    s.blacks = -22;
    s.clarity = 30;
    s.vibrance = 25;
    s.saturation = 12;
    s.vignette = -24;
    s.curve_shadows = 12;
    s.curve_midtones = -6;
    s.curve_highlights = 14;
    s.hsl_hue = [10, -12, 8, -16, 14, -8];
    s.hsl_sat = [20, -15, 30, 10, 40, -25];

    state.active_mut().settings = s;
    state.active_mut().rating = 5;
    state.active_mut().flag = Flag::Picked;
    state.active_mut().color_label = ColorLabel::Purple;
    state.active_mut().preset_label = String::from("Vivid Landscape");

    // Round-trip via MemoryFs in /home/.appdata/lightstudio & /home
    let mut fs = MemoryFs::new();
    let saved_path = state.save_active_xmp(&mut fs).expect("save_active_xmp");
    assert!(saved_path.starts_with(APPDATA_DIR));

    let raw_xmp = fs.read_file(&saved_path, 256 * 1024).expect("read appdata xmp");
    let xml_str = std::str::from_utf8(&raw_xmp).unwrap();
    assert!(xml_str.contains("crs:Exposure2012=\"+0.85\""));
    assert!(xml_str.contains("crs:Contrast2012=\"+28\""));
    assert!(xml_str.contains("crs:Temperature=\"6300\""));
    assert!(xml_str.contains("crs:Tint=\"-14\""));
    assert!(xml_str.contains("crs:Highlights2012=\"-35\""));
    assert!(xml_str.contains("crs:Shadows2012=\"+42\""));
    assert!(xml_str.contains("crs:Saturation=\"+12\""));
    assert!(xml_str.contains("crs:Vibrance=\"+25\""));
    assert!(xml_str.contains("xmp:Rating=\"5\""));

    // Reset active photo, then load back from XMP sidecar
    state.apply_preset(Preset::Reset);
    state.set_rating(0);
    state.set_flag(Flag::Unflagged);
    state.load_active_xmp(&fs).expect("load_active_xmp");
    assert_eq!(state.active().settings, s);
    assert_eq!(state.active().rating, 5);
    assert_eq!(state.active().flag, Flag::Picked);
    assert_eq!(state.active().color_label, ColorLabel::Purple);

    // Parse an authentic Adobe Lightroom-style XMP snippet with mixed attrs & child elements
    let adobe_xmp = r#"<?xml version="1.0" encoding="UTF-8"?>
    <x:xmpmeta xmlns:x="adobe:ns:meta/">
      <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
        <rdf:Description rdf:about=""
          xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
          xmlns:xmp="http://ns.adobe.com/xap/1.0/"
          crs:Temperature="6750"
          crs:Tint="+15"
          crs:Exposure2012="-0.50"
          crs:Contrast2012="+33"
          crs:Highlights2012="-40"
          crs:Shadows2012="+55"
          crs:Vibrance="+18"
          crs:Saturation="-10"
          xmp:Rating="4"
          xmp:Label="Blue"/>
      </rdf:RDF>
    </x:xmpmeta>"#;
    let parsed = read_xmp(adobe_xmp).expect("parse Adobe XMP");
    assert_eq!(parsed.settings.kelvin(), 6750);
    assert_eq!(parsed.settings.tint, 15);
    assert_eq!(parsed.settings.exposure, -50);
    assert_eq!(parsed.settings.contrast, 33);
    assert_eq!(parsed.settings.highlights, -40);
    assert_eq!(parsed.settings.shadows, 55);
    assert_eq!(parsed.settings.vibrance, 18);
    assert_eq!(parsed.settings.saturation, -10);
    assert_eq!(parsed.rating, 4);
    assert_eq!(parsed.color_label, ColorLabel::Blue);
}

#[test]
fn home_image_scan_import_with_sidecar_and_png_bmp_ppm_pdf_exports() {
    let mut fs = MemoryFs::new();

    // Put real PNG, BMP, PPM images + a matching .xmp sidecar into /home
    let mut sample_img = RgbaImage::new(64, 48, RgbaImage::pack(40, 120, 210, 255)).unwrap();
    for y in 0..48 {
        for x in 0..64 {
            sample_img.set(x, y, RgbaImage::pack((x * 4) as u8, (y * 5) as u8, 160, 255));
        }
    }
    fs.insert_file("/home/vacation_beach.png", &encode_png(&sample_img));
    fs.insert_file("/home/studio_test.bmp", &encode_bmp(&sample_img));
    fs.insert_file("/home/raw_plate.ppm", &encode_ppm(&sample_img));

    // Matching sidecar for vacation_beach.png
    let mut tmp_state = AppState::new();
    tmp_state.active_mut().settings.exposure = 50;
    tmp_state.active_mut().rating = 4;
    let sidecar_xml = write_xmp(tmp_state.active());
    fs.insert_file("/home/vacation_beach.xmp", sidecar_xml.as_bytes());

    let mut state = AppState::new();
    let imported = state.scan_and_import_home(&fs);
    assert_eq!(imported, 3);
    assert_eq!(state.photos.len(), 9); // 6 built-in + 3 imported

    // Verify vacation_beach auto-loaded its sibling .xmp sidecar!
    let beach = state
        .photos
        .iter()
        .find(|p| p.stem == "vacation_beach")
        .expect("vacation_beach imported");
    assert_eq!(beach.settings.exposure, 50);
    assert_eq!(beach.rating, 4);
    assert!(beach.xmp_synced);

    // Export developed PNG, BMP, PPM and verify each decodes cleanly via studio_io::decode_image
    state.select_photo(0);
    state.apply_preset(Preset::GoldenHour);
    let png_path = state.export_png(&mut fs).expect("export_png");
    let bmp_path = state.export_bmp(&mut fs).expect("export_bmp");
    let ppm_path = state.export_ppm(&mut fs).expect("export_ppm");

    let dec_png = decode_image(&fs.read_file(&png_path, 4 * 1024 * 1024).unwrap()).unwrap();
    let dec_bmp = decode_image(&fs.read_file(&bmp_path, 4 * 1024 * 1024).unwrap()).unwrap();
    let dec_ppm = decode_image(&fs.read_file(&ppm_path, 4 * 1024 * 1024).unwrap()).unwrap();
    assert_eq!(dec_png, state.developed);
    assert_eq!((dec_bmp.width, dec_bmp.height), (DEMO_W, DEMO_H));
    assert_eq!((dec_ppm.width, dec_ppm.height), (DEMO_W, DEMO_H));
    assert_eq!(dec_ppm.pixels, state.developed.pixels);

    // Export multi-photo PDF 1.4 Contact Sheet (9 photos => 2 A4 pages of 2x3 thumbnails!)
    let pdf_path = state.export_contact_sheet_pdf(&mut fs).expect("export_pdf");
    let pdf_bytes = fs.read_file(&pdf_path, 8 * 1024 * 1024).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
    assert!(pdf_bytes.ends_with(b"%%EOF\n"));
    let pdf_lossy = String::from_utf8_lossy(&pdf_bytes);
    assert!(pdf_lossy.contains("/Count 2"));
    assert!(pdf_lossy.contains("/Subtype /Image"));
    assert!(pdf_lossy.contains("/Filter /FlateDecode"));
}

#[test]
fn semantic_tree_invariants_40_plus_controls_and_full_action_dispatch() {
    let l = layout();
    let mut state = AppState::new();
    let mut fs = MemoryFs::new();

    // Validate Basic tab semantic tree: >= 45 interactive controls, <= 96 total, in-bounds
    let tree_basic = build_semantic_tree(&state, &l);
    tree_basic.assert_valid_v3(WIN_W, WIN_H);
    let interactive_basic = tree_basic
        .nodes()
        .iter()
        .filter(|n| (n.states & ST_INTERACTIVE) != 0)
        .count();
    assert!(
        interactive_basic >= 55,
        "Basic tab must expose >= 40 interactive controls (got {})",
        interactive_basic
    );

    // Toggle Before/After Split
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_SPLIT_TOGGLE, SemanticAction::Toggle),
        SemanticOutcome::Ok
    );
    assert!(state.split_compare);
    let t2 = build_semantic_tree(&state, &l);
    assert_ne!(t2.find(NID_SPLIT_TOGGLE).unwrap().states & ST_CHECKED, 0);

    // Adjust Temperature +, Exposure +, Saturation + via semantic actions
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_BASIC_INC_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().settings.temperature, 10);
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_BASIC_INC_BASE + 2, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().settings.exposure, 25);

    // Apply Preset, Undo, Redo, Copy, Next Photo, Paste
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_PRESET_BASE + 3, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().preset_label, "Golden Hour");
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_UNDO, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_REDO, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_COPY_SET, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_FILM_NEXT, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active_idx, 1);
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_PASTE_SET, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().settings, Preset::GoldenHour.settings());

    // Direct viewport command
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_VIEWPORT,
            SemanticAction::SetValue("split=65;rate=5;flag=pick")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.split_pct, 65);
    assert_eq!(state.active().rating, 5);
    assert_eq!(state.active().flag, Flag::Picked);

    // Switch to Curve & HSL tab, validate tree & invoke curve/HSL actions
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_TAB_CURVE_HSL, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(state.inspector_tab, InspectorTab::CurveHsl);
    let tree_curve = build_semantic_tree(&state, &l);
    tree_curve.assert_valid_v3(WIN_W, WIN_H);
    let interactive_curve = tree_curve
        .nodes()
        .iter()
        .filter(|n| (n.states & ST_INTERACTIVE) != 0)
        .count();
    assert!(interactive_curve >= 50);

    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_CURVE_INC_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_HSL_BAND_BASE + 2, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active_hsl_band, HslBand::Green);
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_HSL_HUE_INC, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_HSL_SAT_INC, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_RESET_CURVE_HSL, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Rating, Flags, Color Label, Filter, Filmstrip slot, Reset
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_STAR_BASE + 4, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().rating, 4);
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_FLAG_REJECT, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_FLAG_PICK, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_COLOR_LABEL, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_FILTER_PICKED, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_FILTER_RATED3, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_FILM_SLOT_BASE, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    let t_sel = build_semantic_tree(&state, &l);
    assert_ne!(t_sel.find(NID_FILM_SLOT_BASE).unwrap().states & ST_SELECTED, 0);
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_RESET_DEV, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Files & XMP tab + Save/Load XMP + Export PNG/BMP/PPM/PDF + Open /home
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_SAVE_XMP, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_LOAD_XMP, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_EXP_PNG, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_EXP_BMP, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_EXP_PPM, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_EXP_PDF, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_TAB_FILES, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_SAVE_ALL_XMP, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_OPEN_HOME, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    let tree_files = build_semantic_tree(&state, &l);
    tree_files.assert_valid_v3(WIN_W, WIN_H);

    // Hidden tab control returns NotFound
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_BASIC_INC_BASE, SemanticAction::Invoke),
        SemanticOutcome::NotFound
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_TAB_BASIC, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    let _ = CurvePoint::Midtones;
}

#[test]
fn write_verified_interop_artifacts_for_v05() {
    let mut state = AppState::new();
    // Apply varied presets across the 6 demo photos for a rich 2x3 contact sheet
    state.select_photo(0);
    state.apply_preset(Preset::GoldenHour);
    state.set_basic_exact(BasicSlider::Clarity, 24);
    state.select_photo(1);
    state.apply_preset(Preset::Natural);
    state.select_photo(2);
    state.apply_preset(Preset::CinematicMatte);
    state.select_photo(3);
    state.apply_preset(Preset::VividLandscape);
    state.select_photo(4);
    state.apply_preset(Preset::FilmFade);
    state.select_photo(5);
    state.apply_preset(Preset::BwHighContrast);

    // Return to Photo #0 (Sunset Ridge with Golden Hour + Clarity) as showcase developed PNG & XMP
    state.select_photo(0);
    let png_bytes = encode_png(&state.developed);
    let xmp_text = write_xmp(state.active());
    let pdf_bytes = state.build_contact_sheet_pdf();

    assert!(png_bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
    assert!(xmp_text.contains("<x:xmpmeta"));
    assert!(xmp_text.contains("crs:Exposure2012"));
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
    assert!(pdf_bytes.ends_with(b"%%EOF\n"));

    let out_dir = Path::new("/tmp/fmos_interop_v05/lightstudio");
    fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v05/lightstudio");
    fs::write(out_dir.join("developed.png"), &png_bytes).expect("write developed.png");
    fs::write(out_dir.join("photo.xmp"), xmp_text.as_bytes()).expect("write photo.xmp");
    fs::write(out_dir.join("contact_sheet.pdf"), &pdf_bytes).expect("write contact_sheet.pdf");
}

#[test]
fn semantic_v3_commands_sliders_scroll_and_all_8_actions() {
    let l = layout();
    let mut state = AppState::new();
    let mut fs = MemoryFs::new();

    // Populate /home with files so file scroll & open work cleanly
    let img = RgbaImage::new(32, 24, RgbaImage::pack(80, 140, 200, 255)).unwrap();
    for i in 0..10 {
        fs.insert_file(&format!("/home/sample_{:02}.png", i), &encode_png(&img));
    }

    // Check v3 roles, parent links, and capability bits on Basic tab
    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);
    let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL present");
    assert_eq!(ctl.role, Role::Command);
    assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
    let vp = tree.find(NID_VIEWPORT).expect("NID_VIEWPORT present");
    assert_eq!(vp.role, Role::Canvas);
    assert_ne!(vp.states & (CAP_COMMAND | CAP_SCROLL | CAP_ADJUST), 0);
    let hist = tree.find(NID_HISTOGRAM).expect("NID_HISTOGRAM present");
    assert_eq!(hist.parent_id, NID_VIEWPORT);
    let exp_slider = tree.find(NID_BASIC_SLIDER_BASE + 2).expect("Exposure slider");
    assert_eq!(exp_slider.role, Role::Slider);
    assert_ne!(exp_slider.states & (CAP_ADJUST | CAP_SET_VALUE), 0);
    let film_scroll = tree.find(NID_FILMSTRIP_SCROLL).expect("Filmstrip scrollarea");
    assert_eq!(film_scroll.role, Role::ScrollArea);
    assert_eq!(
        tree.find(NID_FILM_SLOT_BASE).unwrap().parent_id,
        NID_FILMSTRIP_SCROLL
    );

    // 1. Slider Adjust & SetValue (Basic tab)
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_BASIC_SLIDER_BASE + 2,
            SemanticAction::Adjust("+50")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().settings.exposure, 50);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_BASIC_SLIDER_BASE,
            SemanticAction::SetValue("=30")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().settings.temperature, 30);

    // 2. Split toggle Adjust & SetValue + Viewport Adjust & Scroll & Focus
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_SPLIT_TOGGLE,
            SemanticAction::Adjust("70")
        ),
        SemanticOutcome::Ok
    );
    assert!(state.split_compare && state.split_pct == 70);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_VIEWPORT,
            SemanticAction::Adjust("-10")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.split_pct, 60);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_FILMSTRIP_SCROLL,
            SemanticAction::Scroll("next")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active_idx, 1);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_VIEWPORT,
            SemanticAction::Scroll("prev")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active_idx, 0);
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_APP_CTL, SemanticAction::Focus),
        SemanticOutcome::Ok
    );

    // 3. NID_APP_CTL Command + SetValue fallback across full command catalog
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::SetValue("slider contrast =40")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().settings.contrast, 40);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("tab curve")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.inspector_tab, InspectorTab::CurveHsl);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_CURVE_SLIDER_BASE + 1,
            SemanticAction::Adjust("+20")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.active().settings.curve_midtones, 20);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_HSL_HUE_SLIDER,
            SemanticAction::Adjust("+12")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_HSL_SAT_SLIDER,
            SemanticAction::Adjust("-20")
        ),
        SemanticOutcome::Ok
    );

    for cmd in [
        "curve shadows +15",
        "hsl green hue=+10 sat=+25",
        "hsl.reset",
        "preset golden",
        "split 55",
        "photo next",
        "photo 0",
        "rate 5",
        "flag pick",
        "filter picked",
        "filter all",
        "label blue",
        "copy",
        "photo 1",
        "paste",
        "undo",
        "redo",
        "histogram",
        "xmp.save",
        "xmp.save all",
        "xmp.load",
        "export png",
        "export bmp",
        "export ppm",
        "export pdf",
        "tab files",
        "scan",
        "scroll files down",
        "scroll filmstrip bottom",
        "open 0",
        "reset",
        "help",
        "schema",
        "status",
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
            SemanticOutcome::Ok,
            "command {:?} should succeed",
            cmd
        );
    }

    // Verify Files tab scrollarea parent links & Scroll action
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_FILES_SCROLL,
            SemanticAction::Scroll("down")
        ),
        SemanticOutcome::Ok
    );
    assert!(state.file_scroll >= 1);
    let tree_files = build_semantic_tree(&state, &l);
    tree_files.assert_valid_v3(WIN_W, WIN_H);

    // Malformed commands return Unsupported cleanly
    for bad in [
        "",
        "unknown_verb",
        "tab bogus",
        "slider nonexistent +10",
        "slider exposure bogus",
        "curve bogus +5",
        "hsl ultraviolet hue=+5",
        "preset unknown",
        "rate 9",
        "flag maybe",
        "export gif",
        "photo 999",
        "scroll bogus down",
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {:?}",
            bad
        );
    }
}

#[test]
fn semantic_logger_dispatch_bounded_and_redacted() {
    let l = layout();
    let mut state = AppState::new();
    let mut fs = MemoryFs::new();

    // Startup log must be present
    assert!(
        state
            .sem_log
            .entries()
            .iter()
            .any(|e| e.verb == "app.start"),
        "AppState::new() must log app.start"
    );

    let tree = build_semantic_tree(&state, &l);
    let mut dispatch_log = app_semantic::SemanticLogger::new("lightstudio");
    let out = dispatch_action_logged(
        NID_APP_CTL,
        101,
        Some(SemanticAction::SetValue("preset cinematic")),
        &mut dispatch_log,
        1000,
        Some(&tree),
        |nid, act| handle_semantic_act(&mut state, &mut fs, nid, act),
    );
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(state.active().preset_label, "Cinematic Matte");
    assert_eq!(dispatch_log.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(dispatch_log.last().unwrap().verb, "command");
    assert_eq!(dispatch_log.last().unwrap().target, "LightStudio Control");

    crate::semantic::merge_semantic_log(&mut state.sem_log, &dispatch_log);
    assert_logger_bounded_and_redacted(&mut state.sem_log);
}

#[test]
fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
    let l = layout();
    let state = AppState::new();
    let json = schema_json(&state, &l);

    assert!(
        json.len() <= SCHEMA_JSON_MAX,
        "schema_json exceeded 8 KiB: {} bytes",
        json.len()
    );
    assert!(json.contains("\"app_id\":\"lightstudio\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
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
        "checked-in semantic.schema.json must match schema_json(&AppState::new(), &layout())"
    );
}
