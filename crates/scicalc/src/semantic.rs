//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT`
//! dispatcher for SciCalc.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL,
    ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    BaseKind, BitQuickAction, CalcTab, Layout, LivePreview, SciCalcState, BIT_OPS, HEX_KEYS,
    SCI_KEYS, VISIBLE_HIST_ROWS, VISIBLE_VAR_ROWS, WIN_H, WIN_W,
};
use crate::expr::{
    convert_unit, format_eval_value, format_f64, AngleMode, BitWidth, EvalValue, UnitCategory,
    BUILTIN_CONSTS,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved)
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

// History tape scroll controls, ScrollArea, and rows (68..=78)
pub const ID_HIST_SCROLL_UP: u32 = 68;
pub const ID_HIST_SCROLL_DOWN: u32 = 69;
pub const ID_HIST_ROW_BASE: u32 = 70; // 70..=77 (up to 8 visible rows)
pub const ID_HIST_LIST: u32 = 78;

// Programmer tab controls (99..=135, plus hex pad 210..=229)
pub const ID_PROG_BASES_LIST: u32 = 99;
pub const ID_PROG_BASE_ROW: u32 = 100; // 100..=103 (HEX, DEC, OCT, BIN)
pub const ID_WIDTH_BASE: u32 = 110; // 110..=113 (64, 32, 16, 8)
pub const ID_CHK_SIGNED: u32 = 114;
pub const ID_BITOP_BASE: u32 = 120; // 120..=127 (&, |, ^, ~, <<, >>, 0x, 0b)
pub const ID_BITACT_BASE: u32 = 130; // 130..=133 (<<1, >>1, ~INV, Zero)
pub const ID_BIT_SUMMARY: u32 = 135; // Role::Canvas interactive 64-bit inspector
pub const ID_HEX_KEY_BASE: u32 = 210; // 210..=229 (20 hex pad keys)

// Units tab controls (140..=168)
pub const ID_UNIT_CAT_BASE: u32 = 140; // 140..=144
pub const ID_UNIT_SUMMARY: u32 = 145;
pub const ID_UNIT_SWAP: u32 = 146;
pub const ID_UNIT_COPY: u32 = 147;
pub const ID_UNIT_FROM_LIST: u32 = 148;
pub const ID_UNIT_TO_LIST: u32 = 149;
pub const ID_UNIT_FROM_BASE: u32 = 150; // 150..=158
pub const ID_UNIT_TO_BASE: u32 = 160; // 160..=168

// Variables tab controls (169..=195)
pub const ID_VAR_LIST: u32 = 169;
pub const ID_VAR_RESET: u32 = 170;
pub const ID_VAR_ROW_BASE: u32 = 171; // 171..=180 (up to 10 visible vars)
pub const ID_CONST_LIST: u32 = 189;
pub const ID_CONST_ROW_BASE: u32 = 190; // 190..=195 (6 built-in constants)

// Status bar (200)
pub const ID_STATUS_BAR: u32 = 200;

