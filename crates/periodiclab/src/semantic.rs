//! PeriodicLab — OS-Native Semantic UI Tree (`57..60` nodes `<= 96`, strictly disjoint rects)
//! and `OP_SEMANTIC_ACT` direct action router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::elements::{by_z, fmt_hundredths, fmt_milli, Category, ColorMode, QUICK_ELEMENT_ZS};
use crate::engine::{FocusField, PeriodicDoc, TEMP_PRESETS};
use crate::formula::SAMPLE_FORMULAS;
use crate::layout::{
    self, BOHR_RECT, INSPECTOR_BODY_RECT, QUIZ_PROMPT_RECT, STATUS_RECT, TABLE_RECT,
};

// Stable unique non-zero semantic node IDs
pub const NID_SEARCH: u32 = 10;
pub const NID_PREV_ELEM: u32 = 11;
pub const NID_NEXT_ELEM: u32 = 12;
pub const NID_MODE_BASE: u32 = 14; // 14..=17 (4 color-map modes)
pub const NID_TEMP_DOWN: u32 = 18;
pub const NID_TEMP_SLIDER: u32 = 19;
pub const NID_TEMP_UP: u32 = 20;
pub const NID_QUIZ_TOGGLE: u32 = 21;
pub const NID_ORBIT_TOGGLE: u32 = 22;
pub const NID_EXPORT_CSV: u32 = 23;
pub const NID_EXPORT_MD: u32 = 24;
pub const NID_EXPORT_PDF: u32 = 25;

pub const NID_CAT_ALL: u32 = 30;
pub const NID_CAT_BASE: u32 = 31; // 31..=40 (10 chemical families)
pub const NID_TEMP_PRESET_BASE: u32 = 42; // 42..=45 (77K, 298K, 1000K, 3000K)

pub const NID_TABLE_DOC: u32 = 50;

pub const NID_FORMULA_INPUT: u32 = 52;
pub const NID_CALC_SUMMARY: u32 = 53;
pub const NID_FORMULA_PRESET_BASE: u32 = 54; // 54..=61 (8 sample formulas)
pub const NID_FORMULA_CLEAR: u32 = 62;
pub const NID_QUICK_ELEM_BASE: u32 = 64; // 64..=73 (10 famous elements)

pub const NID_BOHR_PANEL: u32 = 76;
pub const NID_INSPECTOR_PANEL: u32 = 77;
pub const NID_ADD_TO_FORMULA: u32 = 78;
pub const NID_START_QUIZ: u32 = 79;

pub const NID_QUIZ_PROMPT: u32 = 80;
pub const NID_QUIZ_OPT_BASE: u32 = 81; // 81..=84 (4 answer choices)
pub const NID_QUIZ_NEXT: u32 = 85;
pub const NID_QUIZ_EXIT: u32 = 86;

pub const NID_STATUS: u32 = 90;

