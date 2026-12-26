//! RegexLab — OS-Native Semantic UI tree builder (`<= 96` nodes, `35..=80` labeled
//! interactive controls across all 4 tabs, strictly in-bounds pairwise disjoint rects)
//! and `OP_SEMANTIC_ACT` action router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::layout::{
    self, CHEAT_CARD_COUNT, QUICK_CHIP_COUNT, STATUS_RECT, VISIBLE_EXPLAIN_ROWS,
    VISIBLE_GROUP_ROWS, VISIBLE_MATCH_CHIPS, VISIBLE_TEST_CARDS,
};
use crate::model::{truncate_chars, FocusField, InspectorTab, RegexDocument};
use crate::presets::{presets, CHEAT_ENTRIES, PRESET_COUNT, QUICK_CHIPS};
use crate::regex::{RunStatus, MAX_STEPS};

// Stable unique non-zero semantic node IDs
pub const NID_PATH_INPUT: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_CSV: u32 = 13;
pub const NID_EXPORT_MD: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_PREV_MATCH: u32 = 17;
pub const NID_NEXT_MATCH: u32 = 18;
pub const NID_REDOS_DEMO: u32 = 19;
pub const NID_RESET: u32 = 20;
pub const NID_CLEAR: u32 = 21;

pub const NID_PRESET_BASE: u32 = 30; // 30..35 (6 presets)
pub const NID_STAT_MATCHES: u32 = 36;
pub const NID_STAT_STEPS: u32 = 37;
pub const NID_STAT_TESTS: u32 = 38;

pub const NID_PATTERN_INPUT: u32 = 40;
pub const NID_FLAG_G: u32 = 41;
pub const NID_FLAG_I: u32 = 42;
pub const NID_FLAG_M: u32 = 43;
pub const NID_FLAG_S: u32 = 44;

pub const NID_TEXT_SCROLL_UP: u32 = 46;
pub const NID_TEXT_SCROLL_DN: u32 = 47;
pub const NID_TEST_TEXT: u32 = 48;
pub const NID_REPLACE_INPUT: u32 = 49;
pub const NID_APPLY_REPLACE: u32 = 50;
pub const NID_REPLACE_PREVIEW: u32 = 51;

pub const NID_TAB_BASE: u32 = 54; // 54..57 (Groups, Explain, Tests, Cheat)

// Tab 0 (Groups)
pub const NID_MATCH_CHIP_BASE: u32 = 60; // 60..65
pub const NID_GROUP_ROW_BASE: u32 = 66;  // 66..71
pub const NID_EXPLAIN_SUMMARY: u32 = 72;
pub const NID_QUICK_CHIP_BASE: u32 = 74; // 74..79

// Tab 1 (Explain)
pub const NID_EXPLAIN_UP: u32 = 80;
pub const NID_EXPLAIN_DN: u32 = 81;
pub const NID_EXPLAIN_ROW_BASE: u32 = 82; // 82..91

// Tab 2 (Tests)
pub const NID_RUN_TESTS: u32 = 100;
pub const NID_RESET_TESTS: u32 = 101;
pub const NID_TESTS_SUMMARY: u32 = 102;
pub const NID_TEST_EXPECT_BASE: u32 = 104; // 104..107
pub const NID_TEST_LOAD_BASE: u32 = 108;   // 108..111
pub const NID_TEST_INPUT_BASE: u32 = 112;  // 112..115

// Tab 3 (Cheat Sheet)
pub const NID_CHEAT_BASE: u32 = 120; // 120..131

pub const NID_STATUS: u32 = 140;

