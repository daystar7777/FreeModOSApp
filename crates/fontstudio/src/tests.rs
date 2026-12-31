//! Comprehensive host unit & external-interop test suite for FontStudio Pro.

use std::fs;
use std::path::Path;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
    NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE, ST_SELECTED,
};
use studio_io::{decode_image, parse_xml, FsBackend, MemoryFs};

use crate::engine::{
    compute_scaled_dims, fit_ellipsis_with, layout, sample_alpha_bilinear, waterfall_sizes,
    AppState, CategoryFilter, MainTab, PangramPreset, WIN_H, WIN_W,
};
use crate::export::{
    export_css_fontface, export_pdf_specimen, export_png_specimen, export_svg_specimen,
    SpecimenSettings,
};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
    NID_BLOCK_BASE, NID_CAT_BASE, NID_CMP_NEXT, NID_CMP_SWAP, NID_COMPARE_DOC, NID_EXP_CSS,
    NID_EXP_PDF, NID_EXP_PNG, NID_EXP_SVG, NID_FAV_FILTER, NID_FAV_TOGGLE, NID_FILENAME,
    NID_FONT_ITEM_BASE, NID_FONT_LIST, NID_GLYPH_CELL_BASE, NID_GLYPH_DOC, NID_GLYPH_GRID,
    NID_LEAD_INC, NID_META_COV_BASE, NID_PRESET_BASE, NID_PREVIEW_THEME, NID_SAMPLE_TEXT, NID_SCAN,
    NID_SEARCH, NID_SEARCH_CLEAR, NID_SIZE_INC, NID_SLIDER_LEADING, NID_SLIDER_SIZE,
    NID_SLIDER_TRACKING, NID_TAB_COMPARE, NID_TAB_GLYPHS, NID_TAB_METADATA, NID_TAB_WATERFALL,
    NID_TRACK_INC, NID_WATERFALL_DOC,
};
use crate::sfnt::{
    build_synthetic_sfnt, format_html_entity, format_utf8_bytes, parse_sfnt, FontCategory,
    FontFlavor, SyntheticFontSpec, UnicodeBlock,
};

#[test]
fn sfnt_parse_synthetic_ttf_format4_and_glyf_contours() {
    let ttf = build_synthetic_sfnt(&SyntheticFontSpec {
        family: "FreeMod Mono Lab",
        subfamily: "Bold",
        version: "Version 2.500",
        designer: "FreeModOS Foundry",
        license: "MIT License",
        vendor_id: *b"FMOS",
        units_per_em: 2048,
        ascender: 1850,
        descender: -450,
        line_gap: 120,
        weight_class: 700,
        is_monospace: true,
        is_otf: false,
        use_cmap_format12: false,
        ranges: &[(0x0020, 0x007E), (0x00A0, 0x00FF), (0x2500, 0x253F)],
    });

    let parsed = parse_sfnt(&ttf).expect("synthetic TTF should parse cleanly");
    assert_eq!(parsed.flavor, FontFlavor::TrueType);
    assert_eq!(parsed.family, "FreeMod Mono Lab");
    assert_eq!(parsed.subfamily, "Bold");
    assert_eq!(parsed.full_name, "FreeMod Mono Lab Bold");
    assert_eq!(parsed.version, "Version 2.500");
    assert_eq!(parsed.designer, "FreeModOS Foundry");
    assert_eq!(parsed.license, "MIT License");
    assert_eq!(parsed.vendor_id, "FMOS");
    assert_eq!(parsed.units_per_em, 2048);
    assert_eq!(parsed.ascender, 1850);
    assert_eq!(parsed.descender, -450);
    assert_eq!(parsed.line_gap, 120);
    assert_eq!(parsed.weight_class, 700);
    assert!(parsed.is_bold);
    assert!(parsed.is_monospace);
    assert_eq!(parsed.cmap_format, 4);
    assert_eq!(parsed.num_glyphs, 1 + 95 + 96 + 64);
    assert!(parsed.total_glyf_contours > parsed.num_glyphs as u32);
    assert_eq!(parsed.coverage.pct(UnicodeBlock::BasicLatin), 100);
    assert_eq!(parsed.coverage.pct(UnicodeBlock::Latin1), 100);
    assert_eq!(parsed.coverage.count(UnicodeBlock::BoxDrawing), 64);
    assert_eq!(parsed.infer_category("/home/test.ttf"), FontCategory::Mono);

    // Check mapped codepoint -> glyph ID -> real glyf metrics
    let gid_a = parsed.lookup_glyph_id(0x0041).expect("'A' must be mapped");
    assert!(gid_a > 0);
    let detail_a = parsed.glyph_detail(0x0041);
    assert_eq!(detail_a.glyph_id, gid_a);
    assert!(detail_a.advance_width > 0);
    assert!(detail_a.contours >= 1);
    assert!(detail_a.x_max > detail_a.x_min);
    assert!(detail_a.y_max > detail_a.y_min);
}

