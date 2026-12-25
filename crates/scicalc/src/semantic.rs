//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for SciCalc.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    BaseKind, BitQuickAction, CalcTab, Layout, SciCalcState, BIT_OPS, SCI_KEYS, VISIBLE_HIST_ROWS,
    VISIBLE_VAR_ROWS, WIN_H, WIN_W,
};
use crate::expr::{
    convert_unit, format_eval_value, format_f64, AngleMode, BitWidth, UnitCategory, BUILTIN_CONSTS,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs
// ---------------------------------------------------------------------------

// Mode tabs (10..=13)
pub const ID_TAB_BASE: u32 = 10;

// Expression bar & global controls (20..=25)
pub const ID_EXPR_INPUT: u32 = 20;
pub const ID_LIVE_RESULT: u32 = 21;
pub const ID_CHK_DEG: u32 = 22;
pub const ID_BTN_EVAL: u32 = 23;
pub const ID_BTN_COPY_RESULT: u32 = 24;
pub const ID_BTN_CLEAR_HISTORY: u32 = 25;

// Scientific keypad buttons (30..=65, 36 keys)
pub const ID_SCI_KEY_BASE: u32 = 30;
// Notable scientific key indices for direct references/tests:
#[allow(dead_code)]
pub const ID_BTN_SIN: u32 = ID_SCI_KEY_BASE + 0;
#[allow(dead_code)]
pub const ID_BTN_COS: u32 = ID_SCI_KEY_BASE + 1;
#[allow(dead_code)]
pub const ID_BTN_TAN: u32 = ID_SCI_KEY_BASE + 2;
#[allow(dead_code)]
pub const ID_BTN_LN: u32 = ID_SCI_KEY_BASE + 3;
#[allow(dead_code)]
pub const ID_BTN_SQRT: u32 = ID_SCI_KEY_BASE + 5;
#[allow(dead_code)]
pub const ID_BTN_BKSP: u32 = ID_SCI_KEY_BASE + 10;
#[allow(dead_code)]
pub const ID_BTN_CLEAR: u32 = ID_SCI_KEY_BASE + 11;

// History tape rows (70..=77, up to 8 visible rows)
pub const ID_HIST_ROW_BASE: u32 = 70;

// Programmer tab controls (100..=135)
pub const ID_PROG_BASE_ROW: u32 = 100; // 100..=103 (HEX, DEC, OCT, BIN)
pub const ID_WIDTH_BASE: u32 = 110; // 110..=113 (64, 32, 16, 8)
pub const ID_CHK_SIGNED: u32 = 114;
pub const ID_BITOP_BASE: u32 = 120; // 120..=127 (&, |, ^, ~, <<, >>, 0x, 0b)
pub const ID_BITACT_BASE: u32 = 130; // 130..=133 (<<1, >>1, ~INV, Zero)
pub const ID_BIT_SUMMARY: u32 = 135;

// Units tab controls (140..=168)
pub const ID_UNIT_CAT_BASE: u32 = 140; // 140..=144
pub const ID_UNIT_SUMMARY: u32 = 145;
pub const ID_UNIT_SWAP: u32 = 146;
pub const ID_UNIT_COPY: u32 = 147;
pub const ID_UNIT_FROM_BASE: u32 = 150; // 150..=158
pub const ID_UNIT_TO_BASE: u32 = 160; // 160..=168

// Variables tab controls (170..=195)
pub const ID_VAR_RESET: u32 = 170;
pub const ID_VAR_ROW_BASE: u32 = 171; // 171..=180 (up to 10 visible vars)
pub const ID_CONST_ROW_BASE: u32 = 190; // 190..=195 (6 built-in constants)

// Status bar (200)
pub const ID_STATUS_BAR: u32 = 200;

/// Side effects requested by `handle_semantic_act` for the OS event loop.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub copy_text: Option<String>,
}

