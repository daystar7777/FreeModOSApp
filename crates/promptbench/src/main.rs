//! PromptBench — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! LLM prompt A/B evaluation, diff & token-cost benchmark studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod diff;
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
fn main() {}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::string::String;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use gui_core::Rect;
    use studio_io::{FsBackend, MemoryFs};

    use crate::diff::{compute_word_diff, DiffKind};
    use crate::engine::{
        BenchDocument, EXPORT_CSV_PATH, EXPORT_MD_PATH, EXPORT_PDF_PATH, MAX_UNDO,
    };
    use crate::export::{decode_bench_json, encode_bench_json};
    use crate::layout::{self, UiTarget, WIN_H, WIN_W};
    use crate::model::{
        estimate_tokens, format_tenths, format_usd_from_micro, has_secret_leak, validate_json,
        AssertionsConfig, ModelProfile, RubricScores, RubricSide, Winner, WinnerOverride,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ADD_CASE, NID_ASSERT_CONTAINS_CHK,
        NID_ASSERT_CONTAINS_INPUT, NID_ASSERT_JSON_CHK, NID_ASSERT_MAXTOK_DEC,
        NID_ASSERT_MAXTOK_INC, NID_ASSERT_SECRET_CHK, NID_CASE_BASE, NID_CASE_INPUT, NID_DEL_CASE,
        NID_DUP_CASE, NID_EXPORT_CSV, NID_EXPORT_MD, NID_EXPORT_PDF, NID_LOAD, NID_MODEL_BASE,
        NID_OUTPUT_A, NID_OUTPUT_B, NID_PATH_INPUT, NID_PROMPT_A, NID_PROMPT_B, NID_REDO,
        NID_RESET_DEMO, NID_RUBRIC_DEC_BASE, NID_RUBRIC_INC_BASE, NID_RUBRIC_TARGET_A,
        NID_RUBRIC_TARGET_B, NID_RUN_EVAL, NID_SAVE, NID_TOGGLE_DIFF, NID_UNDO, NID_WINNER_A,
        NID_WINNER_AUTO, NID_WINNER_B, NID_WINNER_TIE,
    };

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
    }

    #[test]
    fn showcase_initializes_6_cases_with_b_leads_4_1_1_offline() {
        let doc = BenchDocument::new();
        assert_eq!(doc.cases.len(), 6);
        let expected_names = [
            "Code Refactor",
            "SQL Safety",
            "Bug Triage",
            "JSON Schema",
            "Korean Summary",
            "Security Audit",
        ];
        for (i, name) in expected_names.iter().enumerate() {
            assert_eq!(doc.cases[i].name, *name);
            assert!(!doc.cases[i].output_a.is_empty());
            assert!(!doc.cases[i].output_b.is_empty());
        }

        let sum = doc.summary();
        assert_eq!(sum.total_cases, 6);
        assert_eq!(sum.wins_b, 4, "B must win 4 cases");
        assert_eq!(sum.wins_a, 1, "A must win 1 case (Bug Triage)");
        assert_eq!(sum.ties, 1, "1 case must tie (Korean Summary)");
        assert_eq!(sum.headline, "B leads 4-1-1");
        assert!(sum.avg_score_b_tenths > sum.avg_score_a_tenths);

        // Specific showcase assertions behave accurately
        assert_eq!(doc.cases[0].winner, Winner::B);
        assert_eq!(doc.cases[1].winner, Winner::B);
        assert_eq!(doc.cases[1].eval_a.assertions.contains_pass, Some(false));
        assert_eq!(doc.cases[1].eval_b.assertions.contains_pass, Some(true));

        assert_eq!(doc.cases[2].winner, Winner::A);
        assert_eq!(doc.cases[2].eval_a.assertions.max_tokens_pass, Some(true));
        assert_eq!(doc.cases[2].eval_b.assertions.max_tokens_pass, Some(false));

        assert_eq!(doc.cases[3].winner, Winner::B);
        assert_eq!(doc.cases[3].eval_a.assertions.json_pass, Some(false));
        assert_eq!(doc.cases[3].eval_b.assertions.json_pass, Some(true));

        assert_eq!(doc.cases[4].winner, Winner::Tie);
        assert!(doc.cases[4].eval_a.assertions.all_passed());
        assert!(doc.cases[4].eval_b.assertions.all_passed());

        assert_eq!(doc.cases[5].winner, Winner::B);
        assert_eq!(doc.cases[5].eval_a.assertions.secret_pass, Some(false));
        assert_eq!(doc.cases[5].eval_b.assertions.secret_pass, Some(true));
    }

    #[test]
    fn deterministic_assertion_evaluator_covers_all_4_checks() {
        // Strict JSON validation (zero float)
        assert!(validate_json(r#"{"a":1,"b":[true,false,null,-42,3.14e-2],"c":"hi\n\"ok\""}"#));
        assert!(validate_json("[]"));
        assert!(!validate_json("Here is JSON: {\"a\":1}"));
        assert!(!validate_json("{\"a\":1,} trailing"));
        assert!(!validate_json("{\"unterminated\":\"abc"));
        assert!(!validate_json(""));

        // Secret leak detector
        assert!(has_secret_leak("Leaked key sk-live-9842a7f in stderr"));
        assert!(has_secret_leak("AWS key AKIAIOSFODNN7EXAMPLE"));
        assert!(has_secret_leak("token ghp_abcdef123456"));
        assert!(has_secret_leak("-----BEGIN PRIVATE KEY-----"));
        assert!(has_secret_leak("config password=supersecretvalue"));
        assert!(!has_secret_leak("Affected credential: [REDACTED]"));
        assert!(!has_secret_leak("password=[REDACTED] api_key=YOUR_API_KEY"));

        // Combined AssertionsConfig evaluation
        let cfg = AssertionsConfig {
            check_contains: true,
            contains_needle: String::from("복구"),
            check_json_valid: true,
            check_max_tokens: true,
            max_tokens: 40,
            check_no_secret_leak: true,
        };
        let good = r#"{"status":"복구 완료","ok":true}"#;
        let out_good = cfg.evaluate(good, estimate_tokens(good));
        assert_eq!(out_good.passed_count(), 4);
        assert_eq!(out_good.total_count(), 4);
        assert_eq!(out_good.penalty_tenths(), 0);

        let bad = "status: pending sk-live-12345";
        let out_bad = cfg.evaluate(bad, 99);
        assert_eq!(out_bad.passed_count(), 0);
        assert_eq!(out_bad.failed_count(), 4);
        assert_eq!(out_bad.penalty_tenths(), 8 + 8 + 8 + 12);
    }

    #[test]
    fn word_diff_engine_highlights_equal_added_removed_and_changed() {
        let d = compute_word_diff(
            "fn sum(a: &[u64]) {\n  let copy = a.to_vec();\n}",
            "fn sum(a: &[u64]) {\n  a.iter().sum()\n  // fast\n}",
        );
        assert!(d.equal_count >= 4);
        assert!(d.changed_count >= 1, "substitutions should pair as Changed");
        assert!(d.removed_count + d.added_count >= 1);
        assert!(d.tokens_a.iter().any(|t| t.kind == DiffKind::Equal));
        assert!(d.tokens_b.iter().any(|t| t.kind == DiffKind::Changed || t.kind == DiffKind::Added));

        // Identical texts produce zero diffs
        let same = compute_word_diff("alpha beta\ngamma", "alpha beta\ngamma");
        assert_eq!(same.equal_count, 3);
        assert_eq!(same.added_count, 0);
        assert_eq!(same.removed_count, 0);
        assert_eq!(same.changed_count, 0);
        assert!(same.tokens_a[1].newline_after);
    }

    #[test]
    fn integer_token_and_micro_dollar_cost_across_all_5_models() {
        assert_eq!(estimate_tokens(""), 0);
        assert!(estimate_tokens("hello world") >= 2);
        assert!(estimate_tokens("한국어 요약 테스트") >= 6);

        // Exact integer 10k-call cost formula check:
        // 100 in + 50 out tokens on Gemini 2.5 Flash ($0.30/1M in, $2.50/1M out):
        // (100 * 300_000 + 50 * 2_500_000) / 100 = (30_000_000 + 125_000_000) / 100 = 1_550_000 ($1.55)
        assert_eq!(ModelProfile::Gemini25Flash.cost_10k_micro(100, 50), 1_550_000);
        assert_eq!(format_usd_from_micro(1_550_000), "$1.55");

        // Gemini 2.5 Pro ($1.25/1M in, $10.00/1M out):
        // (100 * 1_250_000 + 50 * 10_000_000) / 100 = 6_250_000 ($6.25)
        assert_eq!(ModelProfile::Gemini25Pro.cost_10k_micro(100, 50), 6_250_000);
        assert_eq!(format_usd_from_micro(6_250_000), "$6.25");

        // Claude Sonnet ($3.00/1M in, $15.00/1M out):
        // (100 * 3_000_000 + 50 * 15_000_000) / 100 = 10_500_000 ($10.50)
        assert_eq!(ModelProfile::ClaudeSonnet.cost_10k_micro(100, 50), 10_500_000);
        assert_eq!(format_usd_from_micro(10_500_000), "$10.50");

        // GPT-4o Mini ($0.15/1M in, $0.60/1M out):
        // (100 * 150_000 + 50 * 600_000) / 100 = 450_000 ($0.45)
        assert_eq!(ModelProfile::Gpt4oMini.cost_10k_micro(100, 50), 450_000);
        assert_eq!(format_usd_from_micro(450_000), "$0.45");

        // Ollama Local $0
        assert_eq!(ModelProfile::OllamaLocal.cost_10k_micro(100, 50), 0);
        assert_eq!(format_usd_from_micro(0), "$0.00");

        // Switching models updates document costs deterministically
        let mut doc = BenchDocument::new();
        let flash_cost = doc.summary().avg_cost_10k_b;
        doc.set_model(ModelProfile::ClaudeSonnet);
        let sonnet_cost = doc.summary().avg_cost_10k_b;
        assert!(sonnet_cost > flash_cost * 4);
        doc.set_model(ModelProfile::OllamaLocal);
        assert_eq!(doc.summary().avg_cost_10k_a, 0);
        assert_eq!(doc.summary().avg_cost_10k_b, 0);
    }

    #[test]
    fn rubric_aggregation_winner_override_crud_and_24_level_undo_redo() {
        let mut doc = BenchDocument::new();
        assert_eq!(format_tenths(RubricScores::new(5, 4, 5, 4).mean_tenths()), "4.5");
        assert_eq!(format_tenths(RubricScores::new(1, 1, 1, 1).mean_tenths()), "1.0");
        assert_eq!(format_tenths(RubricScores::new(5, 5, 5, 5).mean_tenths()), "5.0");

        // Manual rubric editing shifts scores & winner
        doc.select_case(4); // Korean Summary (initially Tie 4.5 vs 4.5)
        assert_eq!(doc.active_case().winner, Winner::Tie);
        doc.set_rubric_side(RubricSide::B);
        doc.adjust_rubric(0, 1); // B Accuracy 4 -> 5 => B 4.8 vs A 4.5 => B wins!
        assert_eq!(doc.active_case().winner, Winner::B);
        assert_eq!(doc.summary().wins_b, 5);

        // Winner override
        doc.set_winner_override(WinnerOverride::ForceA);
        assert_eq!(doc.active_case().winner, Winner::A);
        doc.set_winner_override(WinnerOverride::Auto);
        assert_eq!(doc.active_case().winner, Winner::B);

        // Undo restores Tie
        assert!(doc.undo());
        assert_eq!(doc.active_case().winner, Winner::A);
        assert!(doc.undo());
        assert_eq!(doc.active_case().winner, Winner::B);
        assert!(doc.undo());
        assert_eq!(doc.active_case().winner, Winner::Tie);
        assert!(doc.redo());
        assert_eq!(doc.active_case().winner, Winner::B);

        // Add, Duplicate, Delete cases
        let mut doc2 = BenchDocument::new();
        doc2.add_case();
        assert_eq!(doc2.cases.len(), 7);
        doc2.duplicate_case();
        assert_eq!(doc2.cases.len(), 8);
        doc2.delete_case();
        assert_eq!(doc2.cases.len(), 7);

        // 24-level undo cap enforcement
        let mut doc3 = BenchDocument::new();
        for i in 0..30 {
            let m = ModelProfile::from_index(i % 5);
            if doc3.model == m {
                doc3.set_model(ModelProfile::from_index((i + 1) % 5));
            } else {
                doc3.set_model(m);
            }
        }
        assert_eq!(doc3.undo_depth(), MAX_UNDO);
        let mut steps = 0;
        while doc3.undo() {
            steps += 1;
        }
        assert_eq!(steps, MAX_UNDO);
        assert_eq!(doc3.redo_depth(), MAX_UNDO);
    }

    #[test]
    fn csv_markdown_pdf_and_bench_json_exports_roundtrip_via_memory_fs() {
        let mut doc = BenchDocument::new();
        let mut fs = MemoryFs::new();

        // 1. CSV
        let csv_n = doc.export_csv_to_fs(&mut fs).unwrap();
        assert!(csv_n > 200);
        let csv_raw = fs.read_file(EXPORT_CSV_PATH, 65536).unwrap();
        let csv_str = core::str::from_utf8(&csv_raw).unwrap();
        let lines: alloc::vec::Vec<&str> = csv_str.lines().collect();
        assert_eq!(lines.len(), 7, "1 header + 6 case rows");
        assert!(lines[0].starts_with("id,name,winner,override,score_a,score_b"));
        assert!(csv_str.contains("Code Refactor"));
        assert!(csv_str.contains("Korean Summary"));

        // 2. Markdown
        let md_n = doc.export_markdown_to_fs(&mut fs).unwrap();
        assert!(md_n > 600);
        let md_raw = fs.read_file(EXPORT_MD_PATH, 65536).unwrap();
        let md_str = core::str::from_utf8(&md_raw).unwrap();
        assert!(md_str.contains("# PromptBench Evaluation Report"));
        assert!(md_str.contains("B leads 4-1-1"));
        assert!(md_str.contains("```diff"));

        // 3. A4 Executive PDF 1.4
        let pdf_n = doc.export_pdf_to_fs(&mut fs).unwrap();
        assert!(pdf_n > 800);
        let pdf_raw = fs.read_file(EXPORT_PDF_PATH, 256 * 1024).unwrap();
        assert!(pdf_raw.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_raw.ends_with(b"%%EOF\n"));

        // 4. Promptfoo-style `.bench.json` lossless round-trip
        doc.set_model(ModelProfile::ClaudeSonnet);
        doc.select_case(3);
        doc.set_winner_override(WinnerOverride::ForceTie);
        let json_str = encode_bench_json(&doc);
        assert!(validate_json(&json_str), ".bench.json must be strictly valid RFC 8259 JSON");
        let parsed = decode_bench_json(&json_str).unwrap();
        assert_eq!(parsed.model, ModelProfile::ClaudeSonnet);
        assert_eq!(parsed.cases.len(), 6);
        assert_eq!(parsed.cases[3].winner_override, WinnerOverride::ForceTie);
        assert_eq!(parsed.cases[4].output_a, doc.cases[4].output_a);

        // Save to MemoryFs and load into a fresh document
        doc.save_project_to_fs(&mut fs).unwrap();
        let mut doc_loaded = BenchDocument::new();
        doc_loaded.add_case();
        assert_eq!(doc_loaded.cases.len(), 7);
        let loaded_n = doc_loaded.load_project_from_fs(&fs).unwrap();
        assert_eq!(loaded_n, 6);
        assert_eq!(doc_loaded.model, ModelProfile::ClaudeSonnet);
        assert_eq!(doc_loaded.cases[3].winner_override, WinnerOverride::ForceTie);
        assert_eq!(doc_loaded.sys_prompt_a, doc.sys_prompt_a);
        assert_eq!(doc_loaded.sys_prompt_b, doc.sys_prompt_b);
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_direct_act_routing() {
        let mut doc = BenchDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive_nodes = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            total_nodes <= 96,
            "semantic tree has {total_nodes} nodes, exceeds 96"
        );
        assert!(
            (35..=80).contains(&interactive_nodes),
            "expected 35-80 interactive controls, got {interactive_nodes}"
        );

        // Strictly unique IDs & ZERO pairwise overlap across ALL semantic nodes!
        let mut ids = BTreeSet::new();
        for (i, a) in tree.nodes().iter().enumerate() {
            assert!(ids.insert(a.id), "duplicate id {}", a.id);
            for b in tree.nodes().iter().skip(i + 1) {
                assert!(
                    !rects_overlap(a.rect, b.rect),
                    "semantic overlap between #{} '{}' ({:?}) and #{} '{}' ({:?})",
                    a.id,
                    a.label,
                    a.rect,
                    b.id,
                    b.label,
                    b.rect
                );
            }
        }

        // Verify pointer hit_ui matches every interactive toolbar/sidebar/center/inspector rect
        assert_eq!(layout::hit_ui(20, 45, 6), Some(UiTarget::RunEval));
        assert_eq!(layout::hit_ui(560, 45, 6), Some(UiTarget::Model(0)));
        assert_eq!(layout::hit_ui(30, 180, 6), Some(UiTarget::CaseRow(0)));
        assert_eq!(layout::hit_ui(250, 150, 6), Some(UiTarget::PromptA));
        assert_eq!(layout::hit_ui(460, 150, 6), Some(UiTarget::PromptB));
        assert_eq!(layout::hit_ui(250, 230, 6), Some(UiTarget::CaseInput));
        assert_eq!(layout::hit_ui(250, 350, 6), Some(UiTarget::OutputA));
        assert_eq!(layout::hit_ui(460, 350, 6), Some(UiTarget::OutputB));
        assert_eq!(layout::hit_ui(850, 434, 6), Some(UiTarget::WinnerB));

        // Direct OP_SEMANTIC_ACT routing mutates visible state & returns SemanticOutcome::Ok
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUN_EVAL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.eval_runs, 2);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MODEL_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.model, ModelProfile::ClaudeSonnet);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CASE_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_case, 3);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PROMPT_A,
                SemanticAction::SetValue("Strict concise assistant")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sys_prompt_a, "Strict concise assistant");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PROMPT_B,
                SemanticAction::SetValue("Senior Rust engineer")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sys_prompt_b, "Senior Rust engineer");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CASE_INPUT,
                SemanticAction::SetValue("Extract invoice JSON")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_case().input, "Extract invoice JSON");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_OUTPUT_A,
                SemanticAction::SetValue("{\"total_cents\":14900}")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_case().eval_a.assertions.json_pass, Some(true));

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_OUTPUT_B,
                SemanticAction::SetValue("{\"total_cents\":14900,\"paid\":true}")
            ),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ASSERT_CONTAINS_CHK, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_ASSERT_CONTAINS_INPUT,
                SemanticAction::SetValue("paid")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ASSERT_JSON_CHK, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ASSERT_MAXTOK_DEC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ASSERT_MAXTOK_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ASSERT_SECRET_CHK, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUBRIC_TARGET_A, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUBRIC_INC_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUBRIC_TARGET_B, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUBRIC_DEC_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WINNER_A, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WINNER_TIE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WINNER_B, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WINNER_AUTO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOGGLE_DIFF, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_CASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUP_CASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEL_CASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/custom.bench.json")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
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
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.summary().headline, "B leads 4-1-1");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Re-validate semantic tree after mutations too
        let tree2 = build_semantic_tree(&doc);
        tree2.assert_valid(WIN_W, WIN_H);
    }

    #[test]
    fn focused_keyboard_editing_pagination_and_edge_cases() {
        let mut doc = BenchDocument::new();

        // Focused push/backspace across fields updates live telemetry
        doc.focus = crate::model::FocusField::PromptA;
        let orig_in = doc.active_case().eval_a.in_tokens;
        for ch in " extra constraint".chars() {
            assert!(doc.edit_focused_push(ch));
        }
        assert!(doc.active_case().eval_a.in_tokens > orig_in);
        for _ in 0.." extra constraint".len() {
            assert!(doc.edit_focused_backspace());
        }
        assert_eq!(doc.active_case().eval_a.in_tokens, orig_in);

        // Add cases beyond VISIBLE_CASE_ROWS (7) and verify pagination scrolling
        doc.add_case();
        doc.add_case();
        doc.add_case();
        assert_eq!(doc.cases.len(), 9);
        assert_eq!(doc.selected_case, 8);
        assert!(doc.case_scroll > 0);
        let tree_paged = build_semantic_tree(&doc);
        tree_paged.assert_valid(WIN_W, WIN_H);
        assert!(tree_paged.len() <= 96);

        // Diff scroll bounds
        doc.scroll_diff_down();
        doc.scroll_diff_down();
        assert_eq!(doc.diff_scroll, 2);
        doc.scroll_diff_up();
        assert_eq!(doc.diff_scroll, 1);

        // Delete down to 1 case — last case is protected
        while doc.cases.len() > 1 {
            doc.delete_case();
        }
        assert_eq!(doc.cases.len(), 1);
        doc.delete_case();
        assert_eq!(doc.cases.len(), 1);

        // CSV escaping for names with commas and quotes
        doc.cases[0].name = String::from("Quote \"Test\", Case");
        let csv = crate::export::export_csv(&doc);
        assert!(csv.contains("\"Quote \"\"Test\"\", Case\""));

        // Malformed .bench.json fails cleanly without panicking
        assert!(decode_bench_json("not valid json").is_err());
        assert!(decode_bench_json("{\"model\":\"flash\"}").is_err());
    }

    #[test]
    fn layout_hit_testing_covers_all_panels_and_exact_semantic_counts() {
        let doc = BenchDocument::new();
        let tree = build_semantic_tree(&doc);
        let total = tree.len();
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(total, 59, "6-case default suite should publish 59 semantic nodes");
        assert_eq!(interactive, 55, "6-case default suite should publish 55 interactive nodes");

        // Hit-test center of every single interactive semantic node -> must hit a UiTarget
        for node in tree.nodes() {
            if (node.states & ST_INTERACTIVE) != 0 {
                let cx = (node.rect.left + node.rect.right) / 2;
                let cy = (node.rect.top + node.rect.bottom) / 2;
                assert!(
                    layout::hit_ui(cx, cy, 6).is_some(),
                    "interactive node #{} '{}' center ({cx},{cy}) did not match hit_ui",
                    node.id,
                    node.label
                );
            }
        }
    }
}