/// Complete declarative Semantic Control v3 command surface for SciCalc.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "eval",
        args: "<expr>",
        summary: "Set and evaluate expression immediately",
    },
    CommandSpec {
        verb: "expr",
        args: "<text>",
        summary: "Set expression input without committing",
    },
    CommandSpec {
        verb: "insert",
        args: "<text>",
        summary: "Insert text at expression cursor",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear expression input",
    },
    CommandSpec {
        verb: "backspace",
        args: "",
        summary: "Delete character before cursor",
    },
    CommandSpec {
        verb: "tab",
        args: "<scientific|programmer|units|variables>",
        summary: "Switch active calculator mode tab",
    },
    CommandSpec {
        verb: "angle",
        args: "<deg|rad|toggle>",
        summary: "Set or toggle DEG/RAD angle mode",
    },
    CommandSpec {
        verb: "copy",
        args: "[result|hex|dec|oct|bin]",
        summary: "Copy result or programmer base string",
    },
    CommandSpec {
        verb: "mem.store",
        args: "[name]",
        summary: "Store current value into memory var (default m)",
    },
    CommandSpec {
        verb: "mem.recall",
        args: "[name]",
        summary: "Insert memory var (default m) into expression",
    },
    CommandSpec {
        verb: "mem.clear",
        args: "[name]",
        summary: "Clear memory var (default m)",
    },
    CommandSpec {
        verb: "history.recall",
        args: "<idx>",
        summary: "Recall history entry into expression",
    },
    CommandSpec {
        verb: "history.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll calculation history tape",
    },
    CommandSpec {
        verb: "history.clear",
        args: "",
        summary: "Clear calculation history tape",
    },
    CommandSpec {
        verb: "prog.width",
        args: "<8|16|32|64>",
        summary: "Set programmer integer word width",
    },
    CommandSpec {
        verb: "prog.signed",
        args: "<on|off|toggle>",
        summary: "Set or toggle signed programmer display",
    },
    CommandSpec {
        verb: "prog.bit",
        args: "<0..63>",
        summary: "Toggle single bit in bit inspector",
    },
    CommandSpec {
        verb: "prog.op",
        args: "<shl1|shr1|not|zero>",
        summary: "Apply quick bit inspector operation",
    },
    CommandSpec {
        verb: "unit.cat",
        args: "<length|mass|temp|data|time>",
        summary: "Select unit converter category",
    },
    CommandSpec {
        verb: "unit.set",
        args: "from=<unit> to=<unit> [value=<num>]",
        summary: "Set unit conversion pair and optional value",
    },
    CommandSpec {
        verb: "unit.swap",
        args: "",
        summary: "Swap unit converter source and target",
    },
    CommandSpec {
        verb: "var.set",
        args: "<name>=<expr>",
        summary: "Assign or update a user variable",
    },
    CommandSpec {
        verb: "var.delete",
        args: "<name>",
        summary: "Delete a user variable by name",
    },
    CommandSpec {
        verb: "var.reset",
        args: "",
        summary: "Clear all user variables (keeps ans)",
    },
    CommandSpec {
        verb: "const.insert",
        args: "<pi|e|tau|phi|c|g>",
        summary: "Insert built-in mathematical constant",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Persist calculator workspace state",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh calculator status summary",
    },
];

/// Side effects requested by `handle_semantic_act` for the OS event loop.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub copy_text: Option<String>,
    pub save_state: bool,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SciCalc.