#[test]
fn sfnt_parse_cmap_format12_multilingual_hangul_cjk_coverage() {
    let ttf = build_synthetic_sfnt(&SyntheticFontSpec {
        family: "Hangul Sans Pro",
        subfamily: "Regular",
        version: "Version 3.100",
        designer: "Seoul Type Lab",
        license: "SIL OFL 1.1",
        vendor_id: *b"KRNT",
        units_per_em: 1000,
        ascender: 880,
        descender: -120,
        line_gap: 180,
        weight_class: 400,
        is_monospace: false,
        is_otf: false,
        use_cmap_format12: true,
        ranges: &[
            (0x0020, 0x007E),
            (0x0391, 0x03C9),
            (0x2190, 0x2220),
            (0x2500, 0x257F),
            (0x4E00, 0x4E4F),
            (0xAC00, 0xAC7F),
            (0x1F600, 0x1F60F),
        ],
    });

    let parsed = parse_sfnt(&ttf).expect("Format 12 TTF must parse");
    assert_eq!(parsed.cmap_format, 12);
    assert!(parsed.lookup_glyph_id('가' as u32).is_some());
    assert!(parsed.lookup_glyph_id('一' as u32).is_some());
    assert!(parsed.lookup_glyph_id(0x1F600).is_some());
    assert_eq!(parsed.coverage.count(UnicodeBlock::BasicLatin), 94);
    assert!(parsed.coverage.count(UnicodeBlock::GreekCyrillic) > 40);
    assert!(parsed.coverage.count(UnicodeBlock::MathSymbols) > 100);
    assert_eq!(parsed.coverage.pct(UnicodeBlock::BoxDrawing), 100);
    assert_eq!(parsed.coverage.count(UnicodeBlock::Hangul), 128);
    assert_eq!(parsed.coverage.count(UnicodeBlock::Cjk), 80);
}

#[test]
fn sfnt_parse_otf_cff_header_and_metadata() {
    let otf = build_synthetic_sfnt(&SyntheticFontSpec {
        family: "Editorial Display",
        subfamily: "ExtraBold",
        version: "Version 1.000",
        designer: "Press Studio",
        license: "MIT",
        vendor_id: *b"PRSS",
        units_per_em: 1000,
        ascender: 910,
        descender: -190,
        line_gap: 50,
        weight_class: 800,
        is_monospace: false,
        is_otf: true,
        use_cmap_format12: false,
        ranges: &[(0x0021, 0x007E)],
    });

    assert_eq!(&otf[0..4], b"OTTO");
    let parsed = parse_sfnt(&otf).expect("OTF CFF binary must parse");
    assert_eq!(parsed.flavor, FontFlavor::OpenTypeCff);
    assert_eq!(parsed.family, "Editorial Display");
    assert_eq!(parsed.weight_class, 800);
    assert_eq!(parsed.total_glyf_contours, 0); // CFF uses CFF outlines, no glyf table
    assert_eq!(parsed.infer_category("/home/editorial.otf"), FontCategory::Display);
}

