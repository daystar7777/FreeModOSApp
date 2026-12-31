//! RegexLab — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, `35..=80` labeled
//! interactive controls across all 4 tabs, strictly in-bounds pairwise disjoint rects,
//! `NID_APP_CTL` id=1, `Role::Document`, `Role::Slider`, `Role::ScrollArea` + `parent_id`,
//! declarative `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` action router.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_INVOKE, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::layout::{
    self, CHEAT_CARD_COUNT, QUICK_CHIP_COUNT, STATUS_RECT, VISIBLE_EXPLAIN_ROWS,
    VISIBLE_GROUP_ROWS, VISIBLE_MATCH_CHIPS, VISIBLE_TEST_CARDS,
};
use crate::model::{now_ms, truncate_chars, FocusField, InspectorTab, RegexDocument};
use crate::presets::{presets, CHEAT_ENTRIES, PRESET_COUNT, QUICK_CHIPS};
use crate::regex::{RunStatus, MAX_STEPS};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved by app_semantic)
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

pub const NID_PRESET_LIST: u32 = 29;
pub const NID_PRESET_BASE: u32 = 30; // 30..=35 (6 presets, parent = NID_PRESET_LIST)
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

pub const NID_TAB_BASE: u32 = 54; // 54..=57 (Groups, Explain, Tests, Cheat)

// Tab 0 (Groups)
pub const NID_MATCH_CHIP_BASE: u32 = 60; // 60..=65
pub const NID_GROUP_ROW_BASE: u32 = 66;  // 66..=70
pub const NID_EXPLAIN_SUMMARY: u32 = 72;
pub const NID_QUICK_CHIP_BASE: u32 = 74; // 74..=79

// Tab 1 (Explain)
pub const NID_EXPLAIN_UP: u32 = 80;
pub const NID_EXPLAIN_DN: u32 = 81;
pub const NID_EXPLAIN_ROW_BASE: u32 = 82; // 82..=91 (parent = NID_EXPLAIN_LIST)
pub const NID_EXPLAIN_LIST: u32 = 92;

// Tab 2 (Tests)
pub const NID_RUN_TESTS: u32 = 100;
pub const NID_RESET_TESTS: u32 = 101;
pub const NID_TESTS_SUMMARY: u32 = 102;
pub const NID_TEST_EXPECT_BASE: u32 = 104; // 104..=107
pub const NID_TEST_LOAD_BASE: u32 = 108;   // 108..=111
pub const NID_TEST_INPUT_BASE: u32 = 112;  // 112..=115

// Tab 3 (Cheat Sheet)
pub const NID_CHEAT_LIST: u32 = 119;
pub const NID_CHEAT_BASE: u32 = 120; // 120..=131 (parent = NID_CHEAT_LIST)