pub fn build_semantic_tree(doc: &RegexDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let all_presets = presets();

    // 1. Top Toolbar (12 interactive controls)
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(NID_SAVE, layout::save_rect(), "Save Project (.regex.json)", true, false);
    tree.button(NID_LOAD, layout::load_rect(), "Load Project (.regex.json)", true, false);
    tree.button(
        NID_EXPORT_CSV,
        layout::export_csv_rect(),
        "Export Matches CSV (/home/regex_matches.csv)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_MD,
        layout::export_md_rect(),
        "Export Markdown Report (/home/regex_report.md)",
        true,
        false,
    );
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(
        NID_PREV_MATCH,
        layout::prev_match_rect(),
        "Previous Match",
        !doc.matches.is_empty(),
        false,
    );
    tree.button(
        NID_NEXT_MATCH,
        layout::next_match_rect(),
        "Next Match",
        !doc.matches.is_empty(),
        false,
    );
    tree.button(
        NID_REDOS_DEMO,
        layout::redos_demo_rect(),
        "ReDoS Step Limit Guard Demo",
        true,
        doc.run_status == RunStatus::StepLimitExceeded,
    );
    tree.button(NID_RESET, layout::reset_rect(), "Reset Active Preset", true, false);
    tree.button(NID_CLEAR, layout::clear_rect(), "Clear Workspace", true, false);

    // 2. Preset Strip + Telemetry (6 interactive + 3 labels)
    for i in 0..PRESET_COUNT {
        let lbl = format!("Preset: {}", all_presets[i].short_name);
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            true,
            doc.preset_idx == Some(i),
        );
    }

    let match_val = if doc.compile_error.is_some() {
        String::from("Syntax Error")
    } else {
        format!("{} matches", doc.matches.len())
    };
    tree.label_val(NID_STAT_MATCHES, layout::stat_matches_rect(), "Match Count", &match_val);

    let step_val = if doc.run_status == RunStatus::StepLimitExceeded {
        format!("LIMIT {MAX_STEPS}")
    } else {
        format!("{} steps", doc.steps)
    };
    tree.label_val(NID_STAT_STEPS, layout::stat_steps_rect(), "Execution Steps", &step_val);

    let test_val = format!("{}/{} PASS", doc.tests_passed(), doc.tests.len());
    tree.label_val(NID_STAT_TESTS, layout::stat_tests_rect(), "Unit Tests", &test_val);

    // 3. Pattern Bar & Flags (5 interactive controls)
    tree.textbox(
        NID_PATTERN_INPUT,
        layout::pattern_input_rect(),
        "Regular Expression Pattern",
        &doc.pattern,
        doc.focus == FocusField::Pattern,
    );
    tree.checkbox(NID_FLAG_G, layout::flag_rect(0), "Flag g (Global)", doc.flags.global, true);
    tree.checkbox(
        NID_FLAG_I,
        layout::flag_rect(1),
        "Flag i (Ignore Case)",
        doc.flags.ignore_case,
        true,
    );
    tree.checkbox(
        NID_FLAG_M,
        layout::flag_rect(2),
        "Flag m (Multiline)",
        doc.flags.multiline,
        true,
    );
    tree.checkbox(
        NID_FLAG_S,
        layout::flag_rect(3),
        "Flag s (DotAll)",
        doc.flags.dot_all,
        true,
    );

    // 4. Left Workbench (5 interactive controls + 1 preview panel)
    tree.button(
        NID_TEXT_SCROLL_UP,
        layout::text_scroll_up_rect(),
        "Scroll Test Text Up",
        doc.text_scroll > 0,
        false,
    );
    tree.button(
        NID_TEXT_SCROLL_DN,
        layout::text_scroll_dn_rect(),
        "Scroll Test Text Down",
        true,
        false,
    );
    tree.textbox(
        NID_TEST_TEXT,
        layout::test_text_rect(),
        "Multi-Line Test Text",
        &truncate_chars(&doc.test_text, 88),
        doc.focus == FocusField::TestText,
    );
    tree.textbox(
        NID_REPLACE_INPUT,
        layout::replace_input_rect(),
        "Replacement Template ($0..$9, $$)",
        &doc.replacement,
        doc.focus == FocusField::Replace,
    );
    tree.button(
        NID_APPLY_REPLACE,
        layout::apply_replace_rect(),
        "Apply Replacement To Test Text",
        !doc.matches.is_empty(),
        false,
    );
    tree.panel(
        NID_REPLACE_PREVIEW,
        layout::replace_preview_rect(),
        "Live Replacement Preview",
        &truncate_chars(&doc.replace_result.output, 88),
    );

    // 5. Right Inspector Tabs (4 interactive tabs)
    for (i, tab) in InspectorTab::ALL.iter().copied().enumerate() {
        let lbl = format!("Tab: {}", tab.label());
        tree.tab(
            NID_TAB_BASE + i as u32,
            layout::tab_rect(i),
            &lbl,
            doc.active_tab == tab,
            false,
        );
    }

    // 6. Right Inspector Active Tab Body
    match doc.active_tab {
        InspectorTab::Groups => {
            let offset = doc.match_chip_offset();
            for i in 0..VISIBLE_MATCH_CHIPS {
                let mi = offset + i;
                let exists = mi < doc.matches.len();
                let lbl = if exists {
                    format!("Select Match #{}", mi + 1)
                } else {
                    format!("Match Slot #{}", mi + 1)
                };
                tree.button(
                    NID_MATCH_CHIP_BASE + i as u32,
                    layout::match_chip_rect(i),
                    &lbl,
                    exists,
                    exists && doc.selected_match == mi,
                );
            }

            let cur_match = doc.selected_match_record();
            for g in 0..VISIBLE_GROUP_ROWS {
                let lbl = if g == 0 {
                    String::from("Capture $0 (Full Match)")
                } else {
                    format!("Capture Group ${g}")
                };
                let val = match cur_match {
                    Some(m) if g <= doc.group_count => match m.group_text(g) {
                        Some(txt) => truncate_chars(txt, 60),
                        None => String::from("<unmatched>"),
                    },
                    _ => String::from("-"),
                };
                tree.list_item(
                    NID_GROUP_ROW_BASE + g as u32,
                    layout::group_row_rect(g),
                    &lbl,
                    &val,
                    g == doc.selected_group && g <= doc.group_count,
                );
            }

            let exp_val = if let Some((off, ref msg)) = doc.compile_error {
                format!("Error @{off}: {msg}")
            } else if doc.run_status == RunStatus::StepLimitExceeded {
                format!("ReDoS Step Limit Guard halted at {} steps", doc.steps)
            } else {
                let mut summary = String::new();
                for (i, st) in doc.explain_steps.iter().take(3).enumerate() {
                    if i > 0 {
                        summary.push_str(" | ");
                    }
                    summary.push_str(&st.token);
                    summary.push(':');
                    summary.push_str(&st.summary);
                }
                truncate_chars(&summary, 88)
            };
            tree.panel(
                NID_EXPLAIN_SUMMARY,
                layout::explain_summary_rect(),
                "Pattern AST Explanation Summary",
                &exp_val,
            );

            for (i, &(_, desc)) in QUICK_CHIPS.iter().enumerate() {
                tree.button(
                    NID_QUICK_CHIP_BASE + i as u32,
                    layout::quick_chip_rect(i),
                    desc,
                    true,
                    false,
                );
            }
        }
        InspectorTab::Explain => {
            tree.button(
                NID_EXPLAIN_UP,
                layout::explain_up_rect(),
                "Scroll Explanation Up",
                doc.explain_scroll > 0,
                false,
            );
            tree.button(
                NID_EXPLAIN_DN,
                layout::explain_dn_rect(),
                "Scroll Explanation Down",
                doc.explain_scroll + VISIBLE_EXPLAIN_ROWS < doc.explain_steps.len(),
                false,
            );
            for row in 0..VISIBLE_EXPLAIN_ROWS {
                let idx = doc.explain_scroll + row;
                if let Some(st) = doc.explain_steps.get(idx) {
                    let lbl = format!("AST Token {}: {}", idx + 1, truncate_chars(&st.token, 24));
                    tree.list_item(
                        NID_EXPLAIN_ROW_BASE + row as u32,
                        layout::explain_row_rect(row),
                        &lbl,
                        &truncate_chars(&st.summary, 64),
                        doc.selected_explain == idx,
                    );
                }
            }
            for (i, &(_, desc)) in QUICK_CHIPS.iter().enumerate() {
                tree.button(
                    NID_QUICK_CHIP_BASE + i as u32,
                    layout::quick_chip_rect(i),
                    desc,
                    true,
                    false,
                );
            }
        }
        InspectorTab::Tests => {
            tree.button(
                NID_RUN_TESTS,
                layout::run_tests_rect(),
                "Run All Unit Assertions",
                true,
                false,
            );
            tree.button(
                NID_RESET_TESTS,
                layout::reset_tests_rect(),
                "Reset Preset Unit Tests",
                true,
                false,
            );
            let sum = format!("{}/{} assertions passing", doc.tests_passed(), doc.tests.len());
            tree.label_val(
                NID_TESTS_SUMMARY,
                layout::tests_summary_rect(),
                "Test Suite Summary",
                &sum,
            );

            for i in 0..VISIBLE_TEST_CARDS.min(doc.tests.len()) {
                let tc = &doc.tests[i];
                let passed = doc.test_evals.get(i).map(|e| e.passed).unwrap_or(false);
                let exp_lbl = format!(
                    "Test #{} Expect Match ({})",
                    i + 1,
                    if passed { "PASS" } else { "FAIL" }
                );
                tree.checkbox(
                    NID_TEST_EXPECT_BASE + i as u32,
                    layout::test_expect_rect(i),
                    &exp_lbl,
                    tc.expect_match,
                    true,
                );
                let load_lbl = format!("Load Test #{} Into Editor", i + 1);
                tree.button(
                    NID_TEST_LOAD_BASE + i as u32,
                    layout::test_load_rect(i),
                    &load_lbl,
                    true,
                    false,
                );
                let inp_lbl = format!("Test #{} Input: {}", i + 1, tc.label);
                tree.textbox(
                    NID_TEST_INPUT_BASE + i as u32,
                    layout::test_input_rect(i),
                    &inp_lbl,
                    &tc.input,
                    doc.focus == FocusField::TestCase(i),
                );
            }
        }
        InspectorTab::Cheat => {
            for (i, entry) in CHEAT_ENTRIES.iter().enumerate().take(CHEAT_CARD_COUNT) {
                let lbl = format!("Insert {} ({})", entry.token, entry.title);
                tree.button(
                    NID_CHEAT_BASE + i as u32,
                    layout::cheat_card_rect(i),
                    &lbl,
                    true,
                    false,
                );
            }
        }
    }

    // 7. Bottom Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut RegexDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v);
                doc.focus = FocusField::FilePath;
                doc.status = format!("Path set to {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_project_to_fs(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_project_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_CSV => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_csv_to_fs(fs) {
                    doc.status = format!("CSV export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_MD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_markdown_to_fs(fs) {
                    doc.status = format!("MD export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                doc.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_MATCH => match action {
            SemanticAction::Invoke => {
                doc.prev_match();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_MATCH => match action {
            SemanticAction::Invoke => {
                doc.next_match();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDOS_DEMO => match action {
            SemanticAction::Invoke => {
                doc.load_redos_demo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET => match action {
            SemanticAction::Invoke => {
                doc.reset_current_preset();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR => match action {
            SemanticAction::Invoke => {
                doc.clear_workspace();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + PRESET_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.load_preset((id - NID_PRESET_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_PATTERN_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Pattern;
                doc.set_pattern(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Pattern;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLAG_G | NID_FLAG_I | NID_FLAG_M | NID_FLAG_S => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_flag((node_id - NID_FLAG_G) as usize);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TEXT_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                doc.scroll_text(-2);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TEXT_SCROLL_DN => match action {
            SemanticAction::Invoke => {
                doc.scroll_text(2);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TEST_TEXT => match action {
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::TestText;
                doc.set_test_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TestText;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REPLACE_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Replace;
                doc.set_replacement(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Replace;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_APPLY_REPLACE => match action {
            SemanticAction::Invoke => {
                doc.apply_replacement_to_text();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TAB_BASE..NID_TAB_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.active_tab = InspectorTab::from_index((id - NID_TAB_BASE) as usize);
                doc.status = format!("Inspector tab: {}", doc.active_tab.label());
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_MATCH_CHIP_BASE..NID_MATCH_CHIP_BASE + VISIBLE_MATCH_CHIPS as u32)
            .contains(&id) =>
        {
            if doc.active_tab != InspectorTab::Groups {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let mi = doc.match_chip_offset() + (id - NID_MATCH_CHIP_BASE) as usize;
                    if mi < doc.matches.len() {
                        doc.select_match(mi);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_GROUP_ROW_BASE..NID_GROUP_ROW_BASE + VISIBLE_GROUP_ROWS as u32)
            .contains(&id) =>
        {
            if doc.active_tab != InspectorTab::Groups {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.select_group((id - NID_GROUP_ROW_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_QUICK_CHIP_BASE..NID_QUICK_CHIP_BASE + QUICK_CHIP_COUNT as u32)
            .contains(&id) =>
        {
            if !matches!(doc.active_tab, InspectorTab::Groups | InspectorTab::Explain) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    doc.insert_quick_chip((id - NID_QUICK_CHIP_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_EXPLAIN_UP => {
            if doc.active_tab != InspectorTab::Explain {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    doc.scroll_explain(-3);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_EXPLAIN_DN => {
            if doc.active_tab != InspectorTab::Explain {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    doc.scroll_explain(3);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_EXPLAIN_ROW_BASE..NID_EXPLAIN_ROW_BASE + VISIBLE_EXPLAIN_ROWS as u32)
            .contains(&id) =>
        {
            if doc.active_tab != InspectorTab::Explain {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = doc.explain_scroll + (id - NID_EXPLAIN_ROW_BASE) as usize;
                    if let Some(st) = doc.explain_steps.get(idx) {
                        doc.selected_explain = idx;
                        doc.status = format!("AST `{}` -> {}", st.token, st.summary);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_RUN_TESTS => {
            if doc.active_tab != InspectorTab::Tests {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    doc.run_all_tests();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_RESET_TESTS => {
            if doc.active_tab != InspectorTab::Tests {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    doc.reset_tests_from_preset();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_TEST_EXPECT_BASE..NID_TEST_EXPECT_BASE + VISIBLE_TEST_CARDS as u32)
            .contains(&id) =>
        {
            if doc.active_tab != InspectorTab::Tests {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    doc.toggle_test_expect((id - NID_TEST_EXPECT_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_TEST_LOAD_BASE..NID_TEST_LOAD_BASE + VISIBLE_TEST_CARDS as u32)
            .contains(&id) =>
        {
            if doc.active_tab != InspectorTab::Tests {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    doc.load_test_into_editor((id - NID_TEST_LOAD_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_TEST_INPUT_BASE..NID_TEST_INPUT_BASE + VISIBLE_TEST_CARDS as u32)
            .contains(&id) =>
        {
            if doc.active_tab != InspectorTab::Tests {
                return SemanticOutcome::NotFound;
            }
            let idx = (id - NID_TEST_INPUT_BASE) as usize;
            match action {
                SemanticAction::SetValue(v) => {
                    doc.focus = FocusField::TestCase(idx);
                    doc.set_test_input(idx, v);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    doc.focus = FocusField::TestCase(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_CHEAT_BASE..NID_CHEAT_BASE + CHEAT_CARD_COUNT as u32).contains(&id) => {
            if doc.active_tab != InspectorTab::Cheat {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    doc.insert_cheat_entry((id - NID_CHEAT_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