#[test]
fn sfnt_parse_real_host_system_ttf_if_present() {
    let candidates = [
        "/System/Library/Fonts/Supplemental/Courier New.ttf",
        "/System/Library/Fonts/Monaco.ttf",
        "/System/Library/Fonts/Geneva.ttf",
        "/System/Library/Fonts/NewYork.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    let mut tested = 0usize;
    for path in candidates {
        if !Path::new(path).is_file() {
            continue;
        }
        let raw = fs::read(path).expect("read host ttf");
        let parsed = parse_sfnt(&raw).unwrap_or_else(|e| panic!("failed to parse {}: {}", path, e));
        assert!(!parsed.family.is_empty(), "empty family for {}", path);
        assert!(parsed.units_per_em >= 64, "bad UPM for {}", path);
        assert!(parsed.num_glyphs > 10, "too few glyphs in {}", path);
        assert!(parsed.lookup_glyph_id('A' as u32).is_some(), "'A' missing in {}", path);
        assert!(parsed.coverage.pct(UnicodeBlock::BasicLatin) >= 80, "low Latin coverage in {}", path);
        tested += 1;
    }
    assert!(tested >= 1, "expected at least one real host system .ttf font to be parsed and verified");
}

#[test]
fn sfnt_rejects_corrupt_and_truncated_inputs() {
    assert!(parse_sfnt(&[]).is_err());
    assert!(parse_sfnt(b"NOT_A_FONT_HEADER_123456").is_err());
    // Valid signature but truncated directory
    let mut bad = vec![0u8; 20];
    bad[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    bad[4..6].copy_from_slice(&10u16.to_be_bytes());
    assert!(parse_sfnt(&bad).is_err());
    // Out-of-bounds table offset
    let mut oob = vec![0u8; 28];
    oob[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    oob[4..6].copy_from_slice(&1u16.to_be_bytes());
    oob[12..16].copy_from_slice(b"head");
    oob[20..24].copy_from_slice(&9999u32.to_be_bytes());
    oob[24..28].copy_from_slice(&54u32.to_be_bytes());
    assert!(parse_sfnt(&oob).is_err());
}

#[test]
fn export_pdf_svg_css_png_and_write_interop_artifacts() {
    let state = AppState::new();
    let entry = state.selected_font();
    let mut settings = SpecimenSettings::default();
    settings.sample_text = String::from("다람쥐 헌 쳇바퀴에 타고파 — Quick Brown Fox 0123456789");

    // 1. PDF 1.4 Specimen
    let pdf = export_pdf_specimen(&entry.sfnt, entry.category, &settings);
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    let pdf_str = String::from_utf8_lossy(&pdf);
    assert!(pdf_str.contains("xref"));
    assert!(pdf_str.contains("/Title (FontStudio Pro Specimen"));

    // 2. SVG 1.1 Poster (parsed back via studio_io::parse_xml!)
    let svg = export_svg_specimen(&entry.sfnt, entry.category, &settings);
    let root = parse_xml(&svg).expect("exported SVG must be well-formed XML");
    assert_eq!(root.local(), "svg");
    assert_eq!(root.attr("width"), Some("900"));
    assert!(svg.contains("다람쥐 헌 쳇바퀴에 타고파"));
    assert!(svg.contains(&entry.sfnt.family));

    // 3. CSS @font-face Stylesheet
    let css = export_css_fontface(&entry.sfnt, entry.category, &entry.source_path, &settings);
    assert!(css.contains("@font-face {"));
    assert!(css.contains(&format!("font-family: \"{}\";", entry.sfnt.family)));
    assert!(css.contains("unicode-range:"));
    assert!(css.contains("U+AC00-D7A3"));

    // 4. PNG Specimen (decoded back via studio_io::decode_image!)
    let png = export_png_specimen(&entry.sfnt, entry.category, &settings);
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
    let decoded = decode_image(&png).expect("exported PNG must decode cleanly");
    assert_eq!(decoded.width, 640);
    assert_eq!(decoded.height, 420);
    // Verify non-uniform rendered pixels
    let first = decoded.pixels[0];
    assert!(decoded.pixels.iter().any(|&p| p != first));

    // Write verified external-interop artifacts to /tmp/fmos_interop_v05/fontstudio/
    let out_dir = Path::new("/tmp/fmos_interop_v05/fontstudio");
    fs::create_dir_all(out_dir).expect("create interop artifact dir");
    fs::write(out_dir.join("specimen.pdf"), &pdf).expect("write specimen.pdf");
    fs::write(out_dir.join("specimen.svg"), svg.as_bytes()).expect("write specimen.svg");
    fs::write(out_dir.join("fonts.css"), css.as_bytes()).expect("write fonts.css");
    fs::write(out_dir.join("specimen.png"), &png).expect("write specimen.png");
}

#[test]
fn fs_scan_sys_fonts_and_home_discovers_ttf_and_otf() {
    let mut fs = MemoryFs::new();
    let ttf = build_synthetic_sfnt(&SyntheticFontSpec {
        family: "SysUI Sans",
        subfamily: "Regular",
        version: "Version 1.0",
        designer: "OS Team",
        license: "MIT",
        vendor_id: *b"FMOS",
        units_per_em: 1000,
        ascender: 860,
        descender: -140,
        line_gap: 100,
        weight_class: 400,
        is_monospace: false,
        is_otf: false,
        use_cmap_format12: false,
        ranges: &[(0x0020, 0x007E)],
    });
    let otf = build_synthetic_sfnt(&SyntheticFontSpec {
        family: "Home Serif Pro",
        subfamily: "Regular",
        version: "Version 2.0",
        designer: "Indie Press",
        license: "OFL",
        vendor_id: *b"INDP",
        units_per_em: 2048,
        ascender: 1800,
        descender: -400,
        line_gap: 120,
        weight_class: 400,
        is_monospace: false,
        is_otf: true,
        use_cmap_format12: false,
        ranges: &[(0x0020, 0x007E), (0x00A0, 0x00FF)],
    });
    fs.insert_file("/sys/fonts/sysui.ttf", &ttf);
    fs.insert_file("/home/home_serif.otf", &otf);
    fs.insert_file("/home/not_a_font.txt", b"hello");

    let mut state = AppState::new();
    assert_eq!(state.fonts.len(), 6);
    let found = state.scan_fonts(&fs);
    assert_eq!(found, 2);
    assert_eq!(state.fonts.len(), 8);
    assert_eq!(state.disk_fonts_found, 2);
    assert!(state.fonts.iter().any(|f| f.sfnt.family == "SysUI Sans" && f.category == FontCategory::System));
    assert!(state.fonts.iter().any(|f| f.sfnt.family == "Home Serif Pro" && f.category == FontCategory::Serif));
}

#[test]
fn waterfall_compare_glyphs_filters_and_utf8_html_entities() {
    let mut state = AppState::new();
    // Presets including Korean pangram
    state.apply_preset(PangramPreset::Korean);
    assert!(state.settings.sample_text.contains("다람쥐 헌 쳇바퀴에 타고파"));
    state.apply_preset(PangramPreset::Code);
    assert!(state.settings.sample_text.contains("0O1lI != => {}"));

    // Sliders clamp cleanly
    state.step_size(100);
    assert_eq!(state.settings.base_size_px, 48);
    state.step_size(-100);
    assert_eq!(state.settings.base_size_px, 12);
    state.step_tracking(20);
    assert_eq!(state.settings.tracking_px, 12);
    state.step_leading(200);
    assert_eq!(state.settings.line_height_pct, 220);

    // Search, category, favorites
    state.set_category(CategoryFilter::Mono);
    assert_eq!(state.filtered_indices().len(), 1);
    state.set_category(CategoryFilter::All);
    state.toggle_favorites_filter();
    assert!(state.favorites_only);
    assert!(state.filtered_indices().len() >= 1);
    state.toggle_favorites_filter();
    state.set_search("hangul");
    assert_eq!(state.filtered_indices().len(), 1);
    state.set_search("");

    // Compare A/B swap
    let a0 = state.selected_id;
    let b0 = state.compare_id;
    state.swap_compare_fonts();
    assert_eq!(state.selected_id, b0);
    assert_eq!(state.compare_id, a0);

    // UTF-8 hex & HTML entity verification
    assert_eq!(format_utf8_bytes('A' as u32), "41");
    assert_eq!(format_utf8_bytes('한' as u32), "ED 95 9C");
    assert_eq!(format_html_entity('&' as u32), "&amp; (&#38;)");
    assert_eq!(format_html_entity('한' as u32), "&#xD55C; (&#54620;)");
}

#[test]
fn semantic_tree_all_tabs_36_plus_controls_and_actions() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    // Validate Semantic Control v3 invariants AND >= 36 interactive controls on ALL 4 tabs!
    for tab in [MainTab::Waterfall, MainTab::Compare, MainTab::Glyphs, MainTab::Metadata] {
        state.active_tab = tab;
        if tab == MainTab::Glyphs {
            state.sync_selected_glyph();
        }
        let tree = build_semantic_tree(&state, &l);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let ctl = tree.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        let flist = tree.find(NID_FONT_LIST).unwrap();
        assert_eq!(flist.role, Role::ScrollArea);
        assert_ne!(flist.states & CAP_SCROLL, 0);
        assert_eq!(tree.find(NID_FONT_ITEM_BASE).unwrap().parent_id, NID_FONT_LIST);
        if tab == MainTab::Waterfall {
            assert_eq!(tree.find(NID_SLIDER_SIZE).unwrap().role, Role::Slider);
            assert_ne!(tree.find(NID_SLIDER_TRACKING).unwrap().states & CAP_ADJUST, 0);
            assert_eq!(tree.find(NID_WATERFALL_DOC).unwrap().role, Role::Canvas);
        }
        if tab == MainTab::Glyphs {
            assert_eq!(tree.find(NID_GLYPH_GRID).unwrap().role, Role::ScrollArea);
            assert_eq!(tree.find(NID_GLYPH_CELL_BASE).unwrap().parent_id, NID_GLYPH_GRID);
            assert_eq!(tree.find(NID_GLYPH_DOC).unwrap().role, Role::Canvas);
        }
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive >= 36,
            "Tab {:?} has only {} interactive semantic nodes (need >= 36)",
            tab,
            interactive
        );
    }

    // Exercise semantic actions end-to-end
    state.active_tab = MainTab::Waterfall;
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_PRESET_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(state.settings.sample_text.contains("다람쥐"));
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_SAMPLE_TEXT, SemanticAction::SetValue("Custom Typography 2026")), SemanticOutcome::Ok);
    assert_eq!(state.settings.sample_text, "Custom Typography 2026");
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_SIZE_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.settings.base_size_px, 20);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_TRACK_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.settings.tracking_px, 1);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_LEAD_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.settings.line_height_pct, 150);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_PREVIEW_THEME, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert!(!state.settings.dark_preview);

    // Search + clear + category + favorite + font selection
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_SEARCH, SemanticAction::SetValue("Serif")), SemanticOutcome::Ok);
    assert_eq!(state.filtered_indices().len(), 1);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_SEARCH_CLEAR, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.filtered_indices().len(), 6);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_CAT_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok); // Mono
    assert_eq!(state.category, CategoryFilter::Mono);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_CAT_BASE, SemanticAction::Invoke), SemanticOutcome::Ok); // All
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_FONT_ITEM_BASE + 2, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_FAV_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_FAV_FILTER, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_FAV_FILTER, SemanticAction::Toggle), SemanticOutcome::Ok);

    // Compare tab actions
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_TAB_COMPARE, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_CMP_NEXT, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_CMP_SWAP, SemanticAction::Invoke), SemanticOutcome::Ok);

    // Glyph Inspector tab actions
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_TAB_GLYPHS, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_BLOCK_BASE + 0, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_GLYPH_CELL_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
    let glyph_tree = build_semantic_tree(&state, &l);
    assert_ne!(glyph_tree.find(NID_GLYPH_CELL_BASE + 3).unwrap().states & ST_SELECTED, 0);

    // Metadata tab jump to Hangul block
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_TAB_METADATA, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_META_COV_BASE + 5, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(state.active_tab, MainTab::Glyphs);
    assert_eq!(state.glyph_block, UnicodeBlock::Hangul);

    // Return to Waterfall, set filename, scan & export all 4 formats!
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_TAB_WATERFALL, SemanticAction::Select), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_SCAN, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_FILENAME, SemanticAction::SetValue("qa_font")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_EXP_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_EXP_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_EXP_CSS, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut state, &mut fs, NID_EXP_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);

    assert!(fs.read_file("/home/qa_font.pdf", 1024 * 1024).unwrap().starts_with(b"%PDF-1.4\n"));
    assert!(fs.read_file("/home/qa_font.svg", 1024 * 1024).unwrap().starts_with(b"<?xml"));
    assert!(String::from_utf8(fs.read_file("/home/qa_font.css", 1024 * 1024).unwrap()).unwrap().contains("@font-face"));
    assert!(fs.read_file("/home/qa_font.png", 1024 * 1024).unwrap().starts_with(&[0x89, b'P', b'N', b'G']));
}

