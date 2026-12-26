//! PromptBench — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 55–56 labeled interactive controls (59–60 total nodes, strictly `<= 96`),
//! unique non-zero IDs, strictly in-bounds & pairwise non-overlapping rectangles.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{BenchDocument, VISIBLE_CASE_ROWS};
use crate::layout::{self, STATUS_RECT};
use crate::model::{
    format_tenths, format_usd_from_micro, FocusField, ModelProfile, RubricScores, RubricSide,
    WinnerOverride,
};

// Stable unique non-zero semantic node IDs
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

pub const NID_RUBRIC_TARGET_A: u32 = 70;
pub const NID_RUBRIC_TARGET_B: u32 = 71;
pub const NID_RUBRIC_DEC_BASE: u32 = 72; // 72..=75 (4 axes)
pub const NID_RUBRIC_INC_BASE: u32 = 76; // 76..=79 (4 axes)

pub const NID_WINNER_AUTO: u32 = 80;
pub const NID_WINNER_A: u32 = 81;
pub const NID_WINNER_TIE: u32 = 82;
pub const NID_WINNER_B: u32 = 83;

// Non-interactive summary telemetry nodes
pub const NID_WIN_RATE_SUMMARY: u32 = 90;
pub const NID_SCORE_SUMMARY: u32 = 91;
pub const NID_COST_SUMMARY: u32 = 92;
pub const NID_STATUS: u32 = 93;

pub fn visible_case_slots(doc: &BenchDocument) -> usize {
    doc.cases
        .len()
        .saturating_sub(doc.case_scroll)
        .min(VISIBLE_CASE_ROWS)
}

