//! PromptBench — OS-Native Semantic Control v3 tree builder (`66` nodes on default 6-case
//! suite, strictly `<= 96`, unique IDs, zero overlap, `NID_APP_CTL` `id=1`, `Role::ScrollArea`
//! with `parent_id`, `Role::Slider` controls, declarative `COMMANDS` + `schema_json`, and strict
//! API-key / secret redaction) and `OP_SEMANTIC_ACT` router handling all 8 `SemanticAction` variants.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_SCROLL,
    CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SECRET, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{
    BenchDocument, EXPORT_CSV_PATH, EXPORT_MD_PATH, EXPORT_PDF_PATH, VISIBLE_CASE_ROWS,
};
use crate::layout::{self, APP_CTL_RECT, CASE_LIST_HDR_RECT, STATUS_RECT};
use crate::model::{
    contains_any_secret, format_tenths, format_usd_from_micro, is_sensitive_var_name,
    redact_if_secret, FocusField, ModelProfile, RubricScores, RubricSide, WinnerOverride,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved by `app_semantic`)
pub const NID_RUN_EVAL: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_CSV: u32 = 13;
pub const NID_EXPORT_MD: u32 = 14;
pub const NID_EXPORT_PDF: u32 = 15;
pub const NID_UNDO: u32 = 16;
pub const NID_REDO: u32 = 17;
pub const NID_TOGGLE_DIFF: u32 = 18;
pub const NID_RESET_DEMO: u32 = 19;
pub const NID_MODEL_BASE: u32 = 20; // 20..=24 (5 models)

pub const NID_ADD_CASE: u32 = 30;
pub const NID_DUP_CASE: u32 = 31;
pub const NID_DEL_CASE: u32 = 32;
pub const NID_CASE_LIST: u32 = 33; // ScrollArea parent for visible cases
pub const NID_CASE_BASE: u32 = 34; // 34..=40 (up to 7 visible case rows)
pub const NID_CASE_PREV: u32 = 42;
pub const NID_CASE_NEXT: u32 = 43;
pub const NID_PATH_INPUT: u32 = 44;

pub const NID_PROMPT_A: u32 = 50;
pub const NID_PROMPT_B: u32 = 51;
pub const NID_CASE_INPUT: u32 = 52;
pub const NID_OUTPUT_A: u32 = 53;
pub const NID_OUTPUT_B: u32 = 54;
pub const NID_DIFF_SCROLL_UP: u32 = 55;
pub const NID_DIFF_SCROLL_DOWN: u32 = 56;

pub const NID_ASSERT_CONTAINS_CHK: u32 = 60;
pub const NID_ASSERT_CONTAINS_INPUT: u32 = 61;
pub const NID_ASSERT_JSON_CHK: u32 = 62;
pub const NID_ASSERT_MAXTOK_CHK: u32 = 63;
pub const NID_ASSERT_MAXTOK_DEC: u32 = 64;
pub const NID_ASSERT_MAXTOK_INC: u32 = 65;
pub const NID_ASSERT_SECRET_CHK: u32 = 66;
pub const NID_ASSERT_MAXTOK_SLIDER: u32 = 67;

pub const NID_RUBRIC_TARGET_A: u32 = 70;
pub const NID_RUBRIC_TARGET_B: u32 = 71;
pub const NID_RUBRIC_DEC_BASE: u32 = 72; // 72..=75 (4 axes)
pub const NID_RUBRIC_INC_BASE: u32 = 76; // 76..=79 (4 axes)

pub const NID_WINNER_AUTO: u32 = 80;
pub const NID_WINNER_A: u32 = 81;
pub const NID_WINNER_TIE: u32 = 82;
pub const NID_WINNER_B: u32 = 83;
pub const NID_RUBRIC_SLIDER_BASE: u32 = 84; // 84..=87 (4 rubric axis sliders)

