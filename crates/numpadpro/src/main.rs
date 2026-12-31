//! NumPad Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! natural-language calculation, unit, currency, timezone & developer conversion notebook.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod doc;
mod eval;
mod fixed;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = doc::NumPadDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{FsBackend, MemoryFs};

    use crate::doc::{
        NumPadDoc, DEFAULT_JSON_PATH, DEFAULT_MD_PATH, DEFAULT_TXT_PATH, MAX_UNDO, PRESET_COUNT,
        SNIPPET_COUNT,
    };
    use crate::eval::{evaluate_sheet, AnswerKind};
    use crate::fixed::{
        format_q4, parse_decimal_q4, q4_cos_deg, q4_div, q4_mul, q4_pow, q4_sin_deg, q4_sqrt,
        SCALE,
    };
    use crate::layout::{WIN_H, WIN_W};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_ADD_LINE, NID_APP_CTL, NID_CLEAR, NID_COPY_ALL, NID_COPY_SEL, NID_CSS_BASE,
        NID_DEL_LINE, NID_DUP_LINE, NID_EXPORT_MD, NID_EXPORT_TXT, NID_INSERT_SUM,
        NID_LINE_ANS_BASE, NID_LINE_EXPR_BASE, NID_LOAD_JSON, NID_MOVE_DOWN, NID_MOVE_UP,
        NID_PATH_INPUT, NID_PRESET_BASE, NID_REDO, NID_SAVE_JSON, NID_SHEET_SCROLL,
        NID_SNIPPET_BASE, NID_UNDO,
    };

    fn eval_lines(lines: &[&str]) -> alloc::vec::Vec<crate::eval::LineEval> {
        let owned: alloc::vec::Vec<String> = lines.iter().map(|s| String::from(*s)).collect();
        evaluate_sheet(&owned, 16).0
    }

    #[test]
    fn q4_fixed_point_arithmetic_powers_sqrt_and_trig() {
        assert_eq!(parse_decimal_q4("123.4567"), Some(1_234_567));
        assert_eq!(parse_decimal_q4("0.1"), Some(1_000));
        assert_eq!(q4_mul(4_500_000, 11_000), Some(4_950_000)); // 450 * 1.1 = 495 exact
        assert_eq!(q4_div(100_000, 40_000), Some(25_000)); // 10 / 4 = 2.5 exact
        assert_eq!(q4_pow(2 * SCALE, 10 * SCALE), Some(1024 * SCALE)); // 2^10 = 1024
        assert_eq!(q4_pow(9 * SCALE, 5_000), Some(3 * SCALE)); // 9^0.5 = 3
        assert_eq!(q4_pow(2 * SCALE, -3 * SCALE), Some(1_250)); // 2^-3 = 0.125
        assert_eq!(q4_sqrt(2 * SCALE), Some(14_142)); // sqrt(2) = 1.4142
        assert_eq!(q4_sin_deg(30 * SCALE), 5_000);
        assert_eq!(q4_cos_deg(60 * SCALE), 5_000);
        assert_eq!(q4_sin_deg(90 * SCALE), 10_000);
        assert_eq!(format_q4(6_682_500_000, 0, 0), "668,250");
        assert_eq!(format_q4(-12_345_600, 2, 2), "-1,234.56");
    }

    #[test]
    fn arithmetic_precedence_parens_modulo_and_functions() {
        let ev = eval_lines(&[
            "2 + 3 * 4",
            "(2 + 3) * 4",
            "2 ^ 3 ^ 2",
            "17 % 5",
            "17 mod 5",
            "sqrt(144) + sin(30) * 10",
            "abs(-42.5)",
            "min(10, 3, 7) + max(4, 9)",
        ]);
        assert_eq!(ev[0].display, "14");
        assert_eq!(ev[1].display, "20");
        assert_eq!(ev[2].display, "512"); // right-associative 2^(3^2) = 512
        assert_eq!(ev[3].display, "2");
        assert_eq!(ev[4].display, "2");
        assert_eq!(ev[5].display, "17");
        assert_eq!(ev[6].display, "42.5");
        assert_eq!(ev[7].display, "12");
    }

    #[test]
    fn variables_percentages_and_aggregates_sum_avg_prev() {
        let ev = eval_lines(&[
            "# Pricing",
            "tax = 10%",
            "price = $450",
            "total = price + tax",
            "prev * 2",
            "20% of 500",
            "15% off 120000",
            "20% off 89000",
            "100 + 10%",
            "100 - 25%",
        ]);
        assert_eq!(ev[0].kind, AnswerKind::Comment);
        assert_eq!(ev[1].display, "10%");
        assert_eq!(ev[2].display, "$450");
        assert_eq!(ev[3].display, "$495");
        assert_eq!(ev[4].display, "$990");
        assert_eq!(ev[5].display, "100");
        assert_eq!(ev[6].display, "102,000");
        assert_eq!(ev[7].display, "71,200");
        assert_eq!(ev[8].display, "110");
        assert_eq!(ev[9].display, "75");

        let agg = eval_lines(&["10", "20", "30", "40", "sum", "avg", "prev + 5"]);
        assert_eq!(agg[4].display, "100");
        assert_eq!(agg[4].kind, AnswerKind::Aggregate);
        assert_eq!(agg[5].display, "25");
        assert_eq!(agg[6].display, "30");
    }

    #[test]
    fn currencies_all_six_codes_and_cross_conversion() {
        let ev = eval_lines(&[
            "$450 * 1.1 in KRW",
            "135000 KRW in USD",
            "100 USD in EUR",
            "100 USD in JPY",
            "100 USD in GBP",
            "100 USD in CNY",
            "$100 + 92 EUR",
        ]);
        assert_eq!(ev[0].display, "₩668,250");
        assert_eq!(ev[0].kind, AnswerKind::Currency);
        assert_eq!(ev[1].display, "$100");
        assert_eq!(ev[2].display, "€92");
        assert_eq!(ev[3].display, "¥15,200");
        assert_eq!(ev[4].display, "£79");
        assert_eq!(ev[5].display, "CN¥724");
        assert_eq!(ev[6].display, "$200");
    }

    #[test]
    fn physical_digital_and_css_unit_conversions() {
        let ev = eval_lines(&[
            "10 km in mi",
            "1 ft in cm",
            "24 in in mm",
            "1000 m in km",
            "1 kg in lb",
            "16 oz in lb",
            "72 F to C",
            "100 C to F",
            "0 C to K",
            "256 MiB in KB",
            "1 GiB in MiB",
            "1920px to rem",
            "2.5 rem to px",
            "1.5 em to px",
        ]);
        assert_eq!(ev[0].display, "6.2137 mi");
        assert_eq!(ev[1].display, "30.48 cm");
        assert_eq!(ev[2].display, "609.6 mm");
        assert_eq!(ev[3].display, "1 km");
        assert_eq!(ev[4].display, "2.2046 lb");
        assert_eq!(ev[5].display, "1 lb");
        assert_eq!(ev[6].display, "22.22 °C");
        assert_eq!(ev[7].display, "212 °F");
        assert_eq!(ev[8].display, "273.15 K");
        assert_eq!(ev[9].display, "268,435.456 KB");
        assert_eq!(ev[10].display, "1,024 MiB");
        assert_eq!(ev[11].display, "120 rem");
        assert_eq!(ev[12].display, "40 px");
        assert_eq!(ev[13].display, "24 px");
    }

    #[test]
    fn timezone_converter_with_prev_and_next_day_rollover() {
        let ev = eval_lines(&[
            "14:30 KST in PST",
            "22:00 PST in KST",
            "09:00 UTC in KST",
            "12:00 EST in CET",
            "18:45 GMT in JST",
        ]);
        assert_eq!(ev[0].display, "21:30 PST (prev day)");
        assert_eq!(ev[0].kind, AnswerKind::Timezone);
        assert_eq!(ev[1].display, "15:00 KST (next day)");
        assert_eq!(ev[2].display, "18:00 KST");
        assert_eq!(ev[3].display, "18:00 CET");
        assert_eq!(ev[4].display, "03:45 JST (next day)");
    }

    #[test]
    fn developer_bases_chmod_and_5field_cron_decoder() {
        let ev = eval_lines(&[
            "0xFF to bin",
            "0xFF to dec",
            "0b101010 to hex",
            "0b101010 to dec",
            "255 to hex",
            "chmod 755",
            "chmod 644",
            "chmod 4755",
            "chmod rwxr-xr-x",
            "cron */15 * * * *",
            "cron */15 9-17 * * 1-5",
            "cron 30 8 * * *",
            "cron 0 0 1 1 *",
        ]);
        assert_eq!(ev[0].display, "0b11111111");
        assert_eq!(ev[0].kind, AnswerKind::DevBase);
        assert_eq!(ev[1].display, "255");
        assert_eq!(ev[2].display, "0x2A");
        assert_eq!(ev[3].display, "42");
        assert_eq!(ev[4].display, "0xFF");
        assert_eq!(ev[5].display, "rwxr-xr-x");
        assert_eq!(ev[5].kind, AnswerKind::Chmod);
        assert_eq!(ev[6].display, "rw-r--r--");
        assert_eq!(ev[7].display, "rwsr-xr-x");
        assert_eq!(ev[8].display, "0755");
        assert_eq!(ev[9].display, "Every 15 min");
        assert_eq!(ev[9].kind, AnswerKind::Cron);
        assert_eq!(ev[10].display, "Every 15 min, 09:00-17:59, Mon-Fri");
        assert_eq!(ev[11].display, "Daily at 08:30");
        assert_eq!(ev[12].display, "At 00:00, Jan 1");
    }

    #[test]
    fn preloaded_14_line_power_user_sheet_and_all_4_presets_zero_errors() {
        let mut doc = NumPadDoc::new();
        assert_eq!(doc.lines.len(), 14, "must open with 14-line Power-User sheet");
        assert_eq!(doc.evals[3].display, "₩668,250");
        assert_eq!(doc.evals[4].display, "71,200");
        assert_eq!(doc.evals[5].display, "120 rem");
        assert_eq!(doc.evals[6].display, "268,435.456 KB");
        assert_eq!(doc.evals[7].display, "22.22 °C");
        assert_eq!(doc.evals[8].display, "6.2137 mi");
        assert_eq!(doc.evals[9].display, "21:30 PST (prev day)");
        assert_eq!(doc.evals[10].display, "0b11111111");
        assert_eq!(doc.evals[11].display, "rwxr-xr-x");
        assert_eq!(doc.evals[12].display, "Every 15 min");
        assert_eq!(doc.evals[13].display, "$990");

        for p in 0..PRESET_COUNT {
            doc.load_preset(p);
            assert!(doc.lines.len() >= 10, "preset {p} too short");
            for (li, ev) in doc.evals.iter().enumerate() {
                assert_ne!(
                    ev.kind,
                    AnswerKind::Error,
                    "preset {p} line {li} ('{}') evaluated to error: {}",
                    doc.lines[li],
                    ev.display
                );
            }
        }
    }

    #[test]
    fn undo_redo_24_levels_and_line_editing_operations() {
        let mut doc = NumPadDoc::new();
        let orig_len = doc.lines.len();

        for i in 0..(MAX_UNDO + 4) {
            doc.set_line_text(1, &alloc::format!("tax = {}%", i + 1));
        }
        assert!(doc.can_undo());

        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO, "must retain exactly {MAX_UNDO} undo levels");
        assert!(doc.can_redo());

        let mut redone = 0usize;
        while doc.redo() {
            redone += 1;
        }
        assert_eq!(redone, MAX_UNDO);

        // Add / duplicate / move / delete
        doc.select_line(2);
        doc.add_line_after_selected("50 + 50");
        assert_eq!(doc.lines.len(), orig_len + 1);
        assert_eq!(doc.evals[3].display, "100");
        doc.duplicate_selected_line();
        assert_eq!(doc.lines.len(), orig_len + 2);
        doc.move_line_up();
        doc.move_line_down();
        doc.delete_selected_line();
        assert_eq!(doc.lines.len(), orig_len + 1);

        // Quick snippets
        for s in 0..SNIPPET_COUNT {
            doc.insert_snippet(s);
            assert_ne!(doc.evals[doc.selected_line].kind, AnswerKind::Error);
        }
    }

    #[test]
    fn markdown_plaintext_and_numpad_json_exports_roundtrip_via_memory_fs() {
        let mut doc = NumPadDoc::new();
        let mut fs = MemoryFs::new();

        let md_path = doc.export_markdown_to_fs(&mut fs).expect("export md");
        assert_eq!(md_path, DEFAULT_MD_PATH);
        let md_bytes = fs.read_file(&md_path, 65536).expect("read md");
        let md_str = core::str::from_utf8(&md_bytes).expect("utf8 md");
        assert!(md_str.contains("| # | Expression | Type | Answer |"));
        assert!(md_str.contains("₩668,250"));
        assert!(md_str.contains("rwxr-xr-x"));

        let txt_path = doc.export_plain_text_to_fs(&mut fs).expect("export txt");
        assert_eq!(txt_path, DEFAULT_TXT_PATH);
        let txt_bytes = fs.read_file(&txt_path, 65536).expect("read txt");
        let txt_str = core::str::from_utf8(&txt_bytes).expect("utf8 txt");
        assert!(txt_str.contains("$450 * 1.1 in KRW"));
        assert!(txt_str.contains("=> ₩668,250"));

        // Mutate + Save .numpad.json + Clear + Load back losslessly
        doc.cycle_css_base(); // 14px
        doc.set_line_text(1, "quote = \"hi\""); // test JSON escaping
        doc.set_line_text(1, "tax = 12%");
        let json_path = doc.save_json_to_fs(&mut fs).expect("save json");
        assert_eq!(json_path, DEFAULT_JSON_PATH);
        let saved_lines = doc.lines.clone();

        doc.clear_sheet();
        assert_eq!(doc.lines.len(), 2);

        doc.load_json_from_fs(&fs).expect("load json");
        assert_eq!(doc.css_base_px, 14);
        assert_eq!(doc.lines, saved_lines);
        assert_eq!(doc.evals[2].display, "$504"); // $450 + 12%
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_direct_act_routing() {
        let mut doc = NumPadDoc::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree.len() <= app_semantic::MAX_NODES);

        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive),
            "expected 35..=80 interactive controls, got {interactive}"
        );

        // Mathematical pairwise zero-overlap check across ALL semantic nodes!
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let a = nodes[i].rect;
                let b = nodes[j].rect;
                let overlap = a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
                assert!(
                    !overlap,
                    "semantic nodes {} ('{}') {:?} and {} ('{}') {:?} overlap!",
                    nodes[i].id, nodes[i].label, a, nodes[j].id, nodes[j].label, b
                );
            }
        }

        // Route real actions via handle_semantic_act and verify visible state mutations
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LINE_EXPR_BASE + 5, SemanticAction::SetValue("32px to rem")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(doc.evals[5].display, "2 rem");

        let (out, copied) = handle_semantic_act(&mut doc, &mut fs, NID_LINE_ANS_BASE + 5, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(copied.as_deref(), Some("2 rem"));

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CSS_BASE, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(doc.css_base_px, 14);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(doc.css_base_px, 16);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(doc.css_base_px, 14);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 1, SemanticAction::Select).0, SemanticOutcome::Ok);
        assert_eq!(doc.preset_idx, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SNIPPET_BASE + 7, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(doc.evals[doc.selected_line].display, "0b11111111");

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_LINE, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUP_LINE, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_UP, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_DOWN, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_LINE, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSERT_SUM, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_COPY_SEL, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_COPY_ALL, SemanticAction::Invoke).0, SemanticOutcome::Ok);

        // Save, Export MD/TXT, Clear, Load via semantic path input
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/demo/calc.numpad.json")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_TXT, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CLEAR, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD_JSON, SemanticAction::Invoke).0, SemanticOutcome::Ok);
        assert!(fs.read_file("/home/demo/calc.numpad.json", 65536).is_ok());
        assert!(fs.read_file("/home/demo/calc.md", 65536).is_ok());
        assert!(fs.read_file("/home/demo/calc.txt", 65536).is_ok());

        // Re-check semantic tree after mutations
        let after = build_semantic_tree(&doc);
        after.assert_valid_v3(WIN_W, WIN_H);
        assert!(after.len() <= app_semantic::MAX_NODES);
        assert_ne!(tree.fingerprint(), after.fingerprint());
    }

    #[test]
    fn semantic_v3_commands_setvalue_fallback_scroll_adjust_and_logger() {
        let mut doc = NumPadDoc::new();
        let mut fs = MemoryFs::new();
        assert_eq!(doc.sem_log.last().unwrap().verb, "app.start");

        // Command + SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("eval $450 * 1.1 in KRW")).0,
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("₩668,250"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("preset budget")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset_idx, 1);

        // Adjust & SetValue on CSS Base slider
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CSS_BASE, SemanticAction::Adjust("+4")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(doc.css_base_px, 20);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CSS_BASE, SemanticAction::SetValue("=16")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(doc.css_base_px, 16);

        // Add lines so ScrollArea scrolling moves scroll_top
        for i in 0..8 {
            assert_eq!(
                handle_semantic_act(
                    &mut doc,
                    &mut fs,
                    NID_APP_CTL,
                    SemanticAction::Command(&format!("line.add {} + 1", i + 10))
                ).0,
                SemanticOutcome::Ok
            );
        }
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHEET_SCROLL, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scroll_top, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHEET_SCROLL, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert!(doc.scroll_top > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LINE_EXPR_BASE, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scroll_top, 0);

        // Exercise full command set
        for cmd in [
            "preset mix",
            "var.set discount=15%",
            "vars",
            "convert 100 EUR in KRW",
            "line.set idx=2 expr=\"tax = 12%\"",
            "line.select 3",
            "line.dup",
            "line.move up",
            "line.move down",
            "line.delete",
            "snippet 4",
            "sum",
            "css_base +2",
            "css_base cycle",
            "scroll bottom",
            "scroll top",
            "path /home/v3_test.numpad.json",
            "save",
            "export md",
            "export txt",
            "clear",
            "load",
            "undo",
            "redo",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)).0,
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }
        let (out_copy, clip) = handle_semantic_act(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("copy all"),
        );
        assert_eq!(out_copy, SemanticOutcome::Ok);
        assert!(clip.as_deref().map(|s| !s.is_empty()).unwrap_or(false));

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown", "preset 99", "snippet 99", "export pdf", "css_base nope", "var.set bad"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)).0,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        // dispatch_action_logged SetValue fallback + bounded & redacted logger check
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let mut dispatch_log = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("numpadpro"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("eval 2^10")),
            &mut dispatch_log,
            2000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act).0,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(doc.status.contains("1,024"));
        let dom_log = core::mem::replace(&mut doc.sem_log, dispatch_log);
        merge_semantic_log(&mut doc.sem_log, &dom_log);
        assert!(doc.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = NumPadDoc::new();
        let js = schema_json(&doc);
        assert!(
            js.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            js.len()
        );
        assert!(js.contains("\"app_id\":\"numpadpro\""));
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
            "checked-in semantic.schema.json must match schema_json(&NumPadDoc::new())"
        );
    }

    #[test]
    fn graceful_error_handling_hit_testing_and_overflow_safety() {
        let ev = eval_lines(&[
            "10 / 0",
            "10 % 0",
            "sqrt(-4)",
            "10 km in kg",
            "25:00 UTC in KST",
            "chmod 999",
            "cron 99 * * * *",
            "cron * * *",
            "unknown_var + 1",
        ]);
        for (i, e) in ev.iter().enumerate() {
            assert_eq!(e.kind, AnswerKind::Error, "line {i} should return clean error, got {:?}", e);
            assert!(!e.display.is_empty());
        }

        // Hit-testing matches layout centers for presets, snippets, rows, and bottom bar
        assert_eq!(
            crate::layout::hit_ui(crate::layout::preset_rect(2).left + 10, crate::layout::preset_rect(2).top + 10, 14),
            Some(crate::layout::UiTarget::Preset(2))
        );
        assert_eq!(
            crate::layout::hit_ui(crate::layout::snippet_rect(5).left + 10, crate::layout::snippet_rect(5).top + 10, 14),
            Some(crate::layout::UiTarget::Snippet(5))
        );
        assert_eq!(
            crate::layout::hit_ui(crate::layout::line_expr_rect(7).left + 20, crate::layout::line_expr_rect(7).top + 10, 14),
            Some(crate::layout::UiTarget::LineExpr(7))
        );
        assert_eq!(
            crate::layout::hit_ui(crate::layout::line_ans_rect(7).left + 20, crate::layout::line_ans_rect(7).top + 10, 14),
            Some(crate::layout::UiTarget::LineAns(7))
        );
        assert_eq!(
            crate::layout::hit_ui(crate::layout::path_input_rect().left + 20, crate::layout::path_input_rect().top + 10, 14),
            Some(crate::layout::UiTarget::PathInput)
        );
    }
}