/// Build the bounded (`<= 96` nodes, 55+ interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &BenchDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let sum = doc.summary();
    let case = doc.active_case();

    // 1. Top Toolbar (15 interactive controls)
    tree.button(NID_RUN_EVAL, layout::run_eval_rect(), "Run Offline Evaluation (Ctrl+R)", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.bench.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.bench.json)", true, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export Eval Matrix CSV", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Markdown Diff Report", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 Executive PDF", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(
        NID_TOGGLE_DIFF,
        layout::diff_toggle_rect(),
        "Toggle Word-Level Diff Highlighting",
        doc.diff_enabled,
        true,
    );
    tree.button(NID_RESET_DEMO, layout::reset_demo_rect(), "Reset 6-Case Showcase Suite", true, false);
    for (i, m) in ModelProfile::ALL.iter().copied().enumerate() {
        let lbl = format!("Model: {} ({})", m.name(), m.pricing_summary());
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

    // 3. Left Sidebar — Benchmark Cases CRUD + List + Path (12–13 interactive controls)
    tree.button(NID_ADD_CASE, layout::add_case_rect(), "Add Benchmark Case", true, false);
    tree.button(NID_DUP_CASE, layout::dup_case_rect(), "Duplicate Selected Case", true, false);
    tree.button(
        NID_DEL_CASE,
        layout::del_case_rect(),
        "Delete Selected Case",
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
        tree.list_item(
            NID_CASE_BASE + slot as u32,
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
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path (.bench.json)",
        &doc.project_path,
        doc.focus == FocusField::ProjectPath,
    );

    // 4. Center Stage — Prompts A/B, Case Input, Outputs A/B & Diff Scroll (7 interactive)
    tree.textbox(
        NID_PROMPT_A,
        layout::prompt_a_rect(),
        "System Prompt A (Baseline)",
        &doc.sys_prompt_a,
        doc.focus == FocusField::PromptA,
    );
    tree.textbox(
        NID_PROMPT_B,
        layout::prompt_b_rect(),
        "System Prompt B (Candidate)",
        &doc.sys_prompt_b,
        doc.focus == FocusField::PromptB,
    );
    tree.textbox(
        NID_CASE_INPUT,
        layout::case_input_rect(),
        "Active Case Input",
        &case.input,
        doc.focus == FocusField::CaseInput,
    );
    tree.document(
        NID_OUTPUT_A,
        layout::output_a_rect(),
        "Variant A Output",
        &case.output_a,
        doc.focus == FocusField::OutputA,
    );
    tree.document(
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

    // 5. Right Inspector — Assertions, 4-Axis Rubric Scorer, Winner Override (21 interactive)
    tree.checkbox(
        NID_ASSERT_CONTAINS_CHK,
        layout::assert_contains_chk_rect(),
        "Assertion: contains",
        case.assertions.check_contains,
        true,
    );
    tree.textbox(
        NID_ASSERT_CONTAINS_INPUT,
        layout::assert_contains_input_rect(),
        "Contains Substring Needle",
        &case.assertions.contains_needle,
        doc.focus == FocusField::ContainsNeedle,
    );
    tree.checkbox(
        NID_ASSERT_JSON_CHK,
        layout::assert_json_chk_rect(),
        "Assertion: json_valid",
        case.assertions.check_json_valid,
        true,
    );
    let max_lbl = format!("Assertion: max_tokens ({})", case.assertions.max_tokens);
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
        "Decrease Max Tokens (-20)",
        case.assertions.max_tokens > 20,
        false,
    );
    tree.button(
        NID_ASSERT_MAXTOK_INC,
        layout::assert_maxtok_inc_rect(),
        "Increase Max Tokens (+20)",
        case.assertions.max_tokens < 500,
        false,
    );
    tree.checkbox(
        NID_ASSERT_SECRET_CHK,
        layout::assert_secret_chk_rect(),
        "Assertion: no_secret_leak",
        case.assertions.check_no_secret_leak,
        true,
    );

    tree.button(
        NID_RUBRIC_TARGET_A,
        layout::rubric_target_a_rect(),
        "Edit Variant A Rubric",
        true,
        doc.rubric_side == RubricSide::A,
    );
    tree.button(
        NID_RUBRIC_TARGET_B,
        layout::rubric_target_b_rect(),
        "Edit Variant B Rubric",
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
        let dec_lbl = format!("Decrease {side_ch} {name} ({val}/5)");
        let inc_lbl = format!("Increase {side_ch} {name} ({val}/5)");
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
        "Winner Override: Auto",
        true,
        case.winner_override == WinnerOverride::Auto,
    );
    tree.button(
        NID_WINNER_A,
        layout::winner_a_rect(),
        "Winner Override: Variant A",
        true,
        case.winner_override == WinnerOverride::ForceA,
    );
    tree.button(
        NID_WINNER_TIE,
        layout::winner_tie_rect(),
        "Winner Override: Tie",
        true,
        case.winner_override == WinnerOverride::ForceTie,
    );
    tree.button(
        NID_WINNER_B,
        layout::winner_b_rect(),
        "Winner Override: Variant B",
        true,
        case.winner_override == WinnerOverride::ForceB,
    );

    // 6. Bottom Status Bar (1 informational node)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Route an incoming `OP_SEMANTIC_ACT` command directly to `BenchDocument` mutations.
pub fn handle_semantic_act(
    doc: &mut BenchDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs(fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("Markdown export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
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
        id if (NID_CASE_BASE..NID_CASE_BASE + VISIBLE_CASE_ROWS as u32).contains(&id)
            && is_click =>
        {
            let slot = (id - NID_CASE_BASE) as usize;
            let idx = doc.case_scroll + slot;
            if idx < doc.cases.len() {
                doc.select_case(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CASE_PREV if is_click => {
            doc.scroll_cases_up();
            SemanticOutcome::Ok
        }
        NID_CASE_NEXT if is_click => {
            doc.scroll_cases_down();
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.project_path = String::from(v.trim());
                doc.status = format!("Project path set: {}", doc.project_path);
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
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::OutputB;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DIFF_SCROLL_UP if is_click => {
            doc.scroll_diff_up();
            SemanticOutcome::Ok
        }
        NID_DIFF_SCROLL_DOWN if is_click => {
            doc.scroll_diff_down();
            SemanticOutcome::Ok
        }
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
        NID_ASSERT_MAXTOK_DEC if is_click => {
            doc.adjust_max_tokens(-20);
            SemanticOutcome::Ok
        }
        NID_ASSERT_MAXTOK_INC if is_click => {
            doc.adjust_max_tokens(20);
            SemanticOutcome::Ok
        }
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
        id if (NID_RUBRIC_DEC_BASE..NID_RUBRIC_DEC_BASE + 4).contains(&id) && is_click => {
            doc.adjust_rubric((id - NID_RUBRIC_DEC_BASE) as usize, -1);
            SemanticOutcome::Ok
        }
        id if (NID_RUBRIC_INC_BASE..NID_RUBRIC_INC_BASE + 4).contains(&id) && is_click => {
            doc.adjust_rubric((id - NID_RUBRIC_INC_BASE) as usize, 1);
            SemanticOutcome::Ok
        }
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
        _ => SemanticOutcome::NotFound,
    }
}
