//! PromptBench — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.
//! Every single interactive rectangle is strictly in-bounds and pairwise non-overlapping.

use gui_core::Rect;

use crate::engine::VISIBLE_CASE_ROWS;
use crate::model::ModelProfile;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
/// Reserved root `NID_APP_CTL` (`id=1`) semantic controller rect in titlebar (strictly disjoint).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(8, 4, 790, 24);
/// Non-overlapping left-sidebar header strip for `NID_CASE_LIST` (`Role::ScrollArea` parent).
pub const CASE_LIST_HDR_RECT: Rect = Rect::from_xywh(8, 115, 176, 18);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const BANNER_RECT: Rect = Rect::from_xywh(0, 68, WIN_W, 44);
pub const CASE_LIST_RECT: Rect = Rect::from_xywh(0, 112, 192, 442);
pub const CENTER_RECT: Rect = Rect::from_xywh(192, 112, 464, 442);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(656, 112, WIN_W - 656, 442);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    RunEval,
    SaveProj,
    LoadProj,
    ExportCsv,
    ExportMd,
    ExportPdf,
    Undo,
    Redo,
    ToggleDiff,
    ResetDemo,
    Model(usize),

    // Left Case Sidebar
    AddCase,
    DupCase,
    DelCase,
    CaseRow(usize),
    CasePrevPage,
    CaseNextPage,
    PathInput,

    // Center Stage
    PromptA,
    PromptB,
    CaseInput,
    OutputA,
    OutputB,
    DiffScrollUp,
    DiffScrollDown,

    // Right Inspector
    AssertContainsChk,
    AssertContainsInput,
    AssertJsonChk,
    AssertMaxTokChk,
    AssertMaxTokDec,
    AssertMaxTokInc,
    AssertSecretChk,
    RubricTargetA,
    RubricTargetB,
    RubricDec(usize),
    RubricInc(usize),
    WinnerAuto,
    WinnerA,
    WinnerTie,
    WinnerB,
}

// =============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// =============================================================================

pub const fn run_eval_rect() -> Rect { Rect::from_xywh(8, 37, 78, 26) }
pub const fn save_btn_rect() -> Rect { Rect::from_xywh(96, 37, 44, 26) }
pub const fn load_btn_rect() -> Rect { Rect::from_xywh(144, 37, 44, 26) }
pub const fn export_csv_rect() -> Rect { Rect::from_xywh(194, 37, 40, 26) }
pub const fn export_md_rect() -> Rect { Rect::from_xywh(238, 37, 36, 26) }
pub const fn export_pdf_rect() -> Rect { Rect::from_xywh(278, 37, 40, 26) }

pub const fn undo_rect() -> Rect { Rect::from_xywh(328, 37, 44, 26) }
pub const fn redo_rect() -> Rect { Rect::from_xywh(376, 37, 44, 26) }

pub const fn diff_toggle_rect() -> Rect { Rect::from_xywh(430, 37, 52, 26) }
pub const fn reset_demo_rect() -> Rect { Rect::from_xywh(486, 37, 48, 26) }

pub const fn model_pill_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(544, 37, 58, 26), // Flash
        1 => Rect::from_xywh(606, 37, 50, 26), // Pro
        2 => Rect::from_xywh(660, 37, 64, 26), // Sonnet
        3 => Rect::from_xywh(728, 37, 68, 26), // 4o-mini
        _ => Rect::from_xywh(800, 37, 74, 26), // Ollama $0
    }
}

// =============================================================================
// KPI Banner Cards (`y = 72..108`, `h = 36`, 3 non-overlapping cards)
// =============================================================================

pub const fn kpi_winrate_rect() -> Rect { Rect::from_xywh(8, 72, 284, 36) }
pub const fn kpi_score_rect() -> Rect { Rect::from_xywh(298, 72, 284, 36) }
pub const fn kpi_cost_rect() -> Rect { Rect::from_xywh(588, 72, 284, 36) }

// =============================================================================
// Left Sidebar — Case Suite & CRUD (`x = 0..192`, `y = 112..554`)
// =============================================================================