// Non-interactive summary telemetry nodes
pub const NID_WIN_RATE_SUMMARY: u32 = 90;
pub const NID_SCORE_SUMMARY: u32 = 91;
pub const NID_COST_SUMMARY: u32 = 92;
pub const NID_STATUS: u32 = 93;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "eval.run",
        args: "",
        summary: "Run offline A/B evaluation across all cases",
    },
    CommandSpec {
        verb: "model",
        args: "<flash|pro|sonnet|4o-mini|ollama>",
        summary: "Select LLM pricing and latency profile",
    },
    CommandSpec {
        verb: "prompt.a",
        args: "<TEXT>",
        summary: "Set System Prompt A template",
    },
    CommandSpec {
        verb: "prompt.b",
        args: "<TEXT>",
        summary: "Set System Prompt B template",
    },
    CommandSpec {
        verb: "var.set",
        args: "<key>=<val>",
        summary: "Set template variable (secrets redacted)",
    },
    CommandSpec {
        verb: "var.clear",
        args: "",
        summary: "Clear all prompt template variables",
    },
    CommandSpec {
        verb: "case.select",
        args: "<idx|#id|name>",
        summary: "Select benchmark case",
    },
    CommandSpec {
        verb: "case.add",
        args: "",
        summary: "Add custom benchmark case",
    },
    CommandSpec {
        verb: "case.dup",
        args: "",
        summary: "Duplicate selected case",
    },
    CommandSpec {
        verb: "case.delete",
        args: "",
        summary: "Delete selected case",
    },
    CommandSpec {
        verb: "case.input",
        args: "<TEXT>",
        summary: "Set active case input prompt",
    },
    CommandSpec {
        verb: "case.output_a",
        args: "<TEXT>",
        summary: "Set Variant A output text",
    },
    CommandSpec {
        verb: "case.output_b",
        args: "<TEXT>",
        summary: "Set Variant B output text",
    },
    CommandSpec {
        verb: "case.scroll",
        args: "<up|down|top|bottom>",
        summary: "Scroll benchmark case list",
    },
    CommandSpec {
        verb: "assert.contains",
        args: "<on|off|toggle> [needle=<T>]",
        summary: "Configure contains assertion",
    },
    CommandSpec {
        verb: "assert.json",
        args: "<on|off|toggle>",
        summary: "Toggle strict JSON assertion",
    },
    CommandSpec {
        verb: "assert.max_tokens",
        args: "<on|off|toggle|+N|-N|=N>",
        summary: "Toggle or adjust max_tokens limit",
    },
    CommandSpec {
        verb: "assert.secret",
        args: "<on|off|toggle>",
        summary: "Toggle no_secret_leak assertion",
    },
    CommandSpec {
        verb: "rubric.side",
        args: "<a|b>",
        summary: "Target Variant A or B for rubric",
    },
    CommandSpec {
        verb: "rubric.set",
        args: "<accuracy|format|safety|concise> <1..5|+N|-N>",
        summary: "Set or adjust rubric score",
    },
    CommandSpec {
        verb: "winner",
        args: "<auto|a|tie|b>",
        summary: "Set manual winner override",
    },
    CommandSpec {
        verb: "diff",
        args: "<on|off|toggle|up|down|top>",
        summary: "Toggle diff or scroll diff panes",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last benchmark change",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone change",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reload 6-case showcase suite",
    },
    CommandSpec {
        verb: "path",
        args: "<file_path>",
        summary: "Set .bench.json project path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save .bench.json project",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .bench.json project",
    },
    CommandSpec {
        verb: "export.csv",
        args: "",
        summary: "Export eval matrix CSV",
    },
    CommandSpec {
        verb: "export.md",
        args: "",
        summary: "Export Markdown diff report",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "",
        summary: "Export A4 executive PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show PromptBench commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full benchmark status",
    },
];

pub fn visible_case_slots(doc: &BenchDocument) -> usize {
    doc.cases
        .len()
        .saturating_sub(doc.case_scroll)
        .min(VISIBLE_CASE_ROWS)
}

/// Detect whether an incoming command/value payload carries an API key, credential,
/// or sensitive variable assignment (`var.set api_key=...`, `sk-...`, `Bearer ...`, etc.).
pub fn is_sensitive_payload(raw_arg: &str) -> bool {
    if contains_any_secret(raw_arg) {
        return true;
    }
    let (verb, args) = parse_command_line(raw_arg);
    if verb_eq(verb, "var.set") {
        let a = args.trim();
        if let Some(eq) = a.find('=') {
            if is_sensitive_var_name(&a[..eq]) {
                return true;
            }
        }
    }
    false
}

fn push_redacted_textbox(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    value: &str,
    focused: bool,
) {
    if contains_any_secret(value) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | ST_SECRET | CAP_SET_VALUE;
        if focused {
            st |= ST_FOCUSED;
        }
        tree.push(id, Role::Textbox, st, rect, label, "");
    } else {
        tree.textbox(id, rect, label, value, focused);
    }
}

fn push_redacted_document(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    value: &str,
    focused: bool,
) {
    if contains_any_secret(value) {
        let mut st =
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | ST_SECRET | CAP_SET_VALUE | CAP_SCROLL;
        if focused {
            st |= ST_FOCUSED;
        }
        tree.push(id, Role::Document, st, rect, label, "");
    } else {
        tree.document(id, rect, label, value, focused);
    }
}

