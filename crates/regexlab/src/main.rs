//! RegexLab — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! real-time regular expression tester, debugger & replacement workbench.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod layout;
mod model;
mod presets;
mod regex;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = model::RegexDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{FsBackend, MemoryFs};

    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        InspectorTab, RegexDocument, CSV_EXPORT_PATH, DEFAULT_PROJECT_PATH, MAX_UNDO,
        MD_EXPORT_PATH,
    };
    use crate::presets::{PRESET_COUNT, REDOS_PATTERN, REDOS_TEXT};
    use crate::regex::{apply_replacement, CompiledRegex, RegexFlags, RunStatus, MAX_STEPS};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APPLY_REPLACE,
        NID_CHEAT_BASE, NID_CHEAT_LIST, NID_CLEAR, NID_EXPLAIN_DN, NID_EXPLAIN_LIST,
        NID_EXPLAIN_ROW_BASE, NID_EXPORT_CSV, NID_EXPORT_MD, NID_FLAG_G, NID_FLAG_I, NID_FLAG_M,
        NID_FLAG_S, NID_GROUP_ROW_BASE, NID_LOAD, NID_MATCH_CHIP_BASE, NID_NEXT_MATCH,
        NID_PATH_INPUT, NID_PATTERN_INPUT, NID_PRESET_BASE, NID_PRESET_LIST, NID_PREV_MATCH,
        NID_QUICK_CHIP_BASE, NID_REDO, NID_REDOS_DEMO, NID_REPLACE_INPUT, NID_REPLACE_PREVIEW,
        NID_RESET, NID_RESET_TESTS, NID_RUN_TESTS, NID_SAVE, NID_STAT_MATCHES, NID_TAB_BASE,
        NID_TEST_EXPECT_BASE, NID_TEST_INPUT_BASE, NID_TEST_LOAD_BASE, NID_TEST_TEXT, NID_UNDO,
    };

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        !(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top)
    }

    fn assert_strictly_non_overlapping(tree: &app_semantic::SemanticTree) {
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                assert!(
                    !rects_overlap(nodes[i].rect, nodes[j].rect),
                    "semantic nodes {} ('{}', {:?}) and {} ('{}', {:?}) overlap!",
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
    fn showcase_initializes_server_log_semver_with_5_matches_4_groups_and_passing_tests() {
        let doc = RegexDocument::new();
        assert_eq!(doc.compile_error, None);
        assert_eq!(doc.run_status, RunStatus::Ok);
        assert_eq!(doc.group_count, 4);
        assert_eq!(doc.matches.len(), 5, "showcase log has 5 semver release lines");
        assert!(doc.steps > 0 && doc.steps < MAX_STEPS);

        let m0 = &doc.matches[0];
        assert_eq!(m0.line, 1);
        assert_eq!(m0.col, 1);
        assert_eq!(m0.group_text(0), Some("2026-12-26 [INFO] kernel-vfs: v2.14.3"));
        assert_eq!(m0.group_text(1), Some("2026-12-26"));
        assert_eq!(m0.group_text(2), Some("INFO"));
        assert_eq!(m0.group_text(3), Some("kernel-vfs"));
        assert_eq!(m0.group_text(4), Some("2.14.3"));

        assert_eq!(
            doc.replace_result.per_match[0],
            "kernel-vfs@2.14.3 (INFO on 2026-12-26)"
        );
        assert!(doc
            .replace_result
            .output
            .contains("pkg-daemon@0.8.12 (ERROR on 2026-12-26)"));

        // Built-in unit tests all pass out of the box
        assert_eq!(doc.tests.len(), 4);
        assert_eq!(doc.tests_passed(), 4);
        assert!(!doc.explain_steps.is_empty());
    }

    #[test]
    fn regex_classes_ranges_negation_and_shorthands() {
        let re = CompiledRegex::compile(r"[a-z0-9._-]+@[^@\s]+\.[a-z]{2,4}", RegexFlags::default())
            .unwrap();
        let out = re.execute("mail dev_1.test@box.io and bad@x.1 or ok@site.dev");
        assert_eq!(out.matches.len(), 2);
        assert_eq!(out.matches[0].full_text(), "dev_1.test@box.io");
        assert_eq!(out.matches[1].full_text(), "ok@site.dev");

        // Negated shorthands \D, \W, \S
        let re2 = CompiledRegex::compile(r"\D+\d+\S+", RegexFlags::default()).unwrap();
        let o2 = re2.execute("abc123! xyz");
        assert_eq!(o2.matches.len(), 1);
        assert_eq!(o2.matches[0].full_text(), "abc123!");

        // Literal '-' at start/end of class and ']' right after '['
        let re3 = CompiledRegex::compile(r"[]a-]+", RegexFlags::default()).unwrap();
        let o3 = re3.execute("x ]a-a] y");
        assert_eq!(o3.matches.len(), 1);
        assert_eq!(o3.matches[0].full_text(), "]a-a]");
    }

    #[test]
    fn regex_greedy_vs_lazy_quantifiers_and_brace_bounds() {
        let text = "<b>one</b> and <b>two</b>";
        let greedy = CompiledRegex::compile(r"<b>.*</b>", RegexFlags::default()).unwrap();
        let g_out = greedy.execute(text);
        assert_eq!(g_out.matches.len(), 1);
        assert_eq!(g_out.matches[0].full_text(), text);

        let lazy = CompiledRegex::compile(r"<b>.*?</b>", RegexFlags::default()).unwrap();
        let l_out = lazy.execute(text);
        assert_eq!(l_out.matches.len(), 2);
        assert_eq!(l_out.matches[0].full_text(), "<b>one</b>");
        assert_eq!(l_out.matches[1].full_text(), "<b>two</b>");

        // +? and ?? lazy quantifiers
        let plus_lazy = CompiledRegex::compile(r"a+?", RegexFlags::default()).unwrap();
        assert_eq!(plus_lazy.execute("aaaa").matches.len(), 4);

        let opt_lazy = CompiledRegex::compile(r"ab??", RegexFlags::default()).unwrap();
        let oq = opt_lazy.execute("ab");
        assert_eq!(oq.matches[0].full_text(), "a");

        // {m}, {m,}, {m,n} and lazy {m,n}?
        let exact = CompiledRegex::compile(r"\b\d{3}\b", RegexFlags::default()).unwrap();
        let eo = exact.execute("12 345 6789 007");
        assert_eq!(eo.matches.len(), 2);
        assert_eq!(eo.matches[0].full_text(), "345");
        assert_eq!(eo.matches[1].full_text(), "007");

        let range_greedy = CompiledRegex::compile(r"a{2,4}", RegexFlags::default()).unwrap();
        assert_eq!(range_greedy.execute("aaaaa").matches[0].full_text(), "aaaa");

        let range_lazy = CompiledRegex::compile(r"a{2,4}?", RegexFlags::default()).unwrap();
        assert_eq!(range_lazy.execute("aaaaa").matches[0].full_text(), "aa");

        let unbounded = CompiledRegex::compile(r"x{3,}", RegexFlags::default()).unwrap();
        assert_eq!(unbounded.execute("xx xxxxx").matches[0].full_text(), "xxxxx");
    }

    #[test]
    fn regex_alternation_nested_capturing_and_non_capturing_groups() {
        let re = CompiledRegex::compile(
            r"(?:https?)://(([\w.-]+)(?::(\d+))?)/(api|v1|v2)",
            RegexFlags::default(),
        )
        .unwrap();
        assert_eq!(re.group_count, 4);
        let out = re.execute("hit https://edge.local:8443/v2 and http://box.dev/api");
        assert_eq!(out.matches.len(), 2);

        let m0 = &out.matches[0];
        assert_eq!(m0.group_text(1), Some("edge.local:8443"));
        assert_eq!(m0.group_text(2), Some("edge.local"));
        assert_eq!(m0.group_text(3), Some("8443"));
        assert_eq!(m0.group_text(4), Some("v2"));

        let m1 = &out.matches[1];
        assert_eq!(m1.group_text(1), Some("box.dev"));
        assert_eq!(m1.group_text(2), Some("box.dev"));
        assert_eq!(m1.group_text(3), None);
        assert_eq!(m1.group_text(4), Some("api"));
    }

    #[test]
    fn regex_flags_g_i_m_s_and_anchors_word_boundary() {
        // Global flag off vs on
        let mut f = RegexFlags::default();
        f.global = false;
        let single = CompiledRegex::compile(r"\d+", f).unwrap();
        assert_eq!(single.execute("10 20 30").matches.len(), 1);

        // Ignore case flag i (literals and ranges)
        let ci = CompiledRegex::compile(
            r"[a-z]+",
            RegexFlags {
                global: true,
                ignore_case: true,
                multiline: false,
                dot_all: false,
            },
        )
        .unwrap();
        let ci_out = ci.execute("Hello WORLD 123");
        assert_eq!(ci_out.matches.len(), 2);
        assert_eq!(ci_out.matches[0].full_text(), "Hello");
        assert_eq!(ci_out.matches[1].full_text(), "WORLD");

        // Multiline flag m (^ and $)
        let text = "alpha\nbeta\ngamma";
        let no_m = CompiledRegex::compile(
            r"^\w+$",
            RegexFlags {
                global: true,
                ignore_case: false,
                multiline: false,
                dot_all: false,
            },
        )
        .unwrap();
        assert_eq!(no_m.execute(text).matches.len(), 0);

        let with_m = CompiledRegex::compile(
            r"^\w+$",
            RegexFlags {
                global: true,
                ignore_case: false,
                multiline: true,
                dot_all: false,
            },
        )
        .unwrap();
        let mo = with_m.execute(text);
        assert_eq!(mo.matches.len(), 3);
        assert_eq!(mo.matches[1].full_text(), "beta");

        // DotAll flag s
        let no_s = CompiledRegex::compile(
            r"a.b",
            RegexFlags {
                global: true,
                ignore_case: false,
                multiline: false,
                dot_all: false,
            },
        )
        .unwrap();
        assert_eq!(no_s.execute("a\nb").matches.len(), 0);

        let with_s = CompiledRegex::compile(
            r"a.b",
            RegexFlags {
                global: true,
                ignore_case: false,
                multiline: false,
                dot_all: true,
            },
        )
        .unwrap();
        assert_eq!(with_s.execute("a\nb").matches.len(), 1);

        // Word boundary \b and \B
        let wb = CompiledRegex::compile(r"\bcat\b", RegexFlags::default()).unwrap();
        let wo = wb.execute("cat scatter bobcat cat!");
        assert_eq!(wo.matches.len(), 2);
        assert_eq!(wo.matches[0].byte_start, 0);
        assert_eq!(wo.matches[1].byte_start, 19);

        let nwb = CompiledRegex::compile(r"\Bcat\B", RegexFlags::default()).unwrap();
        let nwo = nwb.execute("cat scatter bobcat");
        assert_eq!(nwo.matches.len(), 1);
        assert_eq!(nwo.matches[0].byte_start, 5);
    }

    #[test]
    fn regex_substitution_expands_dollar_0_through_9_and_escaped_dollar() {
        let re = CompiledRegex::compile(
            r"(\w+)-(\d+):(\w+)",
            RegexFlags::default(),
        )
        .unwrap();
        let text = "item-42:ok and box-7:warn";
        let out = re.execute(text);
        let rep = apply_replacement(text, &out.matches, "$$[$0]=>($3#$2/$1)");
        assert_eq!(
            rep.output,
            "$[item-42:ok]=>(ok#42/item) and $[box-7:warn]=>(warn#7/box)"
        );
        assert_eq!(rep.per_match.len(), 2);
        assert_eq!(rep.replaced_spans.len(), 2);
    }

    #[test]
    fn redos_step_limit_guard_halts_pathological_pattern_safely() {
        let re = CompiledRegex::compile(REDOS_PATTERN, RegexFlags::default()).unwrap();
        let out = re.execute(REDOS_TEXT);
        assert_eq!(out.status, RunStatus::StepLimitExceeded);
        assert_eq!(out.steps, MAX_STEPS);

        // Also check zero-width loop protection `(a*)*` terminates fast without infinite spin
        let zw = CompiledRegex::compile(r"(a*)*b", RegexFlags::default()).unwrap();
        let zw_out = zw.execute("aaaa!");
        assert_eq!(zw_out.status, RunStatus::Ok);
        assert!(zw_out.steps < 5000);

        // Check syntax error diagnostics (unclosed group, bad class range, invalid quantifier)
        assert!(CompiledRegex::compile(r"(abc", RegexFlags::default()).is_err());
        assert!(CompiledRegex::compile(r"[z-a]", RegexFlags::default()).is_err());
        assert!(CompiledRegex::compile(r"a{5,2}", RegexFlags::default()).is_err());
        assert!(CompiledRegex::compile(r"*abc", RegexFlags::default()).is_err());
    }

    #[test]
    fn ast_explanation_generates_accurate_human_descriptions() {
        let re = CompiledRegex::compile(
            r"(\d{4})-([a-z]+?)\s+\b(?:ok|err)\b",
            RegexFlags::default(),
        )
        .unwrap();
        let steps = re.explain();
        assert!(steps.len() >= 6);
        assert!(steps.iter().any(|s| s.summary.contains("Group #1")));
        assert!(steps.iter().any(|s| s.summary.contains("exactly 4 times")));
        assert!(steps.iter().any(|s| s.summary.contains("lazy")));
        assert!(steps.iter().any(|s| s.summary.contains("Word boundary")));
        assert!(steps.iter().any(|s| s.summary.contains("Non-capturing")));
    }

    #[test]
    fn all_6_presets_compile_match_substitute_and_pass_all_unit_assertions() {
        let mut doc = RegexDocument::new();
        for i in 0..PRESET_COUNT {
            doc.load_preset(i);
            assert_eq!(doc.compile_error, None, "preset {i} failed to compile");
            assert_eq!(doc.run_status, RunStatus::Ok, "preset {i} hit step limit");
            assert!(
                doc.matches.len() >= 2,
                "preset {i} expected >= 2 matches, got {}",
                doc.matches.len()
            );
            assert_eq!(doc.tests.len(), 4, "preset {i} must have 4 unit tests");
            assert_eq!(
                doc.tests_passed(),
                4,
                "preset {i} ('{}') had failing built-in assertions: {:?}",
                doc.preset_name,
                doc.test_evals
            );
            assert_ne!(
                doc.replace_result.output, doc.test_text,
                "preset {i} replacement should transform matched lines"
            );
        }
    }

    #[test]
    fn undo_redo_24_level_history_and_apply_replacement() {
        let mut doc = RegexDocument::new();
        let orig_pat = doc.pattern.clone();

        // Push 30 distinct edits to verify 24-level cap
        for i in 0..30 {
            doc.set_pattern(&format!("tok_{i}"));
        }
        assert!(doc.can_undo());
        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert!(doc.can_redo());
        assert!(doc.redo());

        // Reset back to showcase and test Apply Replacement + Undo
        doc.load_preset(0);
        assert_eq!(doc.pattern, orig_pat);
        let before_text = doc.test_text.clone();
        doc.apply_replacement_to_text();
        assert_ne!(doc.test_text, before_text);
        assert!(doc.test_text.contains("kernel-vfs@2.14.3"));
        assert!(doc.undo());
        assert_eq!(doc.test_text, before_text);
    }

    #[test]
    fn exports_csv_markdown_and_regex_json_roundtrip_via_memory_fs() {
        let mut doc = RegexDocument::new();
        let mut fs = MemoryFs::new();

        doc.export_csv_to_fs(&mut fs).expect("CSV export");
        doc.export_markdown_to_fs(&mut fs).expect("Markdown export");
        doc.save_project_to_fs(&mut fs).expect("Save .regex.json");

        // 1. Verify CSV output
        let csv_bytes = fs.read_file(CSV_EXPORT_PATH, 128 * 1024).unwrap();
        let csv = core::str::from_utf8(&csv_bytes).unwrap();
        let csv_lines: Vec<&str> = csv.lines().collect();
        assert_eq!(csv_lines.len(), 6, "1 header + 5 matches");
        assert_eq!(
            csv_lines[0],
            "match_index,line,col,byte_start,byte_end,full_match,group_1,group_2,group_3,group_4,replacement"
        );
        assert!(csv.contains("kernel-vfs,2.14.3,kernel-vfs@2.14.3 (INFO on 2026-12-26)"));

        // 2. Verify Markdown Report
        let md_bytes = fs.read_file(MD_EXPORT_PATH, 128 * 1024).unwrap();
        let md = core::str::from_utf8(&md_bytes).unwrap();
        assert!(md.contains("# RegexLab Pattern & Match Report"));
        assert!(md.contains("## Pattern Breakdown (AST Explanation)"));
        assert!(md.contains("## Matches & Capture Groups"));
        assert!(md.contains("## Live Replacement Preview"));
        assert!(md.contains("## Unit Test Assertions"));
        assert!(md.contains("kernel-vfs@2.14.3"));

        // 3. Verify lossless `.regex.json` round-trip with backslashes, quotes, and newlines
        doc.set_pattern(r#"("[^"]+")\s*=\s*(\d+)"#);
        doc.toggle_flag(1); // enable ignore_case
        doc.set_test_text("\"port\" = 8080\n\"workers\" = 4");
        doc.set_replacement("$1 -> $2");
        doc.set_test_input(0, "\"host\" = 1");
        doc.toggle_test_expect(2);
        doc.file_path = String::from("/home/custom.regex.json");
        doc.save_project_to_fs(&mut fs).expect("save custom project");

        let mut restored = RegexDocument::new();
        restored.file_path = String::from("/home/custom.regex.json");
        restored.load_project_from_fs(&fs).expect("load custom project");
        assert_eq!(restored.pattern, doc.pattern);
        assert_eq!(restored.flags, doc.flags);
        assert_eq!(restored.test_text, doc.test_text);
        assert_eq!(restored.replacement, doc.replacement);
        assert_eq!(restored.tests, doc.tests);
        assert_eq!(restored.matches.len(), 2);

        // Also check default path persisted
        assert!(fs.read_file(DEFAULT_PROJECT_PATH, 64 * 1024).is_ok());
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_all_actions_across_all_tabs() {
        let mut doc = RegexDocument::new();
        let mut fs = MemoryFs::new();

        // Check every tab has <= 96 nodes, 35..=80 interactive controls, in-bounds & strictly non-overlapping
        for (ti, tab) in InspectorTab::ALL.iter().copied().enumerate() {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + ti as u32, SemanticAction::Select),
                SemanticOutcome::Ok
            );
            assert_eq!(doc.active_tab, tab);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            assert_strictly_non_overlapping(&tree);
            assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
            assert_ne!(tree.find(NID_APP_CTL).unwrap().states & (CAP_COMMAND | CAP_SET_VALUE), 0);
            assert_eq!(tree.find(NID_PRESET_BASE).unwrap().parent_id, NID_PRESET_LIST);
            assert_eq!(tree.find(NID_STAT_MATCHES).unwrap().role, Role::Slider);
            assert_eq!(tree.find(NID_TEST_TEXT).unwrap().role, Role::Document);
            assert_eq!(tree.find(NID_REPLACE_PREVIEW).unwrap().role, Role::ScrollArea);
            if tab == InspectorTab::Explain {
                assert_eq!(tree.find(NID_EXPLAIN_LIST).unwrap().role, Role::ScrollArea);
                assert_eq!(tree.find(NID_EXPLAIN_ROW_BASE).unwrap().parent_id, NID_EXPLAIN_LIST);
            }
            if tab == InspectorTab::Cheat {
                assert_eq!(tree.find(NID_CHEAT_BASE).unwrap().parent_id, NID_CHEAT_LIST);
            }
            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (35..=80).contains(&interactive),
                "tab {:?}: interactive count {} outside 35..=80 (total {})",
                tab,
                interactive,
                tree.len()
            );
            if tab == InspectorTab::Groups {
                assert_eq!(tree.len(), 57, "default Groups tab total semantic v3 nodes");
                assert_eq!(interactive, 52, "default Groups tab interactive v3 controls");
            }
        }

        // Return to Groups tab and exercise semantic actions end-to-end
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let fp0 = build_semantic_tree(&doc).fingerprint();

        // Navigate matches & groups
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEXT_MATCH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_match, 1);
        assert_ne!(build_semantic_tree(&doc).fingerprint(), fp0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREV_MATCH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_match, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MATCH_CHIP_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_match, 2);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GROUP_ROW_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_group, 3);

        // SetValue on Pattern, TestText, Replace, Path
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATTERN_INPUT, SemanticAction::SetValue(r"(\w+)=(\d+)")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEST_TEXT, SemanticAction::SetValue("cpu=8 ram=64")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REPLACE_INPUT, SemanticAction::SetValue("$1:$2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.matches.len(), 2);
        assert_eq!(doc.replace_result.output, "cpu:8 ram:64");

        // Flags toggle
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FLAG_G, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.matches.len(), 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FLAG_G, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.matches.len(), 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FLAG_I, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FLAG_M, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FLAG_S, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );

        // Apply replacement + Undo + Redo
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APPLY_REPLACE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.test_text, "cpu:8 ram:64");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.test_text, "cpu=8 ram=64");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.test_text, "cpu:8 ram:64");

        // Exports & Save/Load via semantic bus
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/sem.regex.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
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
            handle_semantic_act(&mut doc, &mut fs, NID_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.pattern.is_empty());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pattern, r"(\w+)=(\d+)");

        // ReDoS demo via semantic action + verify tree remains valid
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDOS_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.run_status, RunStatus::StepLimitExceeded);
        let redos_tree = build_semantic_tree(&doc);
        redos_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&redos_tree);

        // Quick chip, Preset, Reset, Explain tab, Tests tab, Cheat tab actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset_idx, Some(2));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUICK_CHIP_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPLAIN_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPLAIN_DN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUN_TESTS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEST_EXPECT_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEST_INPUT_BASE, SemanticAction::SetValue("127.0.0.1:8080")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEST_LOAD_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET_TESTS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CHEAT_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
    }

    #[test]
    fn utf8_multibyte_matching_nesting_guard_and_empty_pattern_semantic_invariants() {
        // UTF-8 multi-byte Korean text + byte/char span safety
        let re = CompiledRegex::compile(r"\[(\w+)\]\s+([^\n]+)", RegexFlags::default()).unwrap();
        let text = "[INFO] 커널 v2.14 준비완료\n[WARN] 네트워크 지연 42ms";
        let out = re.execute(text);
        assert_eq!(out.matches.len(), 2);
        assert_eq!(out.matches[0].group_text(1), Some("INFO"));
        assert_eq!(out.matches[0].group_text(2), Some("커널 v2.14 준비완료"));
        let rep = apply_replacement(text, &out.matches, "$1 => $2");
        assert!(rep.output.contains("INFO => 커널 v2.14 준비완료"));

        // Parser nesting depth guard (prevents bare-metal 64 KiB stack overflow)
        let deep = format!("{}{}", "(".repeat(40), ")".repeat(40));
        assert!(CompiledRegex::compile(&deep, RegexFlags::default()).is_err());

        // Empty pattern still maintains valid 35..=80 interactive non-overlapping semantic tree across all tabs
        let mut doc = RegexDocument::new();
        doc.clear_workspace();
        for tab in InspectorTab::ALL {
            doc.active_tab = tab;
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            assert_strictly_non_overlapping(&tree);
            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (35..=80).contains(&interactive),
                "empty-pattern tab {:?}: interactive {} out of 35..=80",
                tab,
                interactive
            );
        }
    }

    #[test]
    fn hit_ui_covers_all_interactive_semantic_controls_accurately() {
        let mut doc = RegexDocument::new();
        for tab in InspectorTab::ALL {
            doc.active_tab = tab;
            let tree = build_semantic_tree(&doc);
            for node in tree.nodes() {
                if (node.states & ST_INTERACTIVE) != 0
                    && !matches!(node.role, Role::Command | Role::ScrollArea | Role::Slider)
                {
                    let cx = (node.rect.left + node.rect.right) / 2;
                    let cy = (node.rect.top + node.rect.bottom) / 2;
                    assert!(
                        crate::layout::hit_ui(cx, cy, tab).is_some(),
                        "interactive node {} ('{}') at ({cx},{cy}) did not hit UiTarget on tab {:?}",
                        node.id,
                        node.label,
                        tab
                    );
                }
            }
        }
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = RegexDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        assert_ne!(tree.find(NID_STAT_MATCHES).unwrap().states & CAP_ADJUST, 0);
        assert_ne!(tree.find(NID_TEST_TEXT).unwrap().states & CAP_SCROLL, 0);
        assert_ne!(tree.find(NID_REPLACE_PREVIEW).unwrap().states & CAP_SCROLL, 0);

        // 1. Adjust on Match Navigator slider + Scroll on Document / ScrollAreas
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAT_MATCHES, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_match, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAT_MATCHES, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_match, 4);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAT_MATCHES, SemanticAction::SetValue("1")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_match, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEST_TEXT, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.text_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REPLACE_PREVIEW, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.text_scroll, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tab explain")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPLAIN_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.explain_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPLAIN_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.explain_scroll, 0);

        // 2. NID_APP_CTL Command + SetValue fallback across full feature surface
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("preset email")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset_idx, Some(1));

        for cmd in [
            "pattern ([a-z]+)=(\\d+)",
            "append \\b",
            "flags +i",
            "flags -s",
            "flags toggle:m",
            "flags gm",
            "text \"cpu=8\\nram=64\\ndisk=512\"",
            "replace \"$1:$2\"",
            "match next",
            "match prev",
            "match 2",
            "group 1",
            "scroll.text down",
            "scroll.text top",
            "tab explain",
            "scroll.explain down",
            "explain.select 0",
            "tab tests",
            "test.run",
            "test.set idx=1 input=\"cpu=16\"",
            "test.expect idx=1 match",
            "test.load 1",
            "test.reset",
            "tab cheat",
            "cheat 0",
            "chip 1",
            "replace.apply",
            "undo",
            "redo",
            "preset 0",
            "path /home/v3_regex.regex.json",
            "save",
            "clear",
            "load /home/v3_regex.regex.json",
            "export.csv",
            "export.md",
            "redos",
            "reset",
            "tab groups",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command '{cmd}' must succeed"
            );
        }

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "flags xyz", "preset 99", "tab bogus", "match bogus", "group 99", "cheat 99", "chip 99", "test.load 9"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "command '{bad}' should return Unsupported"
            );
        }

        let final_tree = build_semantic_tree(&doc);
        final_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&final_tree);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut doc = RegexDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty(), "startup must emit app.start log");
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("regexlab");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            11,
            Some(SemanticAction::SetValue("preset ipv4")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.preset_idx, Some(2));
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "RegexLab Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = RegexDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"regexlab\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&RegexDocument::new())"
        );
    }
}