/// Build the window-local OS-native semantic tree for the current SciCalc state.
pub fn build_semantic_tree(state: &SciCalcState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Mode tabs (10..=13)
    for tab in CalcTab::ALL {
        let id = ID_TAB_BASE + tab.index() as u32;
        tree.tab(id, Layout::tab_rect(tab), tab.label(), state.tab == tab, false);
    }

    // 2. Global controls: DEG/RAD checkbox, Copy Result, Clear History
    tree.checkbox(
        ID_CHK_DEG,
        Layout::deg_checkbox_rect(),
        "DEG Mode",
        state.angle_mode == AngleMode::Deg,
        true,
    );
    tree.button(ID_BTN_COPY_RESULT, Layout::copy_result_rect(), "Copy Result", true, false);
    tree.button(
        ID_BTN_CLEAR_HISTORY,
        Layout::clear_history_rect(),
        "Clear History",
        !state.history.is_empty(),
        false,
    );

    // 3. Expression input textbox, live evaluated preview label, Evaluate (=) button
    tree.textbox(
        ID_EXPR_INPUT,
        Layout::expr_input_rect(),
        "Expression Input",
        &state.expr,
        state.input_focused,
    );
    let preview_str = state.preview_badge_text();
    tree.label_val(
        ID_LIVE_RESULT,
        Layout::preview_badge_rect(),
        "Live Result",
        &preview_str,
    );
    tree.button(ID_BTN_EVAL, Layout::eval_btn_rect(), "Evaluate (=)", true, false);

    // 4. Active tab controls (kept well under MAX_NODES = 96)
    match state.tab {
        CalcTab::Scientific => {
            for (idx, key) in SCI_KEYS.iter().enumerate() {
                tree.button(
                    ID_SCI_KEY_BASE + idx as u32,
                    Layout::sci_key_rect(idx),
                    key.sem_label,
                    true,
                    false,
                );
            }
            for vis in 0..VISIBLE_HIST_ROWS {
                let hi = state.hist_scroll + vis;
                let Some(entry) = state.history.get(hi) else {
                    break;
                };
                let val = format!("= {}", entry.result);
                tree.list_item(
                    ID_HIST_ROW_BASE + vis as u32,
                    Layout::history_row_rect(vis),
                    &entry.expr,
                    &val,
                    false,
                );
            }
        }
        CalcTab::Programmer => {
            let bases = state.prog_bases();
            let base_rows = [
                (BaseKind::Hex, &bases.hex_display),
                (BaseKind::Dec, &bases.dec_display),
                (BaseKind::Oct, &bases.oct_display),
                (BaseKind::Bin, &bases.bin_display),
            ];
            for (kind, display) in base_rows {
                tree.list_item(
                    ID_PROG_BASE_ROW + kind as u32,
                    Layout::prog_base_row_rect(kind),
                    kind.label(),
                    display,
                    false,
                );
            }
            for (idx, w) in BitWidth::ALL.iter().enumerate() {
                tree.button(
                    ID_WIDTH_BASE + idx as u32,
                    Layout::bit_width_rect(idx),
                    w.label(),
                    true,
                    state.bit_width == *w,
                );
            }
            tree.checkbox(
                ID_CHK_SIGNED,
                Layout::signed_checkbox_rect(),
                "Signed Display",
                state.prog_signed,
                true,
            );
            for (idx, &(_, sem_label, _)) in BIT_OPS.iter().enumerate() {
                tree.button(
                    ID_BITOP_BASE + idx as u32,
                    Layout::bit_op_rect(idx),
                    sem_label,
                    true,
                    false,
                );
            }
            for (idx, qa) in BitQuickAction::ALL.iter().enumerate() {
                tree.button(
                    ID_BITACT_BASE + idx as u32,
                    Layout::bit_quick_rect(idx),
                    qa.sem_label(),
                    true,
                    false,
                );
            }
            let summary = format!(
                "{} | {} | {}",
                state.bit_width.label(),
                bases.hex_raw,
                bases.bin_raw
            );
            tree.label_val(
                ID_BIT_SUMMARY,
                Layout::bit_grid_panel_rect(),
                "Bit Inspector",
                &summary,
            );
        }
        CalcTab::Units => {
            for cat in UnitCategory::ALL {
                tree.button(
                    ID_UNIT_CAT_BASE + cat.index() as u32,
                    Layout::unit_cat_rect(cat),
                    cat.label(),
                    true,
                    state.unit_cat == cat,
                );
            }
            let summary = state.unit_summary_text();
            tree.label_val(
                ID_UNIT_SUMMARY,
                Layout::unit_summary_rect(),
                "Unit Conversion",
                &summary,
            );
            tree.button(ID_UNIT_SWAP, Layout::unit_swap_rect(), "Swap Units", true, false);
            tree.button(ID_UNIT_COPY, Layout::unit_copy_rect(), "Copy Conversion", true, false);

            let units = state.unit_cat.units();
            let input_val = state.unit_input_value();
            for (i, u) in units.iter().enumerate() {
                let from_lbl = format!("From: {} ({})", u.name, u.symbol);
                tree.list_item(
                    ID_UNIT_FROM_BASE + i as u32,
                    Layout::unit_from_row_rect(i),
                    &from_lbl,
                    u.symbol,
                    state.unit_from == i,
                );
                let conv = convert_unit(state.unit_cat, state.unit_from, i, input_val)
                    .map(format_f64)
                    .unwrap_or_else(|| String::from("--"));
                let to_lbl = format!("To: {} ({})", u.name, u.symbol);
                tree.list_item(
                    ID_UNIT_TO_BASE + i as u32,
                    Layout::unit_to_row_rect(i),
                    &to_lbl,
                    &conv,
                    state.unit_to == i,
                );
            }
        }
        CalcTab::Variables => {
            tree.button(
                ID_VAR_RESET,
                Layout::var_reset_rect(),
                "Reset Variables",
                !state.env.vars.is_empty(),
                false,
            );
            let total = state.var_entry_count();
            for vis in 0..VISIBLE_VAR_ROWS {
                let vi = state.var_scroll + vis;
                if vi >= total {
                    break;
                }
                if let Some((name, val, _)) = state.var_entry(vi) {
                    let formatted = format_eval_value(val);
                    tree.list_item(
                        ID_VAR_ROW_BASE + vis as u32,
                        Layout::var_row_rect(vis),
                        name,
                        &formatted,
                        false,
                    );
                }
            }
            for (i, c) in BUILTIN_CONSTS.iter().enumerate() {
                let val = format_f64(c.value);
                tree.list_item(
                    ID_CONST_ROW_BASE + i as u32,
                    Layout::const_row_rect(i),
                    c.name,
                    &val,
                    false,
                );
            }
        }
    }

    // 5. Status bar (200)
    tree.label_val(ID_STATUS_BAR, Layout::statusbar_rect(), "Status", &state.status);

    let _ = (WIN_W, WIN_H);
    tree
}