/// Build the bounded (`57..60 <= 96` nodes, zero overlapping rects) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &PeriodicDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (15 interactive controls)
    tree.textbox(
        NID_SEARCH,
        layout::search_input_rect(),
        "Search Element (Symbol, Name, Z)",
        &doc.search,
        doc.focus == FocusField::Search,
    );
    tree.button(NID_PREV_ELEM, layout::prev_elem_rect(), "Previous Element", true, false);
    tree.button(NID_NEXT_ELEM, layout::next_elem_rect(), "Next Element", true, false);

    for (i, mode) in ColorMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Color Map: {}", mode.name());
        tree.button(
            NID_MODE_BASE + i as u32,
            layout::color_mode_rect(i),
            &lbl,
            true,
            doc.color_mode == mode,
        );
    }

    tree.button(NID_TEMP_DOWN, layout::temp_down_rect(), "Decrease Temperature (-100 K)", doc.temp_k > 0, false);
    let temp_val = format!("{} K", doc.temp_k);
    tree.textbox(
        NID_TEMP_SLIDER,
        layout::temp_slider_rect(),
        "Temperature Slider (0-4000 K)",
        &temp_val,
        false,
    );
    tree.button(NID_TEMP_UP, layout::temp_up_rect(), "Increase Temperature (+100 K)", doc.temp_k < 4000, false);

    tree.checkbox(NID_QUIZ_TOGGLE, layout::quiz_toggle_rect(), "Element Quiz Mode", doc.quiz.active, true);
    tree.checkbox(NID_ORBIT_TOGGLE, layout::orbit_toggle_rect(), "Animate Bohr Orbits", doc.orbit_anim, true);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export 118-Element CSV", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Stoichiometry Markdown", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 Study Sheet PDF", true, false);

    // 2. Category Filter & Quick Temperature Strip (15 interactive controls)
    tree.button(
        NID_CAT_ALL,
        layout::cat_all_rect(),
        "Filter: All Families",
        true,
        doc.category_filter.is_none(),
    );
    for (i, cat) in Category::ALL.iter().copied().enumerate() {
        let lbl = format!("Filter: {}", cat.name());
        tree.button(
            NID_CAT_BASE + i as u32,
            layout::cat_filter_rect(i),
            &lbl,
            true,
            doc.category_filter == Some(cat),
        );
    }
    for (i, &tk) in TEMP_PRESETS.iter().enumerate() {
        let lbl = format!("Set Temperature {} K", tk);
        tree.button(
            NID_TEMP_PRESET_BASE + i as u32,
            layout::temp_preset_rect(i),
            &lbl,
            true,
            doc.temp_k == tk,
        );
    }

    // 3. Complete 118-Element Periodic Table Document (1 interactive document node)
    let el = doc.selected();
    let table_val = format!(
        "#{} {} {} | {} u | {} @ {}K | Shells {} | Mode:{}",
        el.z,
        el.symbol,
        el.name_en,
        fmt_milli(el.mass_milli as u64),
        el.phase_at(doc.temp_k).name(),
        doc.temp_k,
        el.shells_csv(),
        doc.color_mode.short_label(),
    );
    tree.document(
        NID_TABLE_DOC,
        TABLE_RECT,
        "Periodic Table (118 Elements; commands: select Fe, select 79)",
        &table_val,
        doc.focus == FocusField::None,
    );

    // 4. Molar Mass & Stoichiometry Calculator + Quick Famous Elements (21 nodes)
    tree.textbox(
        NID_FORMULA_INPUT,
        layout::formula_input_rect(),
        "Chemical Formula Input",
        &doc.formula_input,
        doc.focus == FocusField::Formula,
    );
    let calc_val = doc.formula_summary_line();
    tree.label_val(
        NID_CALC_SUMMARY,
        layout::calc_summary_rect(),
        "Molar Mass & Composition",
        &calc_val,
    );
    for (i, &(formula, name)) in SAMPLE_FORMULAS.iter().enumerate() {
        let lbl = format!("Formula Preset: {} ({})", formula, name);
        tree.button(
            NID_FORMULA_PRESET_BASE + i as u32,
            layout::formula_preset_rect(i),
            &lbl,
            true,
            doc.formula_input == formula,
        );
    }
    tree.button(NID_FORMULA_CLEAR, layout::formula_clear_rect(), "Clear Formula", true, false);

    for (i, &qz) in QUICK_ELEMENT_ZS.iter().enumerate() {
        if let Some(qe) = by_z(qz) {
            let lbl = format!("Quick Select #{} {} ({})", qe.z, qe.symbol, qe.name_en);
            tree.button(
                NID_QUICK_ELEM_BASE + i as u32,
                layout::quick_elem_rect(i),
                &lbl,
                true,
                doc.selected_z == qe.z,
            );
        }
    }

    // 5. Right Pane: Bohr Model + Element Inspector OR Quiz Mode
    let bohr_val = format!(
        "#{} {} ({}) | Shells: {} | Valence: {}",
        el.z,
        el.symbol,
        el.name_en,
        el.shells_string(),
        el.valence_electrons()
    );
    tree.panel(NID_BOHR_PANEL, BOHR_RECT, "2D Bohr Electron Shell Diagram", &bohr_val);

    if doc.quiz.active {
        let qval = format!(
            "Q{} | Score {}/{} | Streak {} | {}",
            doc.quiz.question_num,
            doc.quiz.score,
            doc.quiz.attempts,
            doc.quiz.streak,
            doc.quiz.current.prompt
        );
        tree.panel(NID_QUIZ_PROMPT, QUIZ_PROMPT_RECT, "Element Quiz Question", &qval);
        for i in 0..4 {
            let lbl = format!("Quiz Answer {}: {}", i + 1, doc.quiz.current.options[i]);
            let selected = doc.quiz.answered == Some(i);
            tree.button(
                NID_QUIZ_OPT_BASE + i as u32,
                layout::quiz_option_rect(i),
                &lbl,
                doc.quiz.answered.is_none(),
                selected,
            );
        }
        tree.button(NID_QUIZ_NEXT, layout::quiz_next_rect(), "Next Quiz Question", true, false);
        tree.button(NID_QUIZ_EXIT, layout::quiz_exit_rect(), "Exit Quiz Mode", true, false);
    } else {
        let eneg_s = if el.eneg_x100 > 0 {
            fmt_hundredths(el.eneg_x100 as u32)
        } else {
            String::from("N/A")
        };
        let rad_s = if el.radius_pm > 0 {
            format!("{}pm", el.radius_pm)
        } else {
            String::from("N/A")
        };
        let insp_val = format!(
            "{} u | {} | EN {} | R {} | {} | {}",
            fmt_milli(el.mass_milli as u64),
            el.category.name(),
            eneg_s,
            rad_s,
            el.phase_at(doc.temp_k).name(),
            el.config
        );
        tree.panel(NID_INSPECTOR_PANEL, INSPECTOR_BODY_RECT, "Element Properties Inspector", &insp_val);
        tree.button(
            NID_ADD_TO_FORMULA,
            layout::add_to_formula_rect(),
            "Append Selected Element to Formula",
            true,
            false,
        );
        tree.button(
            NID_START_QUIZ,
            layout::start_quiz_rect(),
            "Start Element Quiz Mode",
            true,
            false,
        );
    }

    // 6. Status Bar (1 label node)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `PeriodicDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut PeriodicDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_SEARCH => match action {
            SemanticAction::SetValue(val) => {
                doc.set_search(val);
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_ELEM if is_click => {
            doc.prev_element();
            SemanticOutcome::Ok
        }
        NID_NEXT_ELEM if is_click => {
            doc.next_element();
            SemanticOutcome::Ok
        }
        id if (NID_MODE_BASE..NID_MODE_BASE + ColorMode::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_MODE_BASE) as usize;
            doc.set_color_mode(ColorMode::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_TEMP_DOWN if is_click => {
            doc.step_temp(-100);
            SemanticOutcome::Ok
        }
        NID_TEMP_UP if is_click => {
            doc.step_temp(100);
            SemanticOutcome::Ok
        }
        NID_TEMP_SLIDER => match action {
            SemanticAction::SetValue(val) => {
                let clean = val.trim().trim_end_matches(|c: char| c == 'K' || c == 'k' || c == ' ');
                if let Ok(t) = clean.parse::<i32>() {
                    doc.set_temp_k(t);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                doc.set_temp_k(298);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_QUIZ_TOGGLE if is_toggle => {
            doc.toggle_quiz();
            SemanticOutcome::Ok
        }
        NID_ORBIT_TOGGLE if is_toggle => {
            doc.toggle_orbit();
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs(fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_md_to_fs(fs) {
                doc.status = format!("MD export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_CAT_ALL if is_click => {
            doc.set_category_filter(None);
            SemanticOutcome::Ok
        }
        id if (NID_CAT_BASE..NID_CAT_BASE + Category::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_CAT_BASE) as usize;
            doc.set_category_filter(Some(Category::ALL[idx]));
            SemanticOutcome::Ok
        }
        id if (NID_TEMP_PRESET_BASE..NID_TEMP_PRESET_BASE + TEMP_PRESETS.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let idx = (id - NID_TEMP_PRESET_BASE) as usize;
            doc.set_temp_k(TEMP_PRESETS[idx]);
            SemanticOutcome::Ok
        }
        NID_TABLE_DOC => match action {
            SemanticAction::SetValue(cmd) => {
                if doc.exec_table_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FORMULA_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.set_formula(val);
                doc.focus = FocusField::Formula;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Formula;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FORMULA_PRESET_BASE..NID_FORMULA_PRESET_BASE + SAMPLE_FORMULAS.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let idx = (id - NID_FORMULA_PRESET_BASE) as usize;
            doc.set_formula(SAMPLE_FORMULAS[idx].0);
            SemanticOutcome::Ok
        }
        NID_FORMULA_CLEAR if is_click => {
            doc.set_formula("");
            SemanticOutcome::Ok
        }
        id if (NID_QUICK_ELEM_BASE..NID_QUICK_ELEM_BASE + QUICK_ELEMENT_ZS.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let idx = (id - NID_QUICK_ELEM_BASE) as usize;
            doc.select_z(QUICK_ELEMENT_ZS[idx]);
            SemanticOutcome::Ok
        }
        NID_ADD_TO_FORMULA if is_click => {
            doc.append_selected_to_formula();
            SemanticOutcome::Ok
        }
        NID_START_QUIZ if is_click => {
            if !doc.quiz.active {
                doc.toggle_quiz();
            }
            SemanticOutcome::Ok
        }
        id if (NID_QUIZ_OPT_BASE..NID_QUIZ_OPT_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_QUIZ_OPT_BASE) as usize;
            doc.answer_quiz(idx);
            SemanticOutcome::Ok
        }
        NID_QUIZ_NEXT if is_click => {
            doc.next_quiz_question();
            SemanticOutcome::Ok
        }
        NID_QUIZ_EXIT if is_click => {
            if doc.quiz.active {
                doc.toggle_quiz();
            }
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::NotFound,
    }
}