#[test]
fn waterfall_scaling_compare_ellipsis_and_bilinear_sampler_invariants() {
    // 1. Waterfall sizes strictly increase monotonically for every stepper base size (12..=48)
    for base in (12..=48).step_by(4) {
        let sizes = waterfall_sizes(base);
        for w in sizes.windows(2) {
            assert!(w[0] < w[1], "waterfall sizes must strictly increase for base={base}: {sizes:?}");
        }
        assert!(sizes.contains(&base), "waterfall must contain base={base}: {sizes:?}");
    }
    assert_eq!(waterfall_sizes(16), [12, 14, 16, 20, 24, 32]);

    // 2. Integer scaled dimensions grow strictly monotonically for 16 -> 20 -> 24 -> 32 -> 48
    let mut prev_h = 0;
    for sz in [16u16, 20, 24, 32, 48] {
        let (dw, dh) = compute_scaled_dims(100, 20, 16, sz);
        assert!(dw >= 100);
        assert!(dh > prev_h, "scaled height must grow for {sz}px: {dh} <= {prev_h}");
        prev_h = dh;
    }

    // 3. Compare card ellipsis strictly bounds strings within inner width (290px) and is UTF-8 safe
    let pangram = PangramPreset::English.text();
    let korean = PangramPreset::Korean.text();
    let measure_20 = |s: &str| (s.chars().count() as i32) * 11;
    let fit_en = fit_ellipsis_with(pangram, 290, measure_20);
    assert!(measure_20(&fit_en) <= 290);
    assert!(fit_en.ends_with(".."));
    let fit_kr = fit_ellipsis_with(korean, 290, |s| (s.chars().count() as i32) * 14);
    assert!((fit_kr.chars().count() as i32) * 14 <= 290);
    assert!(fit_kr.ends_with(".."));

    // 4. Bilinear alpha upscaler preserves solid foreground & empty background and produces smooth transitions
    // 2x2 source: left column white (255), right column black (0)
    let mut buf = vec![0u8; 2 * 2 * 4];
    for y in 0..2 {
        let off = (y * 2) * 4;
        buf[off..off + 3].copy_from_slice(&[255, 255, 255]);
    }
    assert_eq!(sample_alpha_bilinear(&buf, 2, 2, 0, 0, 8, 8, false), 255);
    assert_eq!(sample_alpha_bilinear(&buf, 2, 2, 7, 7, 8, 8, false), 0);
    let mid = sample_alpha_bilinear(&buf, 2, 2, 3, 4, 8, 8, false);
    assert!(mid > 100 && mid < 255, "expected smooth mid transition, got {mid}");
    assert_eq!(sample_alpha_bilinear(&buf, 2, 2, 0, 0, 8, 8, true), 255);
    assert_eq!(sample_alpha_bilinear(&buf, 2, 2, 7, 7, 8, 8, true), 0);
}