pub fn schema_json(state: &SciCalcState) -> String {
    let tree = build_semantic_tree(state);
    app_semantic::format_schema_json("scicalc", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the window-local OS-native Semantic Control v3 tree for the current SciCalc state.
pub fn build_semantic_tree(state: &SciCalcState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} | ans={} | {} hist | {}",
        state.tab.label(),
        state.angle_mode.label(),
        format_eval_value(&state.env.ans),
        state.history.len(),
        state.preview_badge_text()
    );
    tree.app_control(Layout::app_control_rect(), "SciCalc Control", &ctl_summary);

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
    tree.button(
        ID_BTN_COPY_RESULT,
        Layout::copy_result_rect(),
        "Copy Result",
        true,
        false,
    );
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
    tree.button(
        ID_BTN_EVAL,
        Layout::eval_btn_rect(),
        "Evaluate (=)",
        true,
        false,
    );

    // 4. Active tab controls (well under MAX_NODES = 120)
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
            let total = state.history.len();
            let max_scroll = total.saturating_sub(VISIBLE_HIST_ROWS);
            let scroll = state.hist_scroll.min(max_scroll);
            tree.button(
                ID_HIST_SCROLL_UP,
                Layout::hist_scroll_up_rect(),
                "Scroll History Up",
                scroll > 0,
                false,
            );
            tree.button(
                ID_HIST_SCROLL_DOWN,
                Layout::hist_scroll_down_rect(),
                "Scroll History Down",
                scroll + VISIBLE_HIST_ROWS < total,
                false,
            );
            let hist_val = format!("{}/{} items", scroll, total);
            tree.scrollarea(
                ID_HIST_LIST,
                Layout::history_list_rect(),
                "History Tape",
                &hist_val,
            );
            for vis in 0..VISIBLE_HIST_ROWS {
                let hi = scroll + vis;
                let Some(entry) = state.history.get(hi) else {
                    break;
                };
                let val = format!("= {}", entry.result);
                tree.list_item_in(
                    ID_HIST_ROW_BASE + vis as u32,
                    ID_HIST_LIST,
                    Layout::history_row_rect(vis),
                    &entry.expr,
                    &val,
                    false,
                );
            }
        }
        CalcTab::Programmer => {
            let bases = state.prog_bases();
            let bases_summary = format!("{} {}", state.bit_width.label(), bases.hex_raw);
            tree.list(
                ID_PROG_BASES_LIST,
                Layout::prog_bases_list_rect(),
                "Number Bases",
                &bases_summary,
            );
            let base_rows = [
                (BaseKind::Hex, &bases.hex_display),
                (BaseKind::Dec, &bases.dec_display),
                (BaseKind::Oct, &bases.oct_display),
                (BaseKind::Bin, &bases.bin_display),
            ];
            for (kind, display) in base_rows {
                tree.list_item_in(
                    ID_PROG_BASE_ROW + kind as u32,
                    ID_PROG_BASES_LIST,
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
            tree.push(
                ID_BIT_SUMMARY,
                Role::Canvas,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL | CAP_ADJUST,
                Layout::bit_grid_body_rect(),
                "Bit Inspector",
                &summary,
            );
            for (idx, &(lbl, _)) in HEX_KEYS.iter().enumerate() {
                let sem_lbl = match lbl {
                    "Bksp" => String::from("Hex Backspace"),
                    "CLR" => String::from("Hex Clear"),
                    _ => format!("Hex Key {}", lbl),
                };
                tree.button(
                    ID_HEX_KEY_BASE + idx as u32,
                    Layout::hex_key_rect(idx),
                    &sem_lbl,
                    true,
                    false,
                );
            }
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
            tree.button(
                ID_UNIT_SWAP,
                Layout::unit_swap_rect(),
                "Swap Units",
                true,
                false,
            );
            tree.button(
                ID_UNIT_COPY,
                Layout::unit_copy_rect(),
                "Copy Conversion",
                true,
                false,
            );

            let units = state.unit_cat.units();
            let input_val = state.unit_input_value();
            let from_sym = units.get(state.unit_from).map(|u| u.symbol).unwrap_or("?");
            let to_sym = units.get(state.unit_to).map(|u| u.symbol).unwrap_or("?");
            tree.list(
                ID_UNIT_FROM_LIST,
                Layout::unit_from_list_rect(),
                "From Units",
                from_sym,
            );
            tree.list(
                ID_UNIT_TO_LIST,
                Layout::unit_to_list_rect(),
                "To Units",
                to_sym,
            );
            for (i, u) in units.iter().enumerate() {
                let from_lbl = format!("From: {} ({})", u.name, u.symbol);
                tree.list_item_in(
                    ID_UNIT_FROM_BASE + i as u32,
                    ID_UNIT_FROM_LIST,
                    Layout::unit_from_row_rect(i),
                    &from_lbl,
                    u.symbol,
                    state.unit_from == i,
                );
                let conv = convert_unit(state.unit_cat, state.unit_from, i, input_val)
                    .map(format_f64)
                    .unwrap_or_else(|| String::from("--"));
                let to_lbl = format!("To: {} ({})", u.name, u.symbol);
                tree.list_item_in(
                    ID_UNIT_TO_BASE + i as u32,
                    ID_UNIT_TO_LIST,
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
            let max_s = total.saturating_sub(VISIBLE_VAR_ROWS);
            let scroll = state.var_scroll.min(max_s);
            let vars_val = format!("{}/{} vars", scroll, total);
            tree.scrollarea(
                ID_VAR_LIST,
                Layout::var_list_rect(),
                "Variables List",
                &vars_val,
            );
            for vis in 0..VISIBLE_VAR_ROWS {
                let vi = scroll + vis;
                if vi >= total {
                    break;
                }
                if let Some((name, val, _)) = state.var_entry(vi) {
                    let formatted = format_eval_value(val);
                    tree.list_item_in(
                        ID_VAR_ROW_BASE + vis as u32,
                        ID_VAR_LIST,
                        Layout::var_row_rect(vis),
                        name,
                        &formatted,
                        false,
                    );
                }
            }
            tree.list(
                ID_CONST_LIST,
                Layout::const_list_rect(),
                "Built-in Constants",
                "6 constants",
            );
            for (i, c) in BUILTIN_CONSTS.iter().enumerate() {
                let val = format_f64(c.value);
                tree.list_item_in(
                    ID_CONST_ROW_BASE + i as u32,
                    ID_CONST_LIST,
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

// ---------------------------------------------------------------------------
// Helpers for Scroll / Adjust / Command parsing
// ---------------------------------------------------------------------------

fn handle_history_scroll(state: &mut SciCalcState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = state.history.len().saturating_sub(VISIBLE_HIST_ROWS);
    if verb_eq(s, "up") {
        let _ = state.scroll_history(-1);
    } else if verb_eq(s, "down") {
        let _ = state.scroll_history(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        let _ = state.scroll_history(-(VISIBLE_HIST_ROWS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        let _ = state.scroll_history(VISIBLE_HIST_ROWS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.hist_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.hist_scroll = max_scroll;
    } else if let Some(v) =
        parse_adjust_delta(s, state.hist_scroll as i32, 1, 0, max_scroll as i32)
    {
        state.hist_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(
        format!("History scroll {}/{}", state.hist_scroll, max_scroll),
        false,
    );
    SemanticOutcome::Ok
}

fn handle_var_scroll(state: &mut SciCalcState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = state.var_entry_count().saturating_sub(VISIBLE_VAR_ROWS);
    if verb_eq(s, "up") {
        let _ = state.scroll_vars(-1);
    } else if verb_eq(s, "down") {
        let _ = state.scroll_vars(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        let _ = state.scroll_vars(-(VISIBLE_VAR_ROWS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        let _ = state.scroll_vars(VISIBLE_VAR_ROWS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.var_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.var_scroll = max_scroll;
    } else if let Some(v) =
        parse_adjust_delta(s, state.var_scroll as i32, 1, 0, max_scroll as i32)
    {
        state.var_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(
        format!("Variables scroll {}/{}", state.var_scroll, max_scroll),
        false,
    );
    SemanticOutcome::Ok
}

fn handle_expr_adjust(state: &mut SciCalcState, raw: &str) -> SemanticOutcome {
    let cur_i32 = match &state.preview {
        LivePreview::Ok { value, .. } => {
            value.to_i64_saturating().clamp(i32::MIN as i64, i32::MAX as i64) as i32
        }
        _ => state
            .env
            .ans
            .to_i64_saturating()
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32,
    };
    let Some(next) = parse_adjust_delta(raw, cur_i32, 1, -1_000_000_000, 1_000_000_000) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_expr(&format!("{next}"));
    state.input_focused = true;
    state.set_status(format!("Adjusted expression to {next}"), false);
    SemanticOutcome::Ok
}

fn handle_bit_inspector_adjust(state: &mut SciCalcState, raw: &str) -> SemanticOutcome {
    let cur = state.prog_value.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    let Some(next) = parse_adjust_delta(raw, cur, 1, i32::MIN / 2, i32::MAX / 2) else {
        return SemanticOutcome::Unsupported;
    };
    let masked = (next as i64 as u64) & state.bit_width.mask();
    state.prog_value = state.bit_width.sign_extend(masked);
    let hex_lit = format!("0x{masked:X}");
    state.set_expr(&hex_lit);
    state.set_status(format!("Bit inspector adjusted -> {hex_lit}"), false);
    SemanticOutcome::Ok
}

fn parse_tab_name(s: &str) -> Option<CalcTab> {
    let t = s.trim();
    if verb_eq(t, "scientific") || verb_eq(t, "sci") || t == "0" {
        Some(CalcTab::Scientific)
    } else if verb_eq(t, "programmer") || verb_eq(t, "prog") || t == "1" {
        Some(CalcTab::Programmer)
    } else if verb_eq(t, "units") || verb_eq(t, "unit") || t == "2" {
        Some(CalcTab::Units)
    } else if verb_eq(t, "variables") || verb_eq(t, "vars") || verb_eq(t, "var") || t == "3" {
        Some(CalcTab::Variables)
    } else {
        None
    }
}

fn parse_bit_width(s: &str) -> Option<BitWidth> {
    let clean = s
        .trim()
        .strip_suffix("-bit")
        .or_else(|| s.trim().strip_suffix("bit"))
        .unwrap_or(s.trim())
        .trim();
    match clean {
        "64" => Some(BitWidth::Bits64),
        "32" => Some(BitWidth::Bits32),
        "16" => Some(BitWidth::Bits16),
        "8" => Some(BitWidth::Bits8),
        _ => None,
    }
}

fn parse_unit_category(s: &str) -> Option<UnitCategory> {
    let t = s.trim();
    if verb_eq(t, "length") || verb_eq(t, "len") || t == "0" {
        Some(UnitCategory::Length)
    } else if verb_eq(t, "mass") || verb_eq(t, "weight") || t == "1" {
        Some(UnitCategory::Mass)
    } else if verb_eq(t, "temperature") || verb_eq(t, "temp") || t == "2" {
        Some(UnitCategory::Temperature)
    } else if verb_eq(t, "data")
        || verb_eq(t, "storage")
        || verb_eq(t, "datastorage")
        || verb_eq(t, "data_storage")
        || t == "3"
    {
        Some(UnitCategory::DataStorage)
    } else if verb_eq(t, "time") || t == "4" {
        Some(UnitCategory::Time)
    } else {
        None
    }
}

fn find_unit_index(cat: UnitCategory, query: &str) -> Option<usize> {
    let q = query.trim();
    if let Ok(idx) = q.parse::<usize>() {
        return (idx < cat.units().len()).then_some(idx);
    }
    let units = cat.units();
    // Exact symbol match first (distinguishes MB vs MiB, m vs mm)
    if let Some(i) = units.iter().position(|u| u.symbol == q) {
        return Some(i);
    }
    // Case-insensitive symbol or name match
    units
        .iter()
        .position(|u| u.symbol.eq_ignore_ascii_case(q) || u.name.eq_ignore_ascii_case(q))
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let bytes = t.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

/// Execute a Semantic Control v3 command string against `SciCalcState`.
pub fn execute_command(
    state: &mut SciCalcState,
    raw: &str,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "eval") {
        let expr_str = unquote_if_wrapped(args);
        if !expr_str.is_empty() {
            state.set_expr(expr_str);
        }
        state.input_focused = true;
        return if state.evaluate_current() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "expr") {
        let expr_str = unquote_if_wrapped(args);
        state.set_expr(expr_str);
        state.input_focused = true;
        state.set_status("Updated expression input", false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "insert") {
        let text = unquote_if_wrapped(args);
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.insert_str(text);
        state.input_focused = true;
        state.set_status(format!("Inserted '{text}'"), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        state.clear_expr();
        state.input_focused = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "backspace") || verb_eq(verb, "bksp") {
        state.input_focused = true;
        let _ = state.backspace();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let Some(tab) = parse_tab_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.switch_tab(tab);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "angle") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_angle_mode();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "deg") {
            state.angle_mode = AngleMode::Deg;
            state.recompute_preview();
            state.dirty_persist = true;
            state.set_status("Angle mode set to DEG", false);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "rad") {
            state.angle_mode = AngleMode::Rad;
            state.recompute_preview();
            state.dirty_persist = true;
            state.set_status("Angle mode set to RAD", false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "copy") {
        let a = args.trim();
        let txt = if a.is_empty() || verb_eq(a, "result") {
            let t = state.result_copy_text();
            state.set_status(format!("Copied {t} to clipboard"), false);
            t
        } else if verb_eq(a, "hex") {
            state.copy_base(BaseKind::Hex)
        } else if verb_eq(a, "dec") {
            state.copy_base(BaseKind::Dec)
        } else if verb_eq(a, "oct") {
            state.copy_base(BaseKind::Oct)
        } else if verb_eq(a, "bin") {
            state.copy_base(BaseKind::Bin)
        } else {
            return SemanticOutcome::Unsupported;
        };
        effects.copy_text = Some(txt);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mem.store") {
        let name = parse_kv_arg(args, "name")
            .unwrap_or_else(|| {
                let (tok, _) = parse_command_line(args);
                if tok.is_empty() {
                    "m"
                } else {
                    tok
                }
            });
        let val: EvalValue = match &state.preview {
            LivePreview::Ok { value, .. } => value.clone(),
            _ => state.env.ans.clone(),
        };
        return match state.env.set(name, val.clone()) {
            Ok(()) => {
                state.recompute_preview();
                state.dirty_persist = true;
                state.set_status(
                    format!("Stored {} = {}", name, format_eval_value(&val)),
                    false,
                );
                SemanticOutcome::Ok
            }
            Err(e) => {
                state.set_status(format!("Error: {}", e.message), true);
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "mem.recall") {
        let name = parse_kv_arg(args, "name")
            .unwrap_or_else(|| {
                let (tok, _) = parse_command_line(args);
                if tok.is_empty() {
                    "m"
                } else {
                    tok
                }
            });
        let Some(val) = state.env.get(name) else {
            state.set_status(format!("Memory var '{name}' not set"), true);
            return SemanticOutcome::Unsupported;
        };
        state.insert_str(name);
        state.input_focused = true;
        state.set_status(
            format!("Recalled {name} (= {})", format_eval_value(&val)),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mem.clear") {
        let name = parse_kv_arg(args, "name")
            .unwrap_or_else(|| {
                let (tok, _) = parse_command_line(args);
                if tok.is_empty() {
                    "m"
                } else {
                    tok
                }
            });
        if state.env.remove(name) {
            state.recompute_preview();
            state.dirty_persist = true;
            state.set_status(format!("Cleared memory var '{name}'"), false);
        } else {
            state.set_status(format!("Memory var '{name}' already empty"), false);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "history.recall") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.recall_history(idx) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "history.scroll") {
        return handle_history_scroll(state, args);
    }

    if verb_eq(verb, "history.clear") {
        state.clear_history();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "prog.width") {
        let Some(w) = parse_bit_width(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_bit_width(w);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "prog.signed") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_prog_signed();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            state.prog_signed = true;
            state.dirty_persist = true;
            state.set_status("Programmer display: Signed two's complement", false);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            state.prog_signed = false;
            state.dirty_persist = true;
            state.set_status("Programmer display: Unsigned", false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "prog.bit") {
        let Ok(bit) = args.trim().parse::<u8>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.toggle_bit(bit) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "prog.op") {
        let a = args.trim();
        let qa = if verb_eq(a, "shl1") || a == "<<1" || verb_eq(a, "shl") {
            BitQuickAction::Shl1
        } else if verb_eq(a, "shr1") || a == ">>1" || verb_eq(a, "shr") {
            BitQuickAction::Shr1
        } else if verb_eq(a, "not") || verb_eq(a, "inv") || a == "~" {
            BitQuickAction::Not
        } else if verb_eq(a, "zero") || a == "0" {
            BitQuickAction::Zero
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.apply_bit_quick(qa);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "unit.cat") {
        let Some(cat) = parse_unit_category(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_unit_category(cat);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "unit.set") {
        if let Some(cat_str) = parse_kv_arg(args, "cat") {
            let Some(cat) = parse_unit_category(cat_str) else {
                return SemanticOutcome::Unsupported;
            };
            state.set_unit_category(cat);
        }
        let from_arg = parse_kv_arg(args, "from");
        let to_arg = parse_kv_arg(args, "to");
        let val_arg = parse_kv_arg(args, "value");
        if from_arg.is_none() && to_arg.is_none() && val_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
        if let Some(f) = from_arg {
            let Some(idx) = find_unit_index(state.unit_cat, f) else {
                return SemanticOutcome::Unsupported;
            };
            state.unit_from = idx;
        }
        if let Some(t) = to_arg {
            let Some(idx) = find_unit_index(state.unit_cat, t) else {
                return SemanticOutcome::Unsupported;
            };
            state.unit_to = idx;
        }
        if let Some(v) = val_arg {
            state.set_expr(v);
        }
        state.set_status(format!("Converted: {}", state.unit_summary_text()), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "unit.swap") {
        state.swap_units();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "var.set") {
        let assignment = if let (Some(n), Some(v)) =
            (parse_kv_arg(args, "name"), parse_kv_arg(args, "value"))
        {
            format!("{n} = {v}")
        } else {
            let trimmed = args.trim();
            if !trimmed.contains('=') {
                return SemanticOutcome::Unsupported;
            }
            String::from(trimmed)
        };
        state.set_expr(&assignment);
        return if state.evaluate_current() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "var.delete") {
        let name = args.trim();
        if name.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        return if state.env.remove(name) {
            state.recompute_preview();
            state.dirty_persist = true;
            state.set_status(format!("Deleted variable '{name}'"), false);
            SemanticOutcome::Ok
        } else {
            state.set_status(format!("Variable '{name}' not found"), true);
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "var.reset") {
        state.reset_user_vars();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "const.insert") {
        let name = args.trim();
        let Some(idx) = BUILTIN_CONSTS
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
        else {
            return SemanticOutcome::Unsupported;
        };
        state.insert_const_by_index(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        effects.save_state = true;
        state.dirty_persist = true;
        state.set_status("Requested workspace save", false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.set_status(
            "Cmds: eval, expr, tab, angle, mem.*, history.*, prog.*, unit.*, var.*, save, schema, status",
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.set_status(
            format!(
                "Schema v3: {} cmds, {}B JSON",
                COMMANDS.len(),
                json.len()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let msg = format!(
            "{} | {} | ans={} | {} hist | {} vars | {}",
            state.tab.label(),
            state.angle_mode.label(),
            format_eval_value(&state.env.ans),
            state.history.len(),
            state.env.vars.len(),
            state.preview_badge_text()
        );
        state.set_status(msg, false);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming OS-native `OP_SEMANTIC_ACT` against `SciCalcState`.
pub fn handle_semantic_act(
    state: &mut SciCalcState,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    // 0. Root App Command Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd, effects)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Invoke => execute_command(state, "status", effects),
            _ => SemanticOutcome::Unsupported,
        };
    }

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
            SemanticAction::Adjust(arg) => {
                let cur = state.tab.index() as i32;
                let max = (CalcTab::ALL.len() - 1) as i32;
                let Some(next) = parse_adjust_delta(arg, cur, 1, 0, max) else {
                    return SemanticOutcome::Unsupported;
                };
                if let Some(t) = CalcTab::from_index(next as usize) {
                    state.switch_tab(t);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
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
            SemanticAction::Adjust(arg) => return handle_expr_adjust(state, arg),
            SemanticAction::Command(cmd) => return execute_command(state, cmd, effects),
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
            if node_id == ID_HIST_SCROLL_UP {
                return match action {
                    SemanticAction::Invoke => {
                        let _ = state.scroll_history(-2);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Scroll(arg) => handle_history_scroll(state, arg),
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if node_id == ID_HIST_SCROLL_DOWN {
                return match action {
                    SemanticAction::Invoke => {
                        let _ = state.scroll_history(2);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Scroll(arg) => handle_history_scroll(state, arg),
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if node_id == ID_HIST_LIST {
                return match action {
                    SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                        handle_history_scroll(state, arg)
                    }
                    SemanticAction::Focus => SemanticOutcome::Ok,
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
            if node_id == ID_PROG_BASES_LIST {
                return match action {
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    _ => SemanticOutcome::Unsupported,
                };
            }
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
                    SemanticAction::Adjust(arg) => {
                        let cur = BitWidth::ALL
                            .iter()
                            .position(|w| *w == state.bit_width)
                            .unwrap_or(1) as i32;
                        let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 3) else {
                            return SemanticOutcome::Unsupported;
                        };
                        state.set_bit_width(BitWidth::ALL[next as usize]);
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
                return match action {
                    SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                        execute_command(state, cmd, effects)
                    }
                    SemanticAction::Scroll(arg) => {
                        let s = arg.trim();
                        if verb_eq(s, "left") || verb_eq(s, "up") {
                            state.apply_bit_quick(BitQuickAction::Shl1);
                            SemanticOutcome::Ok
                        } else if verb_eq(s, "right") || verb_eq(s, "down") {
                            state.apply_bit_quick(BitQuickAction::Shr1);
                            SemanticOutcome::Ok
                        } else if verb_eq(s, "reset") || verb_eq(s, "zero") {
                            state.apply_bit_quick(BitQuickAction::Zero);
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    }
                    SemanticAction::Adjust(arg) => handle_bit_inspector_adjust(state, arg),
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if (ID_HEX_KEY_BASE..ID_HEX_KEY_BASE + HEX_KEYS.len() as u32).contains(&node_id) {
                let idx = (node_id - ID_HEX_KEY_BASE) as usize;
                return match action {
                    SemanticAction::Invoke => {
                        state.press_hex_key(idx);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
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
            if node_id == ID_UNIT_FROM_LIST || node_id == ID_UNIT_TO_LIST {
                return match action {
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    _ => SemanticOutcome::Unsupported,
                };
            }
            let ulen = state.unit_cat.units().len() as u32;
            if (ID_UNIT_FROM_BASE..ID_UNIT_FROM_BASE + ulen).contains(&node_id) {
                let idx = (node_id - ID_UNIT_FROM_BASE) as usize;
                return match action {
                    SemanticAction::Select | SemanticAction::Invoke => {
                        state.unit_from = idx;
                        state.set_status(
                            format!("Converted: {}", state.unit_summary_text()),
                            false,
                        );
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
                        state.set_status(
                            format!("Converted: {}", state.unit_summary_text()),
                            false,
                        );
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
            if node_id == ID_VAR_LIST {
                return match action {
                    SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                        handle_var_scroll(state, arg)
                    }
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    _ => SemanticOutcome::Unsupported,
                };
            }
            if node_id == ID_CONST_LIST {
                return match action {
                    SemanticAction::Focus => SemanticOutcome::Ok,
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
// Semantic Control v3 Host Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticLogger,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_SECRET, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i));
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_v3_valid_across_all_tabs_and_no_secret_leaks() {
        let mut st = SciCalcState::new();
        for tab in CalcTab::ALL {
            st.switch_tab(tab);
            let tree = build_semantic_tree(&st);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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
        tree1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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
            handle_semantic_act(
                &mut st,
                ID_HIST_ROW_BASE + 1,
                SemanticAction::Select,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.expr, "45 * pi");

        // Switch to Units tab -> Data Storage -> convert 2048 MiB to GiB
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_BASE + 2, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_EXPR_INPUT,
                SemanticAction::SetValue("2048"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_UNIT_CAT_BASE + 3,
                SemanticAction::Select,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        let utree = build_semantic_tree(&st);
        utree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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
        ptree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(ptree.find(ID_PROG_BASE_ROW).unwrap().value, "0x0000_00F0");
        assert_eq!(ptree.find(ID_PROG_BASE_ROW + 1).unwrap().value, "240");

        // Shift Left 1 quick action doubles 0xF0 -> 0x1E0
        assert_eq!(
            handle_semantic_act(&mut st, ID_BITACT_BASE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.prog_value, 0x1E0);

        // Hex keypad key 'A' inserts 'A'
        assert_eq!(
            handle_semantic_act(&mut st, ID_HEX_KEY_BASE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.expr.ends_with('A'));

        // Clear History empties history
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_BTN_CLEAR_HISTORY,
                SemanticAction::Invoke,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(st.history.is_empty());
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut st = SciCalcState::new();
        let mut eff = SemanticEffects::default();

        // Populate enough history to exercise ScrollArea scrolling
        for i in 1..=10 {
            assert_eq!(
                handle_semantic_act(
                    &mut st,
                    NID_APP_CTL,
                    SemanticAction::Command(&format!("eval {} * 2", i)),
                    &mut eff,
                ),
                SemanticOutcome::Ok
            );
        }
        assert!(st.history.len() >= 10);

        // Scroll history ScrollArea & Adjust expression
        assert_eq!(
            handle_semantic_act(&mut st, ID_HIST_LIST, SemanticAction::Scroll("down"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.hist_scroll, 1);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_HIST_LIST,
                SemanticAction::Scroll("bottom"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(st.hist_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut st, ID_HIST_LIST, SemanticAction::Scroll("top"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.hist_scroll, 0);

        // Adjust expression value (+5)
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXPR_INPUT, SemanticAction::SetValue("40"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXPR_INPUT, SemanticAction::Adjust("+5"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.expr, "45");

        // NID_APP_CTL SetValue fallback maps cleanly to Command
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("angle rad"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.angle_mode, AngleMode::Rad);

        // Memory store, recall, clear
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("eval 123"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("mem.store"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.env.get("m").unwrap().int, Some(123));
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("clear"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("mem.recall"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.expr, "m");
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("mem.clear"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(st.env.get("m").is_none());

        // Programmer commands + Bit Inspector Scroll & Adjust
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("tab programmer"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("prog.width 16"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.bit_width, BitWidth::Bits16);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("prog.signed off"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(!st.prog_signed);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("prog.op zero"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("prog.bit 3"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.prog_value, 8);
        assert_eq!(
            handle_semantic_act(&mut st, ID_BIT_SUMMARY, SemanticAction::Scroll("left"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.prog_value, 16);
        assert_eq!(
            handle_semantic_act(&mut st, ID_BIT_SUMMARY, SemanticAction::Adjust("+4"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.prog_value, 20);

        // Units commands
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("unit.set cat=temp from=C to=F value=100"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.unit_summary_text(), "100 C = 212 F");
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("unit.swap"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );

        // Variables commands + var scroll
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("var.set speed = 99"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.env.get("speed").unwrap().int, Some(99));
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("var.delete speed"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(st.env.get("speed").is_none());

        // Copy, save, help, schema, status
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("copy hex"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(eff.copy_text.is_some());
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("save"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(eff.save_state);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("help"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("eval"));
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("schema"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("status"),
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut st = SciCalcState::new();
        let mut eff = SemanticEffects::default();
        let mut logger = SemanticLogger::new("scicalc");
        let tree = build_semantic_tree(&st);

        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("eval 6 * 7")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act, &mut eff),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.env.ans.int, Some(42));
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "SciCalc Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let st = SciCalcState::new();
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"scicalc\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&SciCalcState::new())"
        );
    }

    #[test]
    fn semantic_interactive_rects_never_overlap_and_stay_within_window() {
        let mut st = SciCalcState::new();
        for tab in CalcTab::ALL {
            st.switch_tab(tab);
            let tree = build_semantic_tree(&st);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            let interactive: alloc::vec::Vec<_> = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & app_semantic::ST_INTERACTIVE) != 0)
                .collect();
            for i in 0..interactive.len() {
                for j in (i + 1)..interactive.len() {
                    let a = interactive[i];
                    let b = interactive[j];
                    if a.parent_id == b.id || b.parent_id == a.id {
                        continue;
                    }
                    let overlap_x = a.rect.left < b.rect.right && b.rect.left < a.rect.right;
                    let overlap_y = a.rect.top < b.rect.bottom && b.rect.top < a.rect.bottom;
                    assert!(
                        !(overlap_x && overlap_y),
                        "tab {:?}: interactive nodes {} ('{}') {:?} and {} ('{}') {:?} overlap",
                        tab,
                        a.id,
                        a.label,
                        a.rect,
                        b.id,
                        b.label,
                        b.rect
                    );
                }
            }
        }
    }
}