/// Compact valid JSON schema (`<= 8 KiB`) for PromptBench commands and live controls.
pub fn schema_json(doc: &BenchDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("promptbench", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`<= 96` nodes, zero overlap, strict secret redaction) OS-Native Semantic Tree v3.
pub fn build_semantic_tree(doc: &BenchDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let sum = doc.summary();
    let case = doc.active_case();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {} | cases={} | vars={}",
        sum.headline,
        doc.model.short_label(),
        sum.total_cases,
        doc.template_vars.len()
    );
    tree.app_control(APP_CTL_RECT, "PromptBench Control", &redact_if_secret(&ctl_summary));

    // 1. Top Toolbar (15 interactive controls)
    tree.button(NID_RUN_EVAL, layout::run_eval_rect(), "Run Eval (Ctrl+R)", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save (.bench.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load (.bench.json)", true, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export CSV", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export MD", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export PDF", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(
        NID_TOGGLE_DIFF,
        layout::diff_toggle_rect(),
        "Word Diff Highlight",
        doc.diff_enabled,
        true,
    );
    tree.button(NID_RESET_DEMO, layout::reset_demo_rect(), "Reset Showcase", true, false);
    for (i, m) in ModelProfile::ALL.iter().copied().enumerate() {
        let lbl = format!("Model: {}", m.name());
        tree.button(
            NID_MODEL_BASE + i as u32,
            layout::model_pill_rect(i),
            &lbl,
            true,
            doc.model == m,
        );
    }

    // 2. KPI Banner Telemetry (3 informational label_val nodes)
    tree.label_val(
        NID_WIN_RATE_SUMMARY,
        layout::kpi_winrate_rect(),
        "Win Rate",
        &sum.headline,
    );
    let score_val = format!(
        "A {} vs B {} | Asserts A {}/{} B {}/{}",
        format_tenths(sum.avg_score_a_tenths),
        format_tenths(sum.avg_score_b_tenths),
        sum.asserts_pass_a,
        sum.asserts_total_a,
        sum.asserts_pass_b,
        sum.asserts_total_b
    );
    tree.label_val(
        NID_SCORE_SUMMARY,
        layout::kpi_score_rect(),
        "Composite Score",
        &score_val,
    );
    let cost_val = format!(
        "{} | 10k A {} vs B {}",
        doc.model.name(),
        format_usd_from_micro(sum.avg_cost_10k_a),
        format_usd_from_micro(sum.avg_cost_10k_b)
    );
    tree.label_val(
        NID_COST_SUMMARY,
        layout::kpi_cost_rect(),
        "Model Cost Estimate",
        &cost_val,
    );

    // 3. Left Sidebar — ScrollArea header + Benchmark Cases CRUD + List + Path
    let case_list_val = format!(
        "{}/{} cases",
        doc.selected_case.saturating_add(1).min(doc.cases.len()),
        doc.cases.len()
    );
    tree.scrollarea(NID_CASE_LIST, CASE_LIST_HDR_RECT, "Benchmark Cases", &case_list_val);
    tree.button(NID_ADD_CASE, layout::add_case_rect(), "Add Case", true, false);
    tree.button(NID_DUP_CASE, layout::dup_case_rect(), "Duplicate Case", true, false);
    tree.button(
        NID_DEL_CASE,
        layout::del_case_rect(),
        "Delete Case",
        doc.cases.len() > 1,
        false,
    );
    let vis = visible_case_slots(doc);
    for slot in 0..vis {
        let cidx = doc.case_scroll + slot;
        let c = &doc.cases[cidx];
        let lbl = format!("Case #{}: {}", c.id, c.name);
        let val = format!(
            "Win {} | A {} vs B {}",
            c.winner.badge(),
            format_tenths(c.eval_a.final_score_tenths),
            format_tenths(c.eval_b.final_score_tenths)
        );
        tree.list_item_in(
            NID_CASE_BASE + slot as u32,
            NID_CASE_LIST,
            layout::case_row_rect(slot),
            &lbl,
            &val,
            cidx == doc.selected_case,
        );
    }
    tree.button(
        NID_CASE_PREV,
        layout::case_prev_page_rect(),
        "Previous Cases",
        doc.case_scroll > 0 || doc.selected_case > 0,
        false,
    );
    tree.button(
        NID_CASE_NEXT,
        layout::case_next_page_rect(),
        "Next Cases",
        doc.selected_case + 1 < doc.cases.len(),
        false,
    );
    push_redacted_textbox(
        &mut tree,
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project Path (.bench.json)",
        &doc.project_path,
        doc.focus == FocusField::ProjectPath,
    );

    // 4. Center Stage — Prompts A/B, Case Input, Outputs A/B & Diff Scroll (strict secret redaction!)
    push_redacted_textbox(
        &mut tree,
        NID_PROMPT_A,
        layout::prompt_a_rect(),
        "System Prompt A",
        &doc.sys_prompt_a,
        doc.focus == FocusField::PromptA,
    );
    push_redacted_textbox(
        &mut tree,
        NID_PROMPT_B,
        layout::prompt_b_rect(),
        "System Prompt B",
        &doc.sys_prompt_b,
        doc.focus == FocusField::PromptB,
    );
    push_redacted_textbox(
        &mut tree,
        NID_CASE_INPUT,
        layout::case_input_rect(),
        "Active Case Input",
        &case.input,
        doc.focus == FocusField::CaseInput,
    );
    push_redacted_document(
        &mut tree,
        NID_OUTPUT_A,
        layout::output_a_rect(),
        "Variant A Output",
        &case.output_a,
        doc.focus == FocusField::OutputA,
    );
    push_redacted_document(
        &mut tree,
        NID_OUTPUT_B,
        layout::output_b_rect(),
        "Variant B Output",
        &case.output_b,
        doc.focus == FocusField::OutputB,
    );
    tree.button(
        NID_DIFF_SCROLL_UP,
        layout::diff_scroll_up_rect(),
        "Scroll Diff Up",
        doc.diff_scroll > 0,
        false,
    );
    tree.button(
        NID_DIFF_SCROLL_DOWN,
        layout::diff_scroll_down_rect(),
        "Scroll Diff Down",
        true,
        false,
    );

    // 5. Right Inspector — Assertions, Max Tokens Slider, 4-Axis Rubric Sliders, Winner Override
    tree.checkbox(
        NID_ASSERT_CONTAINS_CHK,
        layout::assert_contains_chk_rect(),
        "Assert: contains",
        case.assertions.check_contains,
        true,
    );
    push_redacted_textbox(
        &mut tree,
        NID_ASSERT_CONTAINS_INPUT,
        layout::assert_contains_input_rect(),
        "Contains Needle",
        &case.assertions.contains_needle,
        doc.focus == FocusField::ContainsNeedle,
    );
    tree.checkbox(
        NID_ASSERT_JSON_CHK,
        layout::assert_json_chk_rect(),
        "Assert: json_valid",
        case.assertions.check_json_valid,
        true,
    );
    let max_lbl = format!("Assert: max_tokens ({})", case.assertions.max_tokens);
    tree.checkbox(
        NID_ASSERT_MAXTOK_CHK,
        layout::assert_maxtok_chk_rect(),
        &max_lbl,
        case.assertions.check_max_tokens,
        true,
    );
    tree.button(
        NID_ASSERT_MAXTOK_DEC,
        layout::assert_maxtok_dec_rect(),
        "Max Tokens -20",
        case.assertions.max_tokens > 20,
        false,
    );
    tree.slider(
        NID_ASSERT_MAXTOK_SLIDER,
        layout::assert_maxtok_val_rect(),
        "Max Tokens Limit",
        &format!("{}", case.assertions.max_tokens),
        true,
        false,
    );
    tree.button(
        NID_ASSERT_MAXTOK_INC,
        layout::assert_maxtok_inc_rect(),
        "Max Tokens +20",
        case.assertions.max_tokens < 500,
        false,
    );
    tree.checkbox(
        NID_ASSERT_SECRET_CHK,
        layout::assert_secret_chk_rect(),
        "Assert: no_secret_leak",
        case.assertions.check_no_secret_leak,
        true,
    );

    tree.button(
        NID_RUBRIC_TARGET_A,
        layout::rubric_target_a_rect(),
        "Rubric Side A",
        true,
        doc.rubric_side == RubricSide::A,
    );
    tree.button(
        NID_RUBRIC_TARGET_B,
        layout::rubric_target_b_rect(),
        "Rubric Side B",
        true,
        doc.rubric_side == RubricSide::B,
    );
    let active_rub = if doc.rubric_side == RubricSide::A {
        case.rubric_a
    } else {
        case.rubric_b
    };
    let side_ch = if doc.rubric_side == RubricSide::A { "A" } else { "B" };
    for axis in 0..4 {
        let name = RubricScores::AXES[axis];
        let val = active_rub.get(axis);
        let slider_lbl = format!("Rubric {side_ch} {name}");
        let slider_val = format!("{val}/5");
        let dec_lbl = format!("{side_ch} {name} -1");
        let inc_lbl = format!("{side_ch} {name} +1");
        tree.slider(
            NID_RUBRIC_SLIDER_BASE + axis as u32,
            layout::rubric_slider_rect(axis),
            &slider_lbl,
            &slider_val,
            true,
            false,
        );
        tree.button(
            NID_RUBRIC_DEC_BASE + axis as u32,
            layout::rubric_dec_rect(axis),
            &dec_lbl,
            val > 1,
            false,
        );
        tree.button(
            NID_RUBRIC_INC_BASE + axis as u32,
            layout::rubric_inc_rect(axis),
            &inc_lbl,
            val < 5,
            false,
        );
    }

    tree.button(
        NID_WINNER_AUTO,
        layout::winner_auto_rect(),
        "Winner: Auto",
        true,
        case.winner_override == WinnerOverride::Auto,
    );
    tree.button(
        NID_WINNER_A,
        layout::winner_a_rect(),
        "Winner: Variant A",
        true,
        case.winner_override == WinnerOverride::ForceA,
    );
    tree.button(
        NID_WINNER_TIE,
        layout::winner_tie_rect(),
        "Winner: Tie",
        true,
        case.winner_override == WinnerOverride::ForceTie,
    );
    tree.button(
        NID_WINNER_B,
        layout::winner_b_rect(),
        "Winner: Variant B",
        true,
        case.winner_override == WinnerOverride::ForceB,
    );

    // 6. Bottom Status Bar (1 informational node, guaranteed secret-redacted)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &redact_if_secret(&doc.status));

    tree
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// setting `ST_SECRET` on the target node whenever `raw_arg` carries an API key, token,
/// password, or sensitive variable assignment so the OS/local log auto-redacts to `"[REDACTED]"`.
pub fn build_semantic_tree_for_dispatch(
    doc: &BenchDocument,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(doc);
    if !is_sensitive_payload(raw_arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let states = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(
            n.id,
            n.parent_id,
            n.role,
            states,
            n.rect,
            &n.label,
            &n.value,
        );
    }
    masked
}

fn handle_case_scroll(doc: &mut BenchDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") || verb_eq(s, "prev") {
        doc.scroll_cases_up();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "next") {
        doc.scroll_cases_down();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        let target = doc.selected_case.saturating_sub(VISIBLE_CASE_ROWS);
        doc.select_case(target);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        let target = (doc.selected_case + VISIBLE_CASE_ROWS).min(doc.cases.len().saturating_sub(1));
        doc.select_case(target);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.select_case(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") {
        let last = doc.cases.len().saturating_sub(1);
        doc.select_case(last);
        return SemanticOutcome::Ok;
    }
    let max_idx = doc.cases.len().saturating_sub(1) as i32;
    if let Some(v) = parse_adjust_delta(s, doc.selected_case as i32, 1, 0, max_idx) {
        doc.select_case(v.max(0) as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_diff_scroll(doc: &mut BenchDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") || verb_eq(s, "prev") {
        doc.scroll_diff_up();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "next") {
        doc.scroll_diff_down();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.diff_scroll = doc.diff_scroll.saturating_sub(4);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.diff_scroll = (doc.diff_scroll + 4).min(24);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.diff_scroll = 0;
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.diff_scroll = 24;
        return SemanticOutcome::Ok;
    }
    if let Some(v) = parse_adjust_delta(s, doc.diff_scroll as i32, 1, 0, 24) {
        doc.diff_scroll = v.max(0) as usize;
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_maxtok_adjust(doc: &mut BenchDocument, raw: &str) -> SemanticOutcome {
    let cur = doc.active_case().assertions.max_tokens as i32;
    let Some(next) = parse_adjust_delta(raw.trim(), cur, 20, 20, 500) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_max_tokens(next as u32);
    SemanticOutcome::Ok
}

fn handle_rubric_adjust(doc: &mut BenchDocument, axis: usize, raw: &str) -> SemanticOutcome {
    if axis >= 4 {
        return SemanticOutcome::Unsupported;
    }
    let clean = raw
        .trim()
        .strip_suffix("/5")
        .unwrap_or(raw.trim())
        .trim();
    let c = doc.active_case();
    let cur = if doc.rubric_side == RubricSide::A {
        c.rubric_a.get(axis) as i32
    } else {
        c.rubric_b.get(axis) as i32
    };
    let Some(next) = parse_adjust_delta(clean, cur, 1, 1, 5) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_rubric_value(axis, next as u8);
    SemanticOutcome::Ok
}

fn parse_rubric_axis(tok: &str) -> Option<usize> {
    let t = tok.trim();
    if verb_eq(t, "accuracy") || verb_eq(t, "acc") || t == "0" {
        Some(0)
    } else if verb_eq(t, "format") || verb_eq(t, "fmt") || t == "1" {
        Some(1)
    } else if verb_eq(t, "safety") || verb_eq(t, "safe") || t == "2" {
        Some(2)
    } else if verb_eq(t, "concise") || verb_eq(t, "brevity") || t == "3" {
        Some(3)
    } else {
        None
    }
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

fn save_project_logged(doc: &mut BenchDocument, fs: &mut dyn FsBackend, actor: LogActor) {
    let path = doc.project_path.clone();
    match doc.save_project_to_fs(fs) {
        Ok(n) => doc
            .sem_log
            .log_file(0, actor, "bench.save", &path, &format!("{}B", n)),
        Err(e) => {
            doc.status = format!("Save failed: {e}");
            doc.sem_log.log_error(0, NID_SAVE, "bench.save", &path, &e);
        }
    }
}

fn load_project_logged(doc: &mut BenchDocument, fs: &dyn FsBackend, actor: LogActor) {
    let path = doc.project_path.clone();
    match doc.load_project_from_fs(fs) {
        Ok(n) => doc
            .sem_log
            .log_file(0, actor, "bench.load", &path, &format!("{n} cases")),
        Err(e) => {
            doc.status = format!("Load failed: {e}");
            doc.sem_log.log_error(0, NID_LOAD, "bench.load", &path, &e);
        }
    }
}

fn export_csv_logged(doc: &mut BenchDocument, fs: &mut dyn FsBackend, actor: LogActor) {
    match doc.export_csv_to_fs(fs) {
        Ok(n) => doc
            .sem_log
            .log_file(0, actor, "export.csv", EXPORT_CSV_PATH, &format!("{}B", n)),
        Err(e) => {
            doc.status = format!("CSV export failed: {e}");
            doc.sem_log
                .log_error(0, NID_EXPORT_CSV, "export.csv", EXPORT_CSV_PATH, &e);
        }
    }
}

fn export_md_logged(doc: &mut BenchDocument, fs: &mut dyn FsBackend, actor: LogActor) {
    match doc.export_markdown_to_fs(fs) {
        Ok(n) => doc
            .sem_log
            .log_file(0, actor, "export.md", EXPORT_MD_PATH, &format!("{}B", n)),
        Err(e) => {
            doc.status = format!("MD export failed: {e}");
            doc.sem_log
                .log_error(0, NID_EXPORT_MD, "export.md", EXPORT_MD_PATH, &e);
        }
    }
}

fn export_pdf_logged(doc: &mut BenchDocument, fs: &mut dyn FsBackend, actor: LogActor) {
    match doc.export_pdf_to_fs(fs) {
        Ok(n) => doc
            .sem_log
            .log_file(0, actor, "export.pdf", EXPORT_PDF_PATH, &format!("{}B", n)),
        Err(e) => {
            doc.status = format!("PDF export failed: {e}");
            doc.sem_log
                .log_error(0, NID_EXPORT_PDF, "export.pdf", EXPORT_PDF_PATH, &e);
        }
    }
}

/// Execute a Semantic Control v3 command string against `BenchDocument`.
pub fn execute_command(
    doc: &mut BenchDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "eval.run") || verb_eq(verb, "eval") || verb_eq(verb, "run") {
        doc.run_eval();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "model") {
        let a = args.trim();
        let m = if let Ok(idx) = a.parse::<usize>() {
            if idx < ModelProfile::ALL.len() {
                Some(ModelProfile::from_index(idx))
            } else {
                None
            }
        } else {
            ModelProfile::from_id(a)
        };
        let Some(profile) = m else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_model(profile);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "prompt.a") {
        let text = unquote(args);
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_prompt_a(text);
        if contains_any_secret(text) {
            doc.sem_log
                .log_secret(0, LogActor::Agent, NID_PROMPT_A, "prompt.a", "System Prompt A");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "prompt.b") {
        let text = unquote(args);
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_prompt_b(text);
        if contains_any_secret(text) {
            doc.sem_log
                .log_secret(0, LogActor::Agent, NID_PROMPT_B, "prompt.b", "System Prompt B");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "var.set") {
        let a = args.trim();
        let Some(eq) = a.find('=') else {
            return SemanticOutcome::Unsupported;
        };
        let k = a[..eq].trim();
        let v = unquote(&a[eq + 1..]);
        let Some(sensitive) = doc.set_template_var(k, v) else {
            return SemanticOutcome::Unsupported;
        };
        if sensitive {
            doc.sem_log
                .log_secret(0, LogActor::Agent, NID_APP_CTL, "var.set", k);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "var.clear") {
        doc.clear_template_vars();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "case.select") {
        return if doc.select_case_by_query(args) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "case.add") {
        doc.add_case();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "case.dup") {
        doc.duplicate_case();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "case.delete") {
        doc.delete_case();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "case.input") {
        let text = unquote(args);
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_case_input(text);
        if contains_any_secret(text) {
            doc.sem_log.log_secret(
                0,
                LogActor::Agent,
                NID_CASE_INPUT,
                "case.input",
                "Active Case Input",
            );
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "case.output_a") {
        let text = unquote(args);
        doc.set_output_a(text);
        if contains_any_secret(text) {
            doc.sem_log.log_secret(
                0,
                LogActor::Agent,
                NID_OUTPUT_A,
                "case.output_a",
                "Variant A Output",
            );
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "case.output_b") {
        let text = unquote(args);
        doc.set_output_b(text);
        if contains_any_secret(text) {
            doc.sem_log.log_secret(
                0,
                LogActor::Agent,
                NID_OUTPUT_B,
                "case.output_b",
                "Variant B Output",
            );
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "case.scroll") {
        return handle_case_scroll(doc, args);
    }

    if verb_eq(verb, "assert.contains") {
        let needle_kv = parse_kv_arg(args, "needle");
        let (tok, _) = parse_command_line(args);
        if let Some(n) = needle_kv {
            doc.set_contains_needle(n);
            if contains_any_secret(n) {
                doc.sem_log.log_secret(
                    0,
                    LogActor::Agent,
                    NID_ASSERT_CONTAINS_INPUT,
                    "assert.contains",
                    "Contains Needle",
                );
            }
        }
        if tok.is_empty() || verb_eq(tok, "toggle") {
            doc.toggle_assert_contains();
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "on") || tok == "1" || verb_eq(tok, "true") {
            doc.set_assert_contains(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "off") || tok == "0" || verb_eq(tok, "false") {
            doc.set_assert_contains(false);
            return SemanticOutcome::Ok;
        }
        if needle_kv.is_some() && tok.contains('=') {
            doc.set_assert_contains(true);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "assert.json") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_assert_json();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.set_assert_json(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.set_assert_json(false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "assert.max_tokens") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_assert_max_tokens();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || verb_eq(a, "true") {
            doc.set_assert_max_tokens(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || verb_eq(a, "false") {
            doc.set_assert_max_tokens(false);
            return SemanticOutcome::Ok;
        }
        return handle_maxtok_adjust(doc, a);
    }

    if verb_eq(verb, "assert.secret") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_assert_secret();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.set_assert_secret(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.set_assert_secret(false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "rubric.side") {
        let a = args.trim();
        if verb_eq(a, "a") {
            doc.set_rubric_side(RubricSide::A);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "b") {
            doc.set_rubric_side(RubricSide::B);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "rubric.set") {
        let (axis_tok, rest) = parse_command_line(args);
        let Some(axis) = parse_rubric_axis(axis_tok) else {
            return SemanticOutcome::Unsupported;
        };
        return handle_rubric_adjust(doc, axis, rest);
    }

    if verb_eq(verb, "winner") {
        let a = args.trim();
        let ov = if verb_eq(a, "auto") {
            WinnerOverride::Auto
        } else if verb_eq(a, "a") || verb_eq(a, "force_a") {
            WinnerOverride::ForceA
        } else if verb_eq(a, "tie") || verb_eq(a, "force_tie") || a == "=" {
            WinnerOverride::ForceTie
        } else if verb_eq(a, "b") || verb_eq(a, "force_b") {
            WinnerOverride::ForceB
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_winner_override(ov);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "diff") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_diff();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.set_diff_enabled(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.set_diff_enabled(false);
            return SemanticOutcome::Ok;
        }
        return handle_diff_scroll(doc, a);
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset") {
        doc.reload_showcase();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = unquote(args);
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.project_path = String::from(p);
        doc.status = format!("Project path set: {}", redact_if_secret(&doc.project_path));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        save_project_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        load_project_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.csv") {
        export_csv_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.md") {
        export_md_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.pdf") {
        export_pdf_logged(doc, fs, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: eval.run model prompt.* var.* case.* assert.* rubric.* winner diff save/load export.*",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let sum = doc.summary();
        doc.status = format!(
            "{} | {} | A {} vs B {} | 10k A {} B {} | vars={}",
            sum.headline,
            doc.model.name(),
            format_tenths(sum.avg_score_a_tenths),
            format_tenths(sum.avg_score_b_tenths),
            format_usd_from_micro(sum.avg_cost_10k_a),
            format_usd_from_micro(sum.avg_cost_10k_b),
            doc.template_vars.len()
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Route an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) directly to `BenchDocument`.
pub fn handle_semantic_act(
    doc: &mut BenchDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root App Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(
        action,
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select
    );

    match node_id {
        NID_RUN_EVAL if is_click => {
            doc.run_eval();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            save_project_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            load_project_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            export_csv_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD if is_click => {
            export_md_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            export_pdf_logged(doc, fs, LogActor::Agent);
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_DIFF if is_toggle => {
            doc.toggle_diff();
            SemanticOutcome::Ok
        }
        NID_RESET_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        id if (NID_MODEL_BASE..NID_MODEL_BASE + ModelProfile::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let m = ModelProfile::from_index((id - NID_MODEL_BASE) as usize);
            doc.set_model(m);
            SemanticOutcome::Ok
        }
        NID_ADD_CASE if is_click => {
            doc.add_case();
            SemanticOutcome::Ok
        }
        NID_DUP_CASE if is_click => {
            doc.duplicate_case();
            SemanticOutcome::Ok
        }
        NID_DEL_CASE if is_click => {
            doc.delete_case();
            SemanticOutcome::Ok
        }
        NID_CASE_LIST => match action {
            SemanticAction::Scroll(arg) => handle_case_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_CASE_BASE..NID_CASE_BASE + VISIBLE_CASE_ROWS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_case_scroll(doc, arg);
            }
            let slot = (id - NID_CASE_BASE) as usize;
            let idx = doc.case_scroll + slot;
            if idx >= doc.cases.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_case(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CASE_PREV => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_cases_up();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_case_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_CASE_NEXT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_cases_down();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_case_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.project_path = String::from(v.trim());
                doc.status = format!("Project path set: {}", redact_if_secret(&doc.project_path));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::ProjectPath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PROMPT_A => match action {
            SemanticAction::SetValue(v) => {
                doc.set_prompt_a(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::PromptA;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PROMPT_B => match action {
            SemanticAction::SetValue(v) => {
                doc.set_prompt_b(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::PromptB;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CASE_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_case_input(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::CaseInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OUTPUT_A => match action {
            SemanticAction::SetValue(v) => {
                doc.set_output_a(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_diff_scroll(doc, arg),
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::OutputA;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OUTPUT_B => match action {
            SemanticAction::SetValue(v) => {
                doc.set_output_b(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_diff_scroll(doc, arg),
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::OutputB;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DIFF_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_diff_up();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_diff_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_DIFF_SCROLL_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_diff_down();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_diff_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ASSERT_CONTAINS_CHK if is_toggle => {
            doc.toggle_assert_contains();
            SemanticOutcome::Ok
        }
        NID_ASSERT_CONTAINS_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_contains_needle(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::ContainsNeedle;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ASSERT_JSON_CHK if is_toggle => {
            doc.toggle_assert_json();
            SemanticOutcome::Ok
        }
        NID_ASSERT_MAXTOK_CHK if is_toggle => {
            doc.toggle_assert_max_tokens();
            SemanticOutcome::Ok
        }
        NID_ASSERT_MAXTOK_DEC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_max_tokens(-20);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_maxtok_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ASSERT_MAXTOK_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_maxtok_adjust(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ASSERT_MAXTOK_INC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_max_tokens(20);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_maxtok_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ASSERT_SECRET_CHK if is_toggle => {
            doc.toggle_assert_secret();
            SemanticOutcome::Ok
        }
        NID_RUBRIC_TARGET_A if is_click => {
            doc.set_rubric_side(RubricSide::A);
            SemanticOutcome::Ok
        }
        NID_RUBRIC_TARGET_B if is_click => {
            doc.set_rubric_side(RubricSide::B);
            SemanticOutcome::Ok
        }
        id if (NID_RUBRIC_SLIDER_BASE..NID_RUBRIC_SLIDER_BASE + 4).contains(&id) => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_rubric_adjust(doc, (id - NID_RUBRIC_SLIDER_BASE) as usize, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_RUBRIC_DEC_BASE..NID_RUBRIC_DEC_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_rubric((id - NID_RUBRIC_DEC_BASE) as usize, -1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                handle_rubric_adjust(doc, (id - NID_RUBRIC_DEC_BASE) as usize, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_RUBRIC_INC_BASE..NID_RUBRIC_INC_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_rubric((id - NID_RUBRIC_INC_BASE) as usize, 1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                handle_rubric_adjust(doc, (id - NID_RUBRIC_INC_BASE) as usize, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_WINNER_AUTO if is_click => {
            doc.set_winner_override(WinnerOverride::Auto);
            SemanticOutcome::Ok
        }
        NID_WINNER_A if is_click => {
            doc.set_winner_override(WinnerOverride::ForceA);
            SemanticOutcome::Ok
        }
        NID_WINNER_TIE if is_click => {
            doc.set_winner_override(WinnerOverride::ForceTie);
            SemanticOutcome::Ok
        }
        NID_WINNER_B if is_click => {
            doc.set_winner_override(WinnerOverride::ForceB);
            SemanticOutcome::Ok
        }
        NID_WIN_RATE_SUMMARY | NID_SCORE_SUMMARY | NID_COST_SUMMARY | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => {
            let known = matches!(
                node_id,
                NID_RUN_EVAL
                    | NID_SAVE
                    | NID_LOAD
                    | NID_EXPORT_CSV
                    | NID_EXPORT_MD
                    | NID_EXPORT_PDF
                    | NID_UNDO
                    | NID_REDO
                    | NID_TOGGLE_DIFF
                    | NID_RESET_DEMO
                    | NID_ADD_CASE
                    | NID_DUP_CASE
                    | NID_DEL_CASE
                    | NID_ASSERT_CONTAINS_CHK
                    | NID_ASSERT_JSON_CHK
                    | NID_ASSERT_MAXTOK_CHK
                    | NID_ASSERT_SECRET_CHK
                    | NID_RUBRIC_TARGET_A
                    | NID_RUBRIC_TARGET_B
                    | NID_WINNER_AUTO
                    | NID_WINNER_A
                    | NID_WINNER_TIE
                    | NID_WINNER_B
            ) || (NID_MODEL_BASE..NID_MODEL_BASE + ModelProfile::ALL.len() as u32)
                .contains(&node_id);
            if known {
                SemanticOutcome::Unsupported
            } else {
                SemanticOutcome::NotFound
            }
        }
    }
}