#[test]
fn semantic_v3_commands_sliders_kerning_glyphs_canvas_scroll_adjust() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    // 1. NID_APP_CTL Command + SetValue fallback across all fontstudio features
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::SetValue("preview preset=kr theme=light")
        ),
        SemanticOutcome::Ok
    );
    assert!(state.settings.sample_text.contains("다람쥐"));
    assert!(!state.settings.dark_preview);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("size =28")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.settings.base_size_px, 28);

    // Global tracking + optical pair kerning
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("kerning +3")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.settings.tracking_px, 3);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("kerning pair=AV val=-75")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.kerning_pair('A', 'V'), -75);

    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("leading =180")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.settings.line_height_pct, 180);

    // Sliders Adjust + SetValue + Focus
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_SLIDER_SIZE,
            SemanticAction::Adjust("+4")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.settings.base_size_px, 32);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_SLIDER_TRACKING,
            SemanticAction::Adjust("dec")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.settings.tracking_px, 2);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_SLIDER_LEADING,
            SemanticAction::SetValue("160")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.settings.line_height_pct, 160);

    // Canvas Command + Scroll on Waterfall
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_WATERFALL_DOC,
            SemanticAction::Scroll("up")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(state.settings.base_size_px, 36);
    assert_eq!(
        handle_semantic_act(
            &mut state,
            &mut fs,
            NID_WATERFALL_DOC,
            SemanticAction::Command("metrics")
        ),
        SemanticOutcome::Ok
    );
    assert!(state.status.contains("UPM:"));

    // Catalog, Compare, Glyphs, Metrics, Export, Help, Schema, Status
    for cmd in [
        "font.select Mono",
        "font.scroll down",
        "font.scroll top",
        "search serif",
        "search ",
        "category mono",
        "category all",
        "favorite toggle",
        "favorite on",
        "favorite filter",
        "favorite filter",
        "scan",
        "reset_typo",
        "tab compare",
        "compare next",
        "compare swap",
        "compare reset",
        "glyph.block hangul",
        "glyph.page next",
        "glyph.page prev",
        "glyph.select U+0041",
        "metrics U+0042",
        "filename v3_spec",
        "export pdf",
        "export svg",
        "export css",
        "export png",
        "tab metadata",
        "help",
        "schema",
        "status",
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
            SemanticOutcome::Ok,
            "command failed: {cmd}"
        );
    }

    assert!(fs.read_file("/home/v3_spec.pdf", 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/v3_spec.svg", 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/v3_spec.css", 1024 * 1024).is_ok());
    assert!(fs.read_file("/home/v3_spec.png", 1024 * 1024).is_ok());

    // ScrollArea + Canvas Scroll across Compare and Glyphs tabs
    state.active_tab = MainTab::Compare;
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_COMPARE_DOC, SemanticAction::Scroll("next")),
        SemanticOutcome::Ok
    );
    state.active_tab = MainTab::Glyphs;
    state.set_glyph_block(UnicodeBlock::BasicLatin);
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_GLYPH_GRID, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_GLYPH_DOC, SemanticAction::Scroll("prev")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &mut fs, NID_FONT_LIST, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );

    // Malformed commands return Unsupported cleanly
    for bad in ["", "bogus", "tab nope", "category nope", "size bogus", "kerning bogus", "export bmp", "glyph.block mars"] {
        assert_eq!(
            handle_semantic_act(&mut state, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {bad:?}"
        );
    }

    let final_tree = build_semantic_tree(&state, &l);
    final_tree.assert_valid_v3(WIN_W, WIN_H);
}

#[test]
fn semantic_logger_dispatch_bounded_and_redacted() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    let pre_tree = build_semantic_tree(&state, &l);

    let mut log = core::mem::replace(&mut state.sem_log, SemanticLogger::new("fontstudio"));
    let out = dispatch_action_logged(
        NID_APP_CTL,
        55,
        Some(SemanticAction::SetValue("kerning pair=To val=-50")),
        &mut log,
        2000,
        Some(&pre_tree),
        |nid, act| handle_semantic_act(&mut state, &mut fs, nid, act),
    );
    let dom = core::mem::replace(&mut state.sem_log, log);
    merge_semantic_log(&mut state.sem_log, &dom);

    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(state.kerning_pair('T', 'o'), -50);
    assert!(state.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
    assert_logger_bounded_and_redacted(&mut state.sem_log);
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
    assert!(json.contains("\"app_id\":\"fontstudio\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(json.contains(&needle), "schema missing verb {}", cmd.verb);
    }

    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(
        disk, json,
        "checked-in semantic.schema.json must match schema_json(&AppState::new(), &layout())"
    );
}