pub const fn add_case_rect() -> Rect { Rect::from_xywh(8, 138, 56, 24) }
pub const fn dup_case_rect() -> Rect { Rect::from_xywh(68, 138, 56, 24) }
pub const fn del_case_rect() -> Rect { Rect::from_xywh(128, 138, 56, 24) }

pub const fn case_row_rect(slot: usize) -> Rect {
    Rect::from_xywh(8, 168 + (slot as i32) * 44, 176, 40)
}

pub const fn case_prev_page_rect() -> Rect { Rect::from_xywh(8, 480, 86, 22) }
pub const fn case_next_page_rect() -> Rect { Rect::from_xywh(98, 480, 86, 22) }

pub const fn path_input_rect() -> Rect { Rect::from_xywh(8, 522, 176, 24) }

// =============================================================================
// Center Stage — Prompts, Case Input & Side-by-Side Diff (`x = 192..656`)
// =============================================================================

pub const fn prompt_a_rect() -> Rect { Rect::from_xywh(200, 132, 222, 62) }
pub const fn prompt_b_rect() -> Rect { Rect::from_xywh(428, 132, 222, 62) }
pub const fn case_input_rect() -> Rect { Rect::from_xywh(200, 216, 450, 46) }

pub const fn output_a_rect() -> Rect { Rect::from_xywh(200, 292, 222, 224) }
pub const fn output_b_rect() -> Rect { Rect::from_xywh(428, 292, 222, 224) }

pub const fn diff_scroll_up_rect() -> Rect { Rect::from_xywh(602, 522, 22, 22) }
pub const fn diff_scroll_down_rect() -> Rect { Rect::from_xywh(628, 522, 22, 22) }

// =============================================================================
// Right Inspector — Assertions, 4-Axis Rubric, Winner & Cost (`x = 656..880`)
// =============================================================================

pub const fn assert_contains_chk_rect() -> Rect { Rect::from_xywh(664, 134, 96, 22) }
pub const fn assert_contains_input_rect() -> Rect { Rect::from_xywh(764, 134, 108, 22) }
pub const fn assert_json_chk_rect() -> Rect { Rect::from_xywh(664, 160, 140, 22) }
pub const fn assert_maxtok_chk_rect() -> Rect { Rect::from_xywh(664, 186, 104, 22) }
pub const fn assert_maxtok_dec_rect() -> Rect { Rect::from_xywh(772, 186, 24, 22) }
pub const fn assert_maxtok_val_rect() -> Rect { Rect::from_xywh(798, 186, 46, 22) }
pub const fn assert_maxtok_inc_rect() -> Rect { Rect::from_xywh(846, 186, 26, 22) }
pub const fn assert_secret_chk_rect() -> Rect { Rect::from_xywh(664, 212, 140, 22) }

pub const fn rubric_target_a_rect() -> Rect { Rect::from_xywh(758, 244, 54, 22) }
pub const fn rubric_target_b_rect() -> Rect { Rect::from_xywh(816, 244, 56, 22) }

pub const fn rubric_row_top(axis: usize) -> i32 {
    270 + (axis as i32) * 32
}

pub const fn rubric_slider_rect(axis: usize) -> Rect {
    Rect::from_xywh(664, rubric_row_top(axis), 148, 28)
}

pub const fn rubric_dec_rect(axis: usize) -> Rect {
    Rect::from_xywh(816, rubric_row_top(axis), 24, 22)
}

pub const fn rubric_inc_rect(axis: usize) -> Rect {
    Rect::from_xywh(844, rubric_row_top(axis), 28, 22)
}

pub const fn winner_auto_rect() -> Rect { Rect::from_xywh(664, 424, 48, 24) }
pub const fn winner_a_rect() -> Rect { Rect::from_xywh(716, 424, 48, 24) }
pub const fn winner_tie_rect() -> Rect { Rect::from_xywh(768, 424, 50, 24) }
pub const fn winner_b_rect() -> Rect { Rect::from_xywh(822, 424, 50, 24) }

pub const fn cost_card_rect() -> Rect { Rect::from_xywh(664, 458, 208, 88) }

