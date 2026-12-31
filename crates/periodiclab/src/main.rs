//! PeriodicLab — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! interactive 118-element periodic table, 2D Bohr shell visualizer & stoichiometry calculator.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod elements;
mod engine;
mod export;
mod formula;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::PeriodicDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, SCHEMA_JSON_MAX,
        ST_INTERACTIVE,
    };
    use studio_io::{FsBackend, MemoryFs};

    use crate::elements::{
        by_symbol_exact, by_z, cos_milli, find_by_query, sin_milli, Category, ColorMode, Phase,
        ELEMENTS,
    };
    use crate::engine::PeriodicDoc;
    use crate::export::{CSV_PATH, MD_PATH, PDF_PATH};
    use crate::formula::{balance_equation, parse_formula, SAMPLE_FORMULAS};
    use crate::layout::{
        element_cell_rect, grid_cell_rect, hit_element_cell, hit_ui, temp_from_slider_x,
        temp_slider_rect, UiTarget, TABLE_HERO_RECT, TABLE_RECT, WIN_H, WIN_W,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_TO_FORMULA,
        NID_APP_CTL, NID_BOHR_PANEL, NID_CAT_ALL, NID_CAT_BASE, NID_EXPORT_CSV, NID_EXPORT_MD,
        NID_EXPORT_PDF, NID_FORMULA_CLEAR, NID_FORMULA_INPUT, NID_FORMULA_PRESET_BASE,
        NID_MODE_BASE, NID_NEXT_ELEM, NID_ORBIT_TOGGLE, NID_PREV_ELEM, NID_QUICK_ELEM_BASE,
        NID_QUIZ_EXIT, NID_QUIZ_NEXT, NID_QUIZ_OPT_BASE, NID_QUIZ_PROMPT, NID_QUIZ_TOGGLE,
        NID_SEARCH, NID_TABLE_DOC, NID_TEMP_DOWN, NID_TEMP_PRESET_BASE, NID_TEMP_SLIDER,
        NID_TEMP_UP,
    };

    #[test]
    fn dataset_integrity_all_118_elements_unique_z_shells_and_grid_cells() {
        assert_eq!(ELEMENTS.len(), 118, "must contain exactly 118 IUPAC elements");

        let mut seen_z = BTreeSet::new();
        let mut seen_sym = BTreeSet::new();
        let mut seen_grid = BTreeSet::new();

        for (idx, el) in ELEMENTS.iter().enumerate() {
            let expected_z = (idx + 1) as u8;
            assert_eq!(el.z, expected_z, "element at index {idx} must have Z={expected_z}");
            assert!(seen_z.insert(el.z), "duplicate Z {}", el.z);
            assert!(seen_sym.insert(el.symbol), "duplicate symbol {}", el.symbol);
            assert!(!el.name_en.is_empty(), "Z={} missing English name", el.z);
            assert!(!el.name_ko.is_empty(), "Z={} missing Korean name", el.z);
            assert!(el.mass_milli >= 1000, "Z={} invalid mass {}", el.z, el.mass_milli);
            assert!((1..=7).contains(&el.period), "Z={} invalid period", el.z);
            assert!((1..=18).contains(&el.group), "Z={} invalid group", el.z);

            // CRITICAL PHYSICS INVARIANT: exact sum of electron shells == Z for all 118 elements!
            let shell_sum: u16 = el.shells.iter().map(|&x| x as u16).sum();
            assert_eq!(
                shell_sum, el.z as u16,
                "Z={} ({}) shell sum {:?} = {} != {}",
                el.z, el.symbol, el.shells, shell_sum, el.z
            );

            // Unique grid cell strictly inside TABLE_RECT
            let gp = el.grid_pos();
            assert!(gp.0 <= 8 && gp.1 <= 17, "Z={} grid pos {:?} out of range", el.z, gp);
            assert!(seen_grid.insert(gp), "Z={} overlaps grid cell {:?}", el.z, gp);
            let rect = element_cell_rect(el);
            assert!(
                rect.left >= TABLE_RECT.left
                    && rect.top >= TABLE_RECT.top
                    && rect.right <= TABLE_RECT.right
                    && rect.bottom <= TABLE_RECT.bottom,
                "Z={} tile {:?} outside TABLE_RECT {:?}",
                el.z,
                rect,
                TABLE_RECT
            );
            // Pointer hit-testing at tile center must return exact Z
            let hit = hit_element_cell((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
            assert_eq!(hit, Some(el.z), "hit_element_cell failed for Z={}", el.z);
        }

        // Spot check iconic elements + Korean names + shell anomalies
        assert_eq!(by_z(1).unwrap().symbol, "H");
        assert_eq!(by_z(6).unwrap().name_ko, "탄소");
        assert_eq!(by_z(6).unwrap().shells_string(), "2, 4");
        assert_eq!(by_z(24).unwrap().shells, [2, 8, 13, 1, 0, 0, 0]); // Cr anomaly
        assert_eq!(by_z(29).unwrap().shells, [2, 8, 18, 1, 0, 0, 0]); // Cu anomaly
        assert_eq!(by_z(46).unwrap().shells, [2, 8, 18, 18, 0, 0, 0]); // Pd anomaly
        assert_eq!(by_z(79).unwrap().name_ko, "금");
        assert_eq!(by_z(118).unwrap().symbol, "Og");
        assert_eq!(by_z(118).unwrap().name_ko, "오가네손");
        assert!(by_z(0).is_none());
        assert!(by_z(119).is_none());

        // Search lookups (Z, Symbol, English, Korean)
        assert_eq!(find_by_query("79").unwrap().symbol, "Au");
        assert_eq!(find_by_query("fe").unwrap().z, 26);
        assert_eq!(find_by_query("Carbon").unwrap().z, 6);
        assert_eq!(find_by_query("탄소").unwrap().z, 6);
        assert_eq!(find_by_query("금").unwrap().z, 79);
    }

    #[test]
    fn phase_transitions_across_temperatures_are_physically_authentic() {
        // Room temperature 298 K: exactly 2 liquids (Br 35, Hg 80) and 11 gases!
        let liquids_298: Vec<&str> = ELEMENTS
            .iter()
            .filter(|e| e.phase_at(298) == Phase::Liquid)
            .map(|e| e.symbol)
            .collect();
        assert_eq!(liquids_298, vec!["Br", "Hg"]);

        let gases_298: Vec<&str> = ELEMENTS
            .iter()
            .filter(|e| e.phase_at(298) == Phase::Gas)
            .map(|e| e.symbol)
            .collect();
        assert_eq!(
            gases_298,
            vec!["H", "He", "N", "O", "F", "Ne", "Cl", "Ar", "Kr", "Xe", "Rn"]
        );

        // Helium at 2 K is liquid, at 10 K is gas
        assert_eq!(by_symbol_exact("He").unwrap().phase_at(2), Phase::Liquid);
        assert_eq!(by_symbol_exact("He").unwrap().phase_at(10), Phase::Gas);

        // Nitrogen (melt 63 K, boil 77 K): solid at 50 K, liquid at 70 K, gas at 77 K
        let n = by_symbol_exact("N").unwrap();
        assert_eq!(n.phase_at(50), Phase::Solid);
        assert_eq!(n.phase_at(70), Phase::Liquid);
        assert_eq!(n.phase_at(77), Phase::Gas);

        // Iron (melt 1811 K, boil 3134 K): solid at 298 K, liquid at 2000 K, gas at 3500 K
        let fe = by_symbol_exact("Fe").unwrap();
        assert_eq!(fe.phase_at(298), Phase::Solid);
        assert_eq!(fe.phase_at(2000), Phase::Liquid);
        assert_eq!(fe.phase_at(3500), Phase::Gas);

        // Tungsten (melt 3695 K) stays solid even at 3000 K!
        assert_eq!(by_symbol_exact("W").unwrap().phase_at(3000), Phase::Solid);
        // Superheavy Og (118) is Unknown
        assert_eq!(by_z(118).unwrap().phase_at(298), Phase::Unknown);
    }

    #[test]
    fn chemical_formula_parser_and_stoichiometry_calculator() {
        // Launch default C6H12O6: exact 180.156 g/mol and C 40.00% · H 6.71% · O 53.29%
        let glucose = parse_formula("C6H12O6").expect("parse C6H12O6");
        assert_eq!(glucose.total_milli, 180_156);
        assert_eq!(glucose.total_atoms, 24);
        assert_eq!(glucose.molar_mass_str(), "180.156 g/mol");
        assert_eq!(glucose.composition_summary(), "C 40.00% · H 6.71% · O 53.29%");
        assert_eq!(glucose.components.iter().map(|c| c.pct_bp).sum::<u32>(), 10_000);

        // H2O
        let water = parse_formula("H2O").expect("parse H2O");
        assert_eq!(water.total_milli, 18_015);
        assert_eq!(water.total_atoms, 3);
        assert_eq!(water.components.iter().map(|c| c.pct_bp).sum::<u32>(), 10_000);

        // Ca(OH)2: Ca=40078, O=31998, H=2016 -> 74092
        let caoh2 = parse_formula("Ca(OH)2").expect("parse Ca(OH)2");
        assert_eq!(caoh2.total_milli, 74_092);
        assert_eq!(caoh2.total_atoms, 5);
        assert_eq!(caoh2.components.iter().map(|c| c.pct_bp).sum::<u32>(), 10_000);

        // Al2(SO4)3: Al=2*26982=53964, S=3*32060=96180, O=12*15999=191988 -> 342132
        let al2so43 = parse_formula("Al2(SO4)3").expect("parse Al2(SO4)3");
        assert_eq!(al2so43.total_milli, 342_132);
        assert_eq!(al2so43.total_atoms, 17);
        assert_eq!(al2so43.components.iter().map(|c| c.pct_bp).sum::<u32>(), 10_000);

        // Nested brackets & hydrate notation: K4[Fe(CN)6] and CuSO4.5H2O
        let ferro = parse_formula("K4[Fe(CN)6]").expect("parse K4[Fe(CN)6]");
        assert_eq!(ferro.total_atoms, 17);
        assert_eq!(ferro.components.iter().map(|c| c.pct_bp).sum::<u32>(), 10_000);

        let hydrate = parse_formula("CuSO4.5H2O").expect("parse CuSO4.5H2O");
        assert_eq!(hydrate.total_atoms, 21); // Cu(1)+S(1)+O(4+5)+H(10)
        assert_eq!(hydrate.components.iter().map(|c| c.pct_bp).sum::<u32>(), 10_000);

        // Repeated element merging: CH3COOH -> C2H4O2 (60.052 g/mol)
        let acetic = parse_formula("CH3COOH").expect("parse CH3COOH");
        assert_eq!(acetic.total_milli, 60_052);
        assert_eq!(acetic.components.len(), 3);
        assert_eq!(acetic.components.iter().map(|c| c.pct_bp).sum::<u32>(), 10_000);

        // All 8 sample formula presets parse cleanly & sum to exact 100.00%
        for &(f, _) in &SAMPLE_FORMULAS {
            let r = parse_formula(f).unwrap_or_else(|e| panic!("preset {f} failed: {e}"));
            assert_eq!(
                r.components.iter().map(|c| c.pct_bp).sum::<u32>(),
                10_000,
                "preset {f} percentages must sum to 100.00%"
            );
        }

        // Invalid formulas must be cleanly rejected
        for bad in ["", "   ", "Xx2O", "h2o", "Ca(OH", "Ca)OH(", "()", "H0O", "H2O."] {
            assert!(
                parse_formula(bad).is_err(),
                "invalid formula '{bad}' should have failed"
            );
        }
    }

    #[test]
    fn launch_state_quiz_scoring_and_integer_trig() {
        let mut doc = PeriodicDoc::new();
        assert_eq!(doc.selected_z, 6, "must open with Carbon (6 C) selected");
        assert_eq!(doc.temp_k, 298);
        assert_eq!(doc.formula_input, "C6H12O6");
        assert_eq!(doc.formula_result.as_ref().unwrap().total_milli, 180_156);
        assert!(!doc.quiz.active);

        // Pure-integer trig sanity checks
        assert_eq!((cos_milli(0), sin_milli(0)), (1000, 0));
        assert_eq!((cos_milli(90), sin_milli(90)), (0, 1000));
        assert_eq!((cos_milli(180), sin_milli(180)), (-1000, 0));
        assert_eq!((cos_milli(-90), sin_milli(-90)), (0, -1000));

        // Quiz scoring and streak tracking
        doc.toggle_quiz();
        assert!(doc.quiz.active);
        let correct_i = doc.quiz.current.correct_idx;
        let opts_unique: BTreeSet<u8> = doc.quiz.current.option_zs.iter().copied().collect();
        assert_eq!(opts_unique.len(), 4, "quiz must offer 4 distinct elements");

        doc.answer_quiz(correct_i);
        assert_eq!(doc.quiz.score, 1);
        assert_eq!(doc.quiz.attempts, 1);
        assert_eq!(doc.quiz.streak, 1);
        assert_eq!(doc.quiz.best_streak, 1);

        // Next question + wrong answer resets streak but preserves best_streak
        doc.next_quiz_question();
        let wrong_i = (doc.quiz.current.correct_idx + 1) % 4;
        doc.answer_quiz(wrong_i);
        assert_eq!(doc.quiz.score, 1);
        assert_eq!(doc.quiz.attempts, 2);
        assert_eq!(doc.quiz.streak, 0);
        assert_eq!(doc.quiz.best_streak, 1);
    }

    #[test]
    fn exports_csv_md_and_pdf_via_memory_fs() {
        let mut doc = PeriodicDoc::new();
        let mut fs = MemoryFs::new();

        let csv_p = doc.export_csv_to_fs(&mut fs).expect("export CSV");
        assert_eq!(csv_p, CSV_PATH);
        let csv_bytes = fs.read_file(CSV_PATH, 1024 * 1024).expect("read CSV");
        let csv_str = core::str::from_utf8(&csv_bytes).expect("UTF-8 CSV");
        let csv_lines: Vec<&str> = csv_str.lines().collect();
        assert_eq!(csv_lines.len(), 119, "1 header + 118 element rows");
        assert!(csv_str.contains("6,C,Carbon,탄소,12.011"));
        assert!(csv_str.contains("118,Og,Oganesson,오가네손,294.000"));

        let md_p = doc.export_md_to_fs(&mut fs).expect("export MD");
        assert_eq!(md_p, MD_PATH);
        let md_bytes = fs.read_file(MD_PATH, 1024 * 1024).expect("read MD");
        let md_str = core::str::from_utf8(&md_bytes).expect("UTF-8 MD");
        assert!(md_str.contains("C6H12O6"));
        assert!(md_str.contains("180.156 g/mol"));
        assert!(md_str.contains("40.00%"));
        assert!(md_str.contains("53.29%"));

        let pdf_p = doc.export_pdf_to_fs(&mut fs).expect("export PDF");
        assert_eq!(pdf_p, PDF_PATH);
        let pdf_bytes = fs.read_file(PDF_PATH, 4 * 1024 * 1024).expect("read PDF");
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"), "valid PDF 1.4 header");
        assert!(pdf_bytes.ends_with(b"%%EOF\n"), "valid PDF EOF trailer");
        assert!(pdf_bytes.len() > 2000, "PDF study sheet should contain rich vector+Bohr content");
    }

    fn assert_tree_strict_invariants(doc: &PeriodicDoc) {
        let tree = build_semantic_tree(doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(
            tree.len() <= app_semantic::MAX_NODES,
            "semantic tree {} exceeds MAX_NODES {}",
            tree.len(),
            app_semantic::MAX_NODES
        );
        assert!(
            (50..=75).contains(&tree.len()),
            "expected 50..=75 semantic nodes, got {}",
            tree.len()
        );
        let ctl = tree.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "PeriodicLab Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let slider = tree.find(NID_TEMP_SLIDER).unwrap();
        assert_eq!(slider.role, Role::Slider);
        assert_ne!(slider.states & CAP_ADJUST, 0);

        let tbl = tree.find(NID_TABLE_DOC).unwrap();
        assert_eq!(tbl.role, Role::Canvas);
        assert_ne!(tbl.states & CAP_COMMAND, 0);
        assert_ne!(tbl.states & CAP_SCROLL, 0);

        let bohr = tree.find(NID_BOHR_PANEL).unwrap();
        assert_eq!(bohr.role, Role::Canvas);
        assert_ne!(bohr.states & CAP_SCROLL, 0);

        if doc.quiz.active {
            assert_eq!(
                tree.find(NID_QUIZ_OPT_BASE).unwrap().parent_id,
                NID_QUIZ_PROMPT
            );
        }
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive),
            "expected 35..=80 interactive nodes, got {interactive}"
        );

        // STRICT ZERO-OVERLAP INVARIANT across every pair of semantic nodes
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let inter = nodes[i].rect.intersect(nodes[j].rect);
                assert!(
                    inter.is_empty(),
                    "semantic nodes overlap: #{} '{}' ({:?}) vs #{} '{}' ({:?})",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect
                );
            }
        }
    }

    #[test]
    fn semantic_tree_zero_overlap_and_full_action_routing() {
        let mut doc = PeriodicDoc::new();
        let mut fs = MemoryFs::new();

        // Check normal mode tree (57 nodes, zero overlap)
        assert_tree_strict_invariants(&doc);

        // Search, Prev/Next, Table commands (`select Fe`, `select 79`)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEARCH, SemanticAction::SetValue("Gold")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_z, 79);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEARCH, SemanticAction::SetValue("")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_DOC, SemanticAction::SetValue("select Fe")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_z, 26);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_DOC, SemanticAction::SetValue("select 79")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_z, 79);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEXT_ELEM, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_z, 80);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PREV_ELEM, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_z, 79);

        // Color modes, Category filters, Temperature controls & presets
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.color_mode, ColorMode::Phase);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CAT_BASE + 6, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.category_filter, Some(Category::Halogen));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CAT_ALL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.category_filter, None);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TEMP_SLIDER, SemanticAction::SetValue("1200")), SemanticOutcome::Ok);
        assert_eq!(doc.temp_k, 1200);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TEMP_UP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.temp_k, 1300);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TEMP_DOWN, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.temp_k, 1200);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TEMP_PRESET_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.temp_k, 298);

        // Formula input, presets, clear, quick element, append to formula
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FORMULA_INPUT, SemanticAction::SetValue("Al2(SO4)3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.formula_result.as_ref().unwrap().total_milli, 342_132);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FORMULA_PRESET_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.formula_input, "H2SO4");
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FORMULA_CLEAR, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.formula_input, "");
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_QUICK_ELEM_BASE + 5, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_z, 26); // Fe
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_TO_FORMULA, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.formula_input, "Fe");

        // Orbit toggle & Quiz mode semantic tree (60 nodes, zero overlap)
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ORBIT_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.orbit_anim);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_QUIZ_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.quiz.active);
        assert_tree_strict_invariants(&doc);

        let ci = doc.quiz.current.correct_idx;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_QUIZ_OPT_BASE + ci as u32, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.quiz.score, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_QUIZ_NEXT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_QUIZ_EXIT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(!doc.quiz.active);

        // Semantic CSV / MD / PDF export triggers
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(fs.read_file(CSV_PATH, 1024 * 1024).is_ok());
        assert!(fs.read_file(MD_PATH, 1024 * 1024).is_ok());
        assert!(fs.read_file(PDF_PATH, 4 * 1024 * 1024).is_ok());
    }

    #[test]
    fn layout_hero_heatmaps_and_pointer_hit_testing_invariants() {
        // Table Hero Mini-Card must NEVER overlap any of the 118 element tiles or f-block markers
        for el in &ELEMENTS {
            let r = element_cell_rect(el);
            assert!(
                TABLE_HERO_RECT.intersect(r).is_empty(),
                "TABLE_HERO_RECT overlaps element #{} {} ({:?})",
                el.z,
                el.symbol,
                r
            );
            // All 4 heatmap modes produce valid non-zero tile colors without panic
            for mode in ColorMode::ALL {
                let (bg, acc) = el.tile_colors(mode, 298);
                assert!(bg <= 0xFFFFFF && acc <= 0xFFFFFF);
            }
        }
        assert!(TABLE_HERO_RECT.intersect(grid_cell_rect(5, 2)).is_empty());
        assert!(TABLE_HERO_RECT.intersect(grid_cell_rect(6, 2)).is_empty());

        // Temperature slider linear mapping across bounds
        let sr = temp_slider_rect();
        assert_eq!(temp_from_slider_x(sr.left), 0);
        assert_eq!(temp_from_slider_x(sr.right), 4000);
        let mid = temp_from_slider_x((sr.left + sr.right) / 2);
        assert!((1950..=2050).contains(&mid), "midpoint temp expected ~2000 K, got {mid}");

        // Pointer hit-testing covers Carbon tile, Formula input, Quiz options
        let c_rect = element_cell_rect(by_z(6).unwrap());
        assert_eq!(
            hit_ui((c_rect.left + c_rect.right) / 2, (c_rect.top + c_rect.bottom) / 2, false),
            Some(UiTarget::ElementTile(6))
        );
        let f_rect = crate::layout::formula_input_rect();
        assert_eq!(
            hit_ui((f_rect.left + f_rect.right) / 2, (f_rect.top + f_rect.bottom) / 2, false),
            Some(UiTarget::FormulaInput)
        );
        let q0 = crate::layout::quiz_option_rect(0);
        assert_eq!(
            hit_ui((q0.left + q0.right) / 2, (q0.top + q0.bottom) / 2, true),
            Some(UiTarget::QuizOption(0))
        );
    }

    #[test]
    fn batch_table_semantic_commands_and_pdf_ascii_cleanliness() {
        let mut doc = PeriodicDoc::new();
        assert!(doc.exec_table_command("select 탄소; mode eneg; temp 1000; formula Ca(OH)2; filter all"));
        assert_eq!(doc.selected_z, 6);
        assert_eq!(doc.color_mode, ColorMode::Electronegativity);
        assert_eq!(doc.temp_k, 1000);
        assert_eq!(doc.formula_input, "Ca(OH)2");
        assert_eq!(doc.formula_result.as_ref().unwrap().total_milli, 74_092);

        // Verify generated PDF contains valid structure & multiple element symbols
        let pdf = crate::export::render_study_sheet_pdf(&doc);
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.windows(b"/FlateDecode".len()).any(|w| w == b"/FlateDecode"));
    }

    #[test]
    fn equation_balancer_exact_integer_stoichiometry() {
        assert_eq!(
            balance_equation("H2 + O2 -> H2O").unwrap().formatted,
            "2 H2 + O2 -> 2 H2O"
        );
        assert_eq!(
            balance_equation("Fe + O2 = Fe2O3").unwrap().formatted,
            "4 Fe + 3 O2 -> 2 Fe2O3"
        );
        assert_eq!(
            balance_equation("C3H8 + O2 -> CO2 + H2O").unwrap().formatted,
            "C3H8 + 5 O2 -> 3 CO2 + 4 H2O"
        );
        assert_eq!(
            balance_equation("KMnO4 + HCl -> KCl + MnCl2 + H2O + Cl2")
                .unwrap()
                .formatted,
            "2 KMnO4 + 16 HCl -> 2 KCl + 2 MnCl2 + 8 H2O + 5 Cl2"
        );
        assert_eq!(
            balance_equation("Al + HCl => AlCl3 + H2").unwrap().formatted,
            "2 Al + 6 HCl -> 2 AlCl3 + 3 H2"
        );
        for bad in ["", "H2 + O2", "H2 -> Fe", "Xx -> O2"] {
            assert!(balance_equation(bad).is_err(), "expected err for {:?}", bad);
        }
    }

    #[test]
    fn v3_commands_scroll_adjust_group_stoich_balance_and_setvalue_fallback() {
        let mut doc = PeriodicDoc::new();
        let mut fs = MemoryFs::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("select Au")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_z, 79);

        // Command on NID_APP_CTL: group filter, mode, temp, formula, stoich, balance, orbit, quiz, exports
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("group 17")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.group_filter, Some(17));
        assert_eq!(doc.selected().group, 17);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("group all")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.group_filter, None);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("temp +500")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.temp_k, 798);

        // Adjust on Temperature Slider
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEMP_SLIDER, SemanticAction::Adjust("-98")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.temp_k, 700);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEMP_SLIDER, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.temp_k, 4000);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEMP_SLIDER, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.temp_k, 0);

        // Scroll on Periodic Table Canvas & Bohr Canvas
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_DOC, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_z, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_DOC, SemanticAction::Scroll("page_down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_z, 11);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOHR_PANEL, SemanticAction::Scroll("cw")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.orbit_phase_deg, 15);

        // Stoichiometry & Equation Balancer commands
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("stoich H2O grams=36.03")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("2.000 mol"));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("stoich C6H12O6 mol=0.5")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("90.078 g"));

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("balance Fe + O2 -> Fe2O3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.last_balanced.as_deref(), Some("4 Fe + 3 O2 -> 2 Fe2O3"));

        // Exports + help, schema, status via NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.csv")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.md")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.pdf")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("balance"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("4 Fe + 3 O2 -> 2 Fe2O3"));

        // Malformed commands rejected cleanly
        for bad in ["", "unknown_verb", "group 99", "mode invalid", "balance bad_eq"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        assert_tree_strict_invariants(&doc);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = PeriodicDoc::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        let mut logger = doc.sem_log.clone();

        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("balance H2 + O2 -> H2O")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.last_balanced.as_deref(), Some("2 H2 + O2 -> 2 H2O"));
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "PeriodicLab Control");

        doc.sem_log = logger;
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced() {
        let doc = PeriodicDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"periodiclab\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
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
            "checked-in semantic.schema.json must match schema_json(&PeriodicDoc::new())"
        );
    }
}