/// Dispatch an incoming OS-native `OP_SEMANTIC_ACT` against `SciCalcState`.
pub fn handle_semantic_act(
    state: &mut SciCalcState,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    // 1. Mode tabs (10..=13)
    if (ID_TAB_BASE..ID_TAB_BASE + CalcTab::ALL.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_TAB_BASE) as usize;
        let Some(tab) = CalcTab::from_index(idx) else {
            return SemanticOutcome::NotFound;
        };
        return match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.switch_tab(tab);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 2. Global controls
    match node_id {
        ID_EXPR_INPUT => match action {
            SemanticAction::SetValue(text) => {
                state.set_expr(text);
                state.input_focused = true;
                state.set_status("Updated expression input", false);
                return SemanticOutcome::Ok;
            }
            SemanticAction::Focus => {
                state.input_focused = true;
                return SemanticOutcome::Ok;
            }
            SemanticAction::Invoke => {
                state.input_focused = true;
                let _ = state.evaluate_current();
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        ID_LIVE_RESULT => return SemanticOutcome::Unsupported,
        ID_CHK_DEG => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_angle_mode();
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        ID_BTN_EVAL => match action {
            SemanticAction::Invoke => {
                let _ = state.evaluate_current();
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        ID_BTN_COPY_RESULT => match action {
            SemanticAction::Invoke => {
                let txt = state.result_copy_text();
                state.set_status(format!("Copied {txt} to clipboard"), false);
                effects.copy_text = Some(txt);
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        ID_BTN_CLEAR_HISTORY => match action {
            SemanticAction::Invoke => {
                state.clear_history();
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        ID_STATUS_BAR => return SemanticOutcome::Unsupported,
        _ => {}
    }

    // 3. Tab-scoped controls
    match state.tab {
        CalcTab::Scientific => {
            if (ID_SCI_KEY_BASE..ID_SCI_KEY_BASE + SCI_KEYS.len() as u32).contains(&node_id) {
                let idx = (node_id - ID_SCI_KEY_BASE) as usize;
                return match action {
                    SemanticAction::Invoke => {
                        state.press_sci_key(idx);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_HIST_ROW_BASE..ID_HIST_ROW_BASE + VISIBLE_HIST_ROWS as u32).contains(&node_id) {
                let vis = (node_id - ID_HIST_ROW_BASE) as usize;
                let hi = state.hist_scroll + vis;
                if hi >= state.history.len() {
                    return SemanticOutcome::NotFound;
                }
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        state.recall_history(hi);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            SemanticOutcome::NotFound
        }
        CalcTab::Programmer => {
            if (ID_PROG_BASE_ROW..ID_PROG_BASE_ROW + 4).contains(&node_id) {
                let idx = (node_id - ID_PROG_BASE_ROW) as usize;
                let kind = BaseKind::ALL[idx];
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        effects.copy_text = Some(state.copy_base(kind));
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_WIDTH_BASE..ID_WIDTH_BASE + 4).contains(&node_id) {
                let idx = (node_id - ID_WIDTH_BASE) as usize;
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        state.set_bit_width(BitWidth::ALL[idx]);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if node_id == ID_CHK_SIGNED {
                return match action {
                    SemanticAction::Toggle | SemanticAction::Invoke => {
                        state.toggle_prog_signed();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_BITOP_BASE..ID_BITOP_BASE + BIT_OPS.len() as u32).contains(&node_id) {
                let idx = (node_id - ID_BITOP_BASE) as usize;
                return match action {
                    SemanticAction::Invoke => {
                        let (lbl, _, ins) = BIT_OPS[idx];
                        state.insert_str(ins);
                        state.input_focused = true;
                        state.set_status(format!("Inserted bitwise '{lbl}'"), false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_BITACT_BASE..ID_BITACT_BASE + BitQuickAction::ALL.len() as u32)
                .contains(&node_id)
            {
                let idx = (node_id - ID_BITACT_BASE) as usize;
                return match action {
                    SemanticAction::Invoke => {
                        state.apply_bit_quick(BitQuickAction::ALL[idx]);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if node_id == ID_BIT_SUMMARY {
                return SemanticOutcome::Unsupported;
            }
            SemanticOutcome::NotFound
        }
        CalcTab::Units => {
            if (ID_UNIT_CAT_BASE..ID_UNIT_CAT_BASE + UnitCategory::ALL.len() as u32)
                .contains(&node_id)
            {
                let idx = (node_id - ID_UNIT_CAT_BASE) as usize;
                let Some(cat) = UnitCategory::from_index(idx) else {
                    return SemanticOutcome::NotFound;
                };
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        state.set_unit_category(cat);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if node_id == ID_UNIT_SUMMARY {
                return SemanticOutcome::Unsupported;
            }
            if node_id == ID_UNIT_SWAP {
                return match action {
                    SemanticAction::Invoke => {
                        state.swap_units();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if node_id == ID_UNIT_COPY {
                return match action {
                    SemanticAction::Invoke => {
                        let txt = state.result_copy_text();
                        state.set_status(format!("Copied conversion: {txt}"), false);
                        effects.copy_text = Some(txt);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            let ulen = state.unit_cat.units().len() as u32;
            if (ID_UNIT_FROM_BASE..ID_UNIT_FROM_BASE + ulen).contains(&node_id) {
                let idx = (node_id - ID_UNIT_FROM_BASE) as usize;
                return match action {
                    SemanticAction::Select | SemanticAction::Invoke => {
                        state.unit_from = idx;
                        state.set_status(format!("Converted: {}", state.unit_summary_text()), false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_UNIT_TO_BASE..ID_UNIT_TO_BASE + ulen).contains(&node_id) {
                let idx = (node_id - ID_UNIT_TO_BASE) as usize;
                return match action {
                    SemanticAction::Select | SemanticAction::Invoke => {
                        state.unit_to = idx;
                        state.set_status(format!("Converted: {}", state.unit_summary_text()), false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            SemanticOutcome::NotFound
        }
        CalcTab::Variables => {
            if node_id == ID_VAR_RESET {
                return match action {
                    SemanticAction::Invoke => {
                        state.reset_user_vars();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_VAR_ROW_BASE..ID_VAR_ROW_BASE + VISIBLE_VAR_ROWS as u32).contains(&node_id) {
                let vis = (node_id - ID_VAR_ROW_BASE) as usize;
                let vi = state.var_scroll + vis;
                if vi >= state.var_entry_count() {
                    return SemanticOutcome::NotFound;
                }
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        state.insert_var_by_index(vi);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_CONST_ROW_BASE..ID_CONST_ROW_BASE + BUILTIN_CONSTS.len() as u32)
                .contains(&node_id)
            {
                let idx = (node_id - ID_CONST_ROW_BASE) as usize;
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        state.insert_const_by_index(idx);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            SemanticOutcome::NotFound
        }
    }
}

// ---------------------------------------------------------------------------
// Semantic UI Host Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{Role, ST_CHECKED, ST_SECRET, ST_SELECTED};

    #[test]
    fn semantic_tree_valid_across_all_tabs_and_no_secret_leaks() {
        let mut st = SciCalcState::new();
        let initial_tree = build_semantic_tree(&st);
        assert_eq!(initial_tree.len(), 50);
        for tab in CalcTab::ALL {
            st.switch_tab(tab);
            let tree = build_semantic_tree(&st);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            // Active tab must be marked selected
            let tab_node = tree.find(ID_TAB_BASE + tab.index() as u32).unwrap();
            assert_eq!(tab_node.role, Role::Tab);
            assert_ne!(tab_node.states & ST_SELECTED, 0);
            // Zero secret nodes or accidental leaked secret values
            for n in tree.nodes() {
                assert_eq!(n.states & ST_SECRET, 0);
                assert_ne!(n.role, Role::Password);
            }
        }
    }

    #[test]
    fn semantic_act_set_value_evaluate_deg_toggle_and_copy() {
        let mut st = SciCalcState::new();
        let mut eff = SemanticEffects::default();

        // SetValue on expression textbox updates live preview immediately
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_EXPR_INPUT,
                SemanticAction::SetValue("sin(30) * 100"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        let tree1 = build_semantic_tree(&st);
        tree1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree1.find(ID_LIVE_RESULT).unwrap().value, "= 50");

        // Invoke Evaluate (=) commits to history and updates ans
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_EVAL, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.history[0].result, "50");

        // Toggle DEG/RAD checkbox switches to RAD and recalculates preview
        assert_eq!(
            handle_semantic_act(&mut st, ID_CHK_DEG, SemanticAction::Toggle, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.angle_mode, AngleMode::Rad);
        let tree2 = build_semantic_tree(&st);
        assert_eq!(tree2.find(ID_CHK_DEG).unwrap().states & ST_CHECKED, 0);

        // Invoke Copy Result populates SemanticEffects.copy_text
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_COPY_RESULT, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.copy_text.is_some());
    }

    #[test]
    fn semantic_act_tabs_keypad_history_units_and_variables() {
        let mut st = SciCalcState::new();
        let mut eff = SemanticEffects::default();

        // Clear expression, click sqrt keypad button, type via SetValue, recall history
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_CLEAR, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.expr, "");
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_SQRT, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.expr, "sqrt(");

        // Click history row 1 (`45 * pi`) to re-insert
        assert_eq!(
            handle_semantic_act(&mut st, ID_HIST_ROW_BASE + 1, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.expr, "45 * pi");

        // Switch to Units tab -> Data Storage -> convert 2048 MiB to GiB
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_BASE + 2, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXPR_INPUT, SemanticAction::SetValue("2048"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_UNIT_CAT_BASE + 3, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        let utree = build_semantic_tree(&st);
        utree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(utree.find(ID_UNIT_SUMMARY).unwrap().value, "2048 MiB = 2 GiB");

        // Switch to Variables tab -> insert constant pi
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_BASE + 3, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXPR_INPUT, SemanticAction::SetValue(""), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_CONST_ROW_BASE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.expr, "pi");

        // Unknown / inactive node IDs return NotFound; unsupported action returns Unsupported
        assert_eq!(
            handle_semantic_act(&mut st, 9999, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_SIN, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_EVAL, SemanticAction::SetValue("x"), &mut eff),
            SemanticOutcome::Unsupported
        );
    }

    #[test]
    fn semantic_act_programmer_tab_and_clear_history() {
        let mut st = SciCalcState::new();
        let mut eff = SemanticEffects::default();

        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_BASE + 1, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_EXPR_INPUT,
                SemanticAction::SetValue("0xFF ^ 0x0F"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        let ptree = build_semantic_tree(&st);
        ptree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(ptree.find(ID_PROG_BASE_ROW).unwrap().value, "0x0000_00F0");
        assert_eq!(ptree.find(ID_PROG_BASE_ROW + 1).unwrap().value, "240");

        // Shift Left 1 quick action doubles 0xF0 -> 0x1E0
        assert_eq!(
            handle_semantic_act(&mut st, ID_BITACT_BASE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.prog_value, 0x1E0);

        // Clear History empties history
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_CLEAR_HISTORY, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.history.is_empty());
    }

    #[test]
    fn semantic_interactive_rects_never_overlap_and_stay_within_window() {
        let mut st = SciCalcState::new();
        for tab in CalcTab::ALL {
            st.switch_tab(tab);
            let tree = build_semantic_tree(&st);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            let interactive: alloc::vec::Vec<_> = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & app_semantic::ST_INTERACTIVE) != 0)
                .collect();
            for i in 0..interactive.len() {
                for j in (i + 1)..interactive.len() {
                    let a = interactive[i].rect;
                    let b = interactive[j].rect;
                    let overlap_x = a.left < b.right && b.left < a.right;
                    let overlap_y = a.top < b.bottom && b.top < a.bottom;
                    assert!(
                        !(overlap_x && overlap_y),
                        "tab {:?}: interactive nodes {} ('{}') {:?} and {} ('{}') {:?} overlap",
                        tab,
                        interactive[i].id,
                        interactive[i].label,
                        a,
                        interactive[j].id,
                        interactive[j].label,
                        b
                    );
                }
            }
        }
    }
}