pub const NID_STATUS: u32 = 140;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "pattern", args: "<REGEX>", summary: "Set regular expression pattern" },
    CommandSpec { verb: "append", args: "<SNIPPET>", summary: "Append regex token to pattern" },
    CommandSpec { verb: "flags", args: "<gims|+i|-g|toggle:m>", summary: "Set or toggle g/i/m/s flags" },
    CommandSpec { verb: "text", args: "<TEXT>", summary: "Set multi-line test text" },
    CommandSpec { verb: "replace", args: "<TEMPLATE>", summary: "Set $0..$9 replacement template" },
    CommandSpec { verb: "replace.apply", args: "", summary: "Apply replacement into test text" },
    CommandSpec { verb: "preset", args: "<0..5|log|email|ipv4|date|env|md>", summary: "Load curated regex preset" },
    CommandSpec { verb: "reset", args: "", summary: "Reset active preset to defaults" },
    CommandSpec { verb: "clear", args: "", summary: "Clear pattern, text, and replacement" },
    CommandSpec { verb: "redos", args: "", summary: "Load ReDoS step-limit guard demo" },
    CommandSpec { verb: "tab", args: "<groups|explain|tests|cheat>", summary: "Switch right inspector tab" },
    CommandSpec { verb: "match", args: "<next|prev|first|last|1..N>", summary: "Navigate or select match" },
    CommandSpec { verb: "group", args: "<0..N>", summary: "Select capture group $0..$N" },
    CommandSpec { verb: "scroll.text", args: "<up|down|top|bottom|+N|-N>", summary: "Scroll test text viewport" },
    CommandSpec { verb: "scroll.explain", args: "<up|down|top|bottom|+N|-N>", summary: "Scroll AST explanation" },
    CommandSpec { verb: "explain.select", args: "<idx>", summary: "Select AST explanation step" },
    CommandSpec { verb: "test.run", args: "", summary: "Run all unit test assertions" },
    CommandSpec { verb: "test.reset", args: "", summary: "Reset unit tests from preset" },
    CommandSpec { verb: "test.set", args: "idx=<1..4> input=<TEXT>", summary: "Update unit test input string" },
    CommandSpec { verb: "test.expect", args: "idx=<1..4> [match|nomatch|toggle]", summary: "Set unit test expectation" },
    CommandSpec { verb: "test.load", args: "<1..4>", summary: "Load unit test input into editor" },
    CommandSpec { verb: "cheat", args: "<0..11>", summary: "Insert cheat-sheet token" },
    CommandSpec { verb: "chip", args: "<0..5>", summary: "Insert quick regex chip" },
    CommandSpec { verb: "path", args: "<PATH>", summary: "Set .regex.json or text file path" },
    CommandSpec { verb: "save", args: "[path]", summary: "Save .regex.json project" },
    CommandSpec { verb: "load", args: "[path]", summary: "Load .regex.json or plain text" },
    CommandSpec { verb: "export.csv", args: "", summary: "Export matches to CSV" },
    CommandSpec { verb: "export.md", args: "", summary: "Export Markdown match report" },
    CommandSpec { verb: "undo", args: "", summary: "Undo last edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo undone edit" },
    CommandSpec { verb: "help", args: "", summary: "List available RegexLab commands" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic v3 schema metrics" },
    CommandSpec { verb: "status", args: "", summary: "Refresh match, step, and test status" },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for RegexLab.
pub fn schema_json(doc: &RegexDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("regexlab", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge inner domain log entries from `src` into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

pub fn build_semantic_tree(doc: &RegexDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let all_presets = presets();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar band, strictly disjoint)
    let ctl_summary = format!(
        "/{}/{} | {}m {}g {}st | {}/{} PASS | tab={}",
        truncate_chars(&doc.pattern, 22),
        doc.flags.as_str(),
        doc.matches.len(),
        doc.group_count,
        doc.steps,
        doc.tests_passed(),
        doc.tests.len(),
        doc.active_tab.label(),
    );
    tree.app_control(layout::app_control_rect(), "RegexLab Control", &ctl_summary);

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

    // 2. Preset Strip (`Role::List` container + 6 child preset buttons) & Telemetry (Match Slider + 2 labels)
    tree.list(
        NID_PRESET_LIST,
        layout::preset_list_rect(),
        "Regex Presets",
        &doc.preset_name,
    );
    for i in 0..PRESET_COUNT {
        let lbl = format!("Preset: {}", all_presets[i].short_name);
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE;
        if doc.preset_idx == Some(i) {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_PRESET_BASE + i as u32,
            NID_PRESET_LIST,
            Role::Button,
            st,
            layout::preset_rect(i),
            &lbl,
            "",
        );
    }

    let match_val = if doc.compile_error.is_some() {
        String::from("Syntax Error")
    } else if doc.matches.is_empty() {
        String::from("0 matches")
    } else {
        format!("{}/{} matches", doc.selected_match + 1, doc.matches.len())
    };
    tree.slider(
        NID_STAT_MATCHES,
        layout::stat_matches_rect(),
        "Match Navigator",
        &match_val,
        !doc.matches.is_empty(),
        false,
    );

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

    // 4. Left Workbench (Document with CAP_SET_VALUE | CAP_SCROLL + ScrollArea Replace Preview)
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
    tree.document(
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
    tree.scrollarea(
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
            tree.scrollarea(
                NID_EXPLAIN_LIST,
                layout::explain_list_rect(),
                "AST Token Breakdown",
                &format!("{} tokens (row {})", doc.explain_steps.len(), doc.explain_scroll + 1),
            );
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
                    tree.list_item_in(
                        NID_EXPLAIN_ROW_BASE + row as u32,
                        NID_EXPLAIN_LIST,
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
            tree.list(
                NID_CHEAT_LIST,
                layout::cheat_list_rect(),
                "Regex Cheat Sheet",
                &format!("{} tokens", CHEAT_CARD_COUNT),
            );
            for (i, entry) in CHEAT_ENTRIES.iter().enumerate().take(CHEAT_CARD_COUNT) {
                let lbl = format!("Insert {} ({})", entry.token, entry.title);
                tree.push_child(
                    NID_CHEAT_BASE + i as u32,
                    NID_CHEAT_LIST,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                    layout::cheat_card_rect(i),
                    &lbl,
                    "",
                );
            }
        }
    }

    // 7. Bottom Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_preset_arg(arg: &str) -> Option<usize> {
    let s = arg.trim().to_ascii_lowercase();
    if let Ok(n) = s.parse::<usize>() {
        return (n < PRESET_COUNT).then_some(n);
    }
    match s.as_str() {
        "log" | "semver" | "logs" => Some(0),
        "email" | "mail" => Some(1),
        "ipv4" | "ip" | "socket" => Some(2),
        "date" | "dates" | "iso" => Some(3),
        "env" | "kv" | "keyval" => Some(4),
        "md" | "markdown" | "links" => Some(5),
        _ => None,
    }
}

fn parse_tab_arg(arg: &str) -> Option<InspectorTab> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "groups" | "group" | "0" => Some(InspectorTab::Groups),
        "explain" | "ast" | "1" => Some(InspectorTab::Explain),
        "tests" | "test" | "2" => Some(InspectorTab::Tests),
        "cheat" | "cheatsheet" | "3" => Some(InspectorTab::Cheat),
        _ => None,
    }
}

fn handle_match_adjust(doc: &mut RegexDocument, raw: &str) -> SemanticOutcome {
    if doc.matches.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "next") {
        doc.next_match();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "prev") {
        doc.prev_match();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "first") || verb_eq(s, "top") || verb_eq(s, "home") {
        doc.select_match(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "last") || verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.select_match(doc.matches.len() - 1);
        return SemanticOutcome::Ok;
    }
    let cur_1based = (doc.selected_match + 1) as i32;
    let max_1based = doc.matches.len() as i32;
    let Some(next_1based) = parse_adjust_delta(s, cur_1based, 1, 1, max_1based) else {
        return SemanticOutcome::Unsupported;
    };
    doc.select_match((next_1based - 1).max(0) as usize);
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `RegexDocument` and `FsBackend`.
pub fn execute_command<F: FsBackend>(
    doc: &mut RegexDocument,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "pattern") {
        let val = parse_kv_arg(args, "pattern").unwrap_or_else(|| unquote(args));
        doc.set_pattern(val);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pattern", "regex", val);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "append") {
        let val = parse_kv_arg(args, "token").unwrap_or_else(|| unquote(args));
        if val.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.append_pattern_snippet(val);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "append", "regex", val);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "flags") {
        let val = parse_kv_arg(args, "flags").unwrap_or(args);
        return if doc.set_flags_spec(val) {
            let fs_str = doc.flags.as_str();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "flags", "regex", &fs_str);
            SemanticOutcome::Ok
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.flags", val, "expected gims|+i|-g|toggle:m");
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "text") {
        let val = parse_kv_arg(args, "text").unwrap_or_else(|| unquote(args));
        // Allow `\n` escape inside single-line semantic commands for multi-line test text
        let expanded = val.replace("\\n", "\n");
        doc.set_test_text(&expanded);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "text", "editor", &format!("{}B", doc.test_text.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "replace") {
        let val = parse_kv_arg(args, "template").unwrap_or_else(|| unquote(args));
        doc.set_replacement(val);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "replace", "template", val);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "replace.apply") {
        doc.apply_replacement_to_text();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "replace.apply", "editor", "applied");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "preset") {
        let val = parse_kv_arg(args, "preset").unwrap_or(args);
        let Some(idx) = parse_preset_arg(val) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.preset", val, "expected 0..5|log|email|ipv4|date|env|md");
            return SemanticOutcome::Unsupported;
        };
        doc.load_preset(idx);
        let pname = doc.preset_name.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset", &pname, &format!("idx={idx}"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "reset") {
        doc.reset_current_preset();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "reset", "preset", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "clear") {
        doc.clear_workspace();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "clear", "workspace", "cleared");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redos") {
        doc.load_redos_demo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redos", "guard", &format!("{} steps", doc.steps));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "tab") {
        let val = parse_kv_arg(args, "tab").unwrap_or(args);
        let Some(tab) = parse_tab_arg(val) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.tab", val, "expected groups|explain|tests|cheat");
            return SemanticOutcome::Unsupported;
        };
        doc.active_tab = tab;
        doc.status = format!("Inspector tab: {}", tab.label());
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", "inspector", tab.label());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "match") {
        let out = handle_match_adjust(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "match", "navigator", &format!("#{}", doc.selected_match + 1));
        }
        return out;
    }
    if verb_eq(verb, "group") {
        let val = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let clean = val.strip_prefix('$').unwrap_or(val);
        let Ok(g) = clean.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if g > doc.group_count {
            return SemanticOutcome::Unsupported;
        }
        doc.select_group(g);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "group", "captures", &format!("${g}"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "scroll.text") {
        return if doc.scroll_text_cmd(args) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "scroll.text", "editor", &format!("line={}", doc.text_scroll));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "scroll.explain") {
        return if doc.scroll_explain_cmd(args) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "scroll.explain", "ast", &format!("row={}", doc.explain_scroll));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "explain.select") {
        let val = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = val.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let Some(st) = doc.explain_steps.get(idx) else {
            return SemanticOutcome::Unsupported;
        };
        doc.selected_explain = idx;
        doc.status = format!("AST `{}` -> {}", st.token, st.summary);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "explain.select", "ast", &format!("idx={idx}"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "test.run") {
        doc.run_all_tests();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "test.run", "tests", &format!("{}/{}", doc.tests_passed(), doc.tests.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "test.reset") {
        doc.reset_tests_from_preset();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "test.reset", "tests", "reset");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "test.set") {
        let Some(idx_s) = parse_kv_arg(args, "idx") else {
            return SemanticOutcome::Unsupported;
        };
        let Some(inp) = parse_kv_arg(args, "input") else {
            return SemanticOutcome::Unsupported;
        };
        let Ok(n) = idx_s.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if n == 0 || n > doc.tests.len() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_test_input(n - 1, inp);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "test.set", &format!("test#{n}"), inp);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "test.expect") {
        let (idx_s, mode) = if let Some(i_s) = parse_kv_arg(args, "idx") {
            (i_s, parse_kv_arg(args, "mode").unwrap_or("toggle"))
        } else {
            let (first, rest) = parse_command_line(args);
            (first, if rest.is_empty() { "toggle" } else { rest })
        };
        let Ok(n) = idx_s.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if n == 0 || n > doc.tests.len() {
            return SemanticOutcome::Unsupported;
        }
        let idx = n - 1;
        let want = if verb_eq(mode, "toggle") {
            !doc.tests[idx].expect_match
        } else if verb_eq(mode, "match") || verb_eq(mode, "true") || mode == "1" {
            true
        } else if verb_eq(mode, "nomatch") || verb_eq(mode, "false") || mode == "0" {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if want != doc.tests[idx].expect_match {
            doc.toggle_test_expect(idx);
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "test.expect", &format!("test#{n}"), if want { "match" } else { "nomatch" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "test.load") {
        let val = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(n) = val.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if n == 0 || n > doc.tests.len() {
            return SemanticOutcome::Unsupported;
        }
        doc.load_test_into_editor(n - 1);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "test.load", &format!("test#{n}"), "loaded");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cheat") {
        let val = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = val.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= CHEAT_CARD_COUNT {
            return SemanticOutcome::Unsupported;
        }
        doc.insert_cheat_entry(idx);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cheat", "pattern", CHEAT_ENTRIES[idx].token);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "chip") {
        let val = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = val.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= QUICK_CHIP_COUNT {
            return SemanticOutcome::Unsupported;
        }
        doc.insert_quick_chip(idx);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "chip", "pattern", QUICK_CHIPS[idx].0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set to {}", doc.file_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "path", "project", p);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "save") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "load") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.csv") {
        if let Err(e) = doc.export_csv_to_fs(fs) {
            doc.status = format!("CSV export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.md") {
        if let Err(e) = doc.export_markdown_to_fs(fs) {
            doc.status = format!("MD export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        doc.undo();
        let st = doc.status.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "history", &st);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        let st = doc.status.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "history", &st);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "schema", &format!("{} cmds", COMMANDS.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands, {} bytes JSON (<= 8192)",
            COMMANDS.len(),
            js.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "v3", &format!("{}B", js.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        doc.update_status_summary();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "regexlab", "ok");
        return SemanticOutcome::Ok;
    }

    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` across all 8 `SemanticAction` variants
/// (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut RegexDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_PRESET_LIST => SemanticOutcome::Unsupported,
        id if (NID_PRESET_BASE..NID_PRESET_BASE + PRESET_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.load_preset((id - NID_PRESET_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_STAT_MATCHES => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_match_adjust(doc, arg)
            }
            SemanticAction::Invoke => {
                doc.next_match();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_text_cmd(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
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
        NID_REPLACE_PREVIEW => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_text_cmd(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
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
        NID_EXPLAIN_LIST => {
            if doc.active_tab != InspectorTab::Explain {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if doc.scroll_explain_cmd(dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => {
                    doc.focus = FocusField::None;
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
        NID_CHEAT_LIST => SemanticOutcome::Unsupported,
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
        NID_STAT_STEPS | NID_STAT_TESTS | NID_EXPLAIN_SUMMARY | NID_TESTS_SUMMARY | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