/// Deterministic pointer hit-test against every interactive control.
pub fn hit_ui(x: i32, y: i32, visible_cases: usize) -> Option<UiTarget> {
    // Toolbar
    if TOOLBAR_RECT.contains_point(x, y) {
        if run_eval_rect().contains_point(x, y) { return Some(UiTarget::RunEval); }
        if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
        if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
        if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
        if export_md_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
        if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
        if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
        if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
        if diff_toggle_rect().contains_point(x, y) { return Some(UiTarget::ToggleDiff); }
        if reset_demo_rect().contains_point(x, y) { return Some(UiTarget::ResetDemo); }
        for i in 0..ModelProfile::ALL.len() {
            if model_pill_rect(i).contains_point(x, y) {
                return Some(UiTarget::Model(i));
            }
        }
        return None;
    }

    // Left Case Sidebar
    if CASE_LIST_RECT.contains_point(x, y) {
        if add_case_rect().contains_point(x, y) { return Some(UiTarget::AddCase); }
        if dup_case_rect().contains_point(x, y) { return Some(UiTarget::DupCase); }
        if del_case_rect().contains_point(x, y) { return Some(UiTarget::DelCase); }
        let slots = visible_cases.min(VISIBLE_CASE_ROWS);
        for slot in 0..slots {
            if case_row_rect(slot).contains_point(x, y) {
                return Some(UiTarget::CaseRow(slot));
            }
        }
        if case_prev_page_rect().contains_point(x, y) { return Some(UiTarget::CasePrevPage); }
        if case_next_page_rect().contains_point(x, y) { return Some(UiTarget::CaseNextPage); }
        if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
        return None;
    }

    // Center Stage
    if CENTER_RECT.contains_point(x, y) {
        if prompt_a_rect().contains_point(x, y) { return Some(UiTarget::PromptA); }
        if prompt_b_rect().contains_point(x, y) { return Some(UiTarget::PromptB); }
        if case_input_rect().contains_point(x, y) { return Some(UiTarget::CaseInput); }
        if output_a_rect().contains_point(x, y) { return Some(UiTarget::OutputA); }
        if output_b_rect().contains_point(x, y) { return Some(UiTarget::OutputB); }
        if diff_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::DiffScrollUp); }
        if diff_scroll_down_rect().contains_point(x, y) { return Some(UiTarget::DiffScrollDown); }
        return None;
    }

    // Right Inspector
    if INSPECTOR_RECT.contains_point(x, y) {
        if assert_contains_chk_rect().contains_point(x, y) { return Some(UiTarget::AssertContainsChk); }
        if assert_contains_input_rect().contains_point(x, y) { return Some(UiTarget::AssertContainsInput); }
        if assert_json_chk_rect().contains_point(x, y) { return Some(UiTarget::AssertJsonChk); }
        if assert_maxtok_chk_rect().contains_point(x, y) { return Some(UiTarget::AssertMaxTokChk); }
        if assert_maxtok_dec_rect().contains_point(x, y) { return Some(UiTarget::AssertMaxTokDec); }
        if assert_maxtok_inc_rect().contains_point(x, y) { return Some(UiTarget::AssertMaxTokInc); }
        if assert_secret_chk_rect().contains_point(x, y) { return Some(UiTarget::AssertSecretChk); }
        if rubric_target_a_rect().contains_point(x, y) { return Some(UiTarget::RubricTargetA); }
        if rubric_target_b_rect().contains_point(x, y) { return Some(UiTarget::RubricTargetB); }
        for axis in 0..4 {
            if rubric_dec_rect(axis).contains_point(x, y) {
                return Some(UiTarget::RubricDec(axis));
            }
            if rubric_inc_rect(axis).contains_point(x, y) {
                return Some(UiTarget::RubricInc(axis));
            }
        }
        if winner_auto_rect().contains_point(x, y) { return Some(UiTarget::WinnerAuto); }
        if winner_a_rect().contains_point(x, y) { return Some(UiTarget::WinnerA); }
        if winner_tie_rect().contains_point(x, y) { return Some(UiTarget::WinnerTie); }
        if winner_b_rect().contains_point(x, y) { return Some(UiTarget::WinnerB); }
        return None;
    }

    None
}
