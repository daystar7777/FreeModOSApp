//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` dispatcher
//! for SheetLite.
//! Pure and cross-target: compiles and unit-tests on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use crate::{
    csv_io::format_bytes,
    engine::{NumberFormat, QuickFormula, APPDATA_DIR, COLS, MAX_SHEETS, ROWS},
    formula::{col_to_letters, parse_cell_ref, CellAddr},
    layout::{
        FocusTarget, Hit, SideTab, TITLEBAR_H, VISIBLE_COLS, VISIBLE_FILES, VISIBLE_ROWS, WIN_W,
    },
    state::{SheetState, StatusTone},
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved):
// 10..29 : Tabs, Navigation & Scroll Controls
pub const NODE_SIDE_TAB_INSPECTOR: u32 = 10;
pub const NODE_SIDE_TAB_FILES: u32 = 11;
pub const NODE_SHEET_TAB_BASE: u32 = 12; // 12..=17 (up to MAX_SHEETS = 6)
pub const NODE_SHEET_ADD: u32 = 18;
pub const NODE_HSCROLL_LEFT: u32 = 19;
pub const NODE_HSCROLL_RIGHT: u32 = 20;
pub const NODE_VSCROLL: u32 = 21;
pub const NODE_HSCROLL_BAR: u32 = 22;

// 30..59 : Toolbar, Formula Controls, Quick Formulas & File Drawer Actions
pub const NODE_BTN_SAVE: u32 = 30;
pub const NODE_BTN_CSV: u32 = 31;
pub const NODE_BTN_TSV: u32 = 32;
pub const NODE_BTN_FILES: u32 = 33;
pub const NODE_BTN_SORT_ASC: u32 = 34;
pub const NODE_BTN_SORT_DESC: u32 = 35;
pub const NODE_BTN_FMT_AUTO: u32 = 36;
pub const NODE_BTN_FMT_CURRENCY: u32 = 37;
pub const NODE_BTN_FMT_PERCENT: u32 = 38;
pub const NODE_BTN_FMT_FIXED2: u32 = 39;
pub const NODE_BTN_BOLD: u32 = 40;
pub const NODE_BTN_ADD_ROW: u32 = 41;
pub const NODE_BTN_UNDO: u32 = 42;
pub const NODE_BTN_FILTER_CLEAR: u32 = 43;
pub const NODE_BTN_FX: u32 = 44;
pub const NODE_BTN_FORMULA_APPLY: u32 = 45;
pub const NODE_BTN_FORMULA_CANCEL: u32 = 46;
pub const NODE_QF_BASE: u32 = 47; // 47..=52 (6 QuickFormula buttons)
pub const NODE_BTN_FILE_REFRESH: u32 = 53;
pub const NODE_BTN_FILE_NEW: u32 = 54;
pub const NODE_BTN_FILE_RESET: u32 = 55;

// 60..79 : Textboxes & Inputs
pub const NODE_INPUT_FILTER: u32 = 60;
pub const NODE_INPUT_FORMULA: u32 = 61;
pub const NODE_INPUT_NAME_BOX: u32 = 62;

// 80..119 : Visible Grid Columns, Rows, Active Row Cells & Files List
pub const NODE_COL_HDR_BASE: u32 = 80; // 80..=85 (6 visible columns)
pub const NODE_ROW_BASE: u32 = 86; // 86..=99 (14 visible rows)
pub const NODE_ACTIVE_CELL_BASE: u32 = 100; // 100..=105 (6 visible cells on active row)
pub const NODE_FILE_ROW_BASE: u32 = 106; // 106..=114 (up to 9 visible files)

// 120..139 : Outputs, Computed Readouts, Containers & Status
pub const NODE_OUT_CELL_CARD: u32 = 120;
pub const NODE_OUT_FORMULA_PREVIEW: u32 = 121;
pub const NODE_OUT_COL_STATS: u32 = 122;
pub const NODE_OUT_GRID_SUMMARY: u32 = 123;
pub const NODE_OUT_STATUS: u32 = 124;
pub const NODE_OUT_SHEET_SUMMARY: u32 = 125;
pub const NODE_OUT_FILES_DIR: u32 = 126;
pub const NODE_FILES_LIST: u32 = 127;

/// Complete declarative Semantic Control v3 command surface for SheetLite.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "cell.set",
        args: "[ref=<A1>] val=<TEXT|=FORMULA>",
        summary: "Set cell value or formula",
    },
    CommandSpec {
        verb: "cell.get",
        args: "[ref=<A1>]",
        summary: "Select cell and report value",
    },
    CommandSpec {
        verb: "cell.clear",
        args: "[ref=<A1>]",
        summary: "Clear active or target cell",
    },
    CommandSpec {
        verb: "goto",
        args: "<A1>",
        summary: "Jump cursor to cell ref",
    },
    CommandSpec {
        verb: "move",
        args: "<left|right|up|down|dc=N dr=N>",
        summary: "Move grid cursor by delta",
    },
    CommandSpec {
        verb: "formula",
        args: "<sum|avg|min|max|count|if|=<EXPR>>",
        summary: "Apply quick or custom formula",
    },
    CommandSpec {
        verb: "format",
        args: "<auto|currency|percent|fixed2>",
        summary: "Set active cell number format",
    },
    CommandSpec {
        verb: "bold",
        args: "[on|off|toggle]",
        summary: "Toggle or set cell bold",
    },
    CommandSpec {
        verb: "sort",
        args: "[col=<A..L>] <asc|desc>",
        summary: "Sort data rows by column",
    },
    CommandSpec {
        verb: "filter",
        args: "[<QUERY>|clear]",
        summary: "Filter visible rows or clear",
    },
    CommandSpec {
        verb: "row.add",
        args: "",
        summary: "Insert blank data row",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last sheet edit",
    },
    CommandSpec {
        verb: "sheet.select",
        args: "<idx|name>",
        summary: "Switch active worksheet tab",
    },
    CommandSpec {
        verb: "sheet.add",
        args: "[name=<NAME>]",
        summary: "Add a new blank worksheet",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|left|right|top|bottom|row=N|col=N>",
        summary: "Scroll sheet viewport",
    },
    CommandSpec {
        verb: "tab",
        args: "<inspector|files>",
        summary: "Switch right sidebar panel",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save workbook and CSV",
    },
    CommandSpec {
        verb: "export.csv",
        args: "",
        summary: "Export active sheet as CSV",
    },
    CommandSpec {
        verb: "export.tsv",
        args: "",
        summary: "Export active sheet as TSV",
    },
    CommandSpec {
        verb: "file.open",
        args: "<idx|name>",
        summary: "Open saved CSV/TSV file",
    },
    CommandSpec {
        verb: "file.refresh",
        args: "",
        summary: "Refresh saved file list",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Restore 3 starter sheets",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh sheet status summary",
    },
];

const QUICK_FORMULA_SEM_LABELS: [&str; 6] = [
    "Quick Formula SUM",
    "Quick Formula AVG",
    "Quick Formula MIN",
    "Quick Formula MAX",
    "Quick Formula COUNT",
    "Quick Formula IF",
];

const FORMAT_NODE_IDS: [u32; 4] = [
    NODE_BTN_FMT_AUTO,
    NODE_BTN_FMT_CURRENCY,
    NODE_BTN_FMT_PERCENT,
    NODE_BTN_FMT_FIXED2,
];

const FORMAT_SEM_LABELS: [&str; 4] = [
    "Format General",
    "Format Currency",
    "Format Percent",
    "Format Fixed 0.00",
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SheetLite.
pub fn schema_json(state: &SheetState) -> String {
    let tree = build_semantic_tree(state);
    app_semantic::format_schema_json("sheetlite", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Replay entries recorded on a temporary domain logger into the primary logger.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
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

/// Build the complete deterministic OS-native Semantic Control v3 tree for SheetLite.
pub fn build_semantic_tree(state: &SheetState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = &state.layout;
    let sheet = state.workbook.active_sheet();
    let stats = sheet.column_stats(sheet.cursor_col);
    let cur_cell = sheet.cell(sheet.cursor_col, sheet.cursor_row);
    let cur_addr = CellAddr {
        col: sheet.cursor_col,
        row: sheet.cursor_row,
    }
    .format_a1();
    let cur_disp = sheet.display_text(sheet.cursor_col, sheet.cursor_row);
    let editing = state.focus == FocusTarget::FormulaBar;
    let has_filter = !sheet.filter_query.is_empty();
    let total_sheets = state.workbook.sheets.len();

    // ── 0. Root Command/Action Controller (NID_APP_CTL = 1) ──────────────────
    let ctl_summary = format!(
        "{} | {}={} | {} rows | {}",
        sheet.name,
        cur_addr,
        if cur_disp.is_empty() {
            "empty"
        } else {
            cur_disp.as_str()
        },
        sheet.populated_row_count(),
        state.status_msg
    );
    tree.app_control(
        Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H),
        "SheetLite Control",
        &ctl_summary,
    );

    // ── 1. Tabs & Navigation (10..22) ────────────────────────────────────────
    tree.tab(
        NODE_SIDE_TAB_INSPECTOR,
        lay.side_tab_inspector,
        "Inspector Tab",
        state.side_tab == SideTab::Inspector,
        false,
    );
    tree.tab(
        NODE_SIDE_TAB_FILES,
        lay.side_tab_files,
        "Files Tab",
        state.side_tab == SideTab::Files,
        false,
    );

    let mut seen_sheet_labels: Vec<String> = Vec::with_capacity(total_sheets);
    for (i, s) in state.workbook.sheets.iter().enumerate().take(MAX_SHEETS) {
        let base = format!("Sheet: {}", s.name);
        let label = if seen_sheet_labels.iter().any(|prev| prev == &base) {
            format!("Sheet {}: {}", i + 1, s.name)
        } else {
            base
        };
        seen_sheet_labels.push(label.clone());
        tree.tab(
            NODE_SHEET_TAB_BASE + i as u32,
            lay.sheet_tab_rect(i, total_sheets),
            &label,
            i == state.workbook.active,
            false,
        );
    }
    if total_sheets < MAX_SHEETS {
        tree.button(
            NODE_SHEET_ADD,
            lay.sheet_add_rect(total_sheets),
            "New Sheet",
            true,
            false,
        );
    }

    tree.button(
        NODE_HSCROLL_LEFT,
        lay.hscroll_left,
        "Scroll Columns Left",
        sheet.scroll_col > 0,
        false,
    );
    tree.button(
        NODE_HSCROLL_RIGHT,
        lay.hscroll_right,
        "Scroll Columns Right",
        sheet.scroll_col + VISIBLE_COLS < COLS,
        false,
    );

    let max_row_scroll = sheet.visible_rows.len().saturating_sub(VISIBLE_ROWS);
    tree.push(
        NODE_VSCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        lay.vscroll_track,
        "Grid Vertical Scroll",
        &format!("row {}/{}", sheet.scroll_row, max_row_scroll),
    );
    let first_col = col_to_letters(sheet.scroll_col);
    let last_col = col_to_letters((sheet.scroll_col + VISIBLE_COLS - 1).min(COLS - 1));
    tree.push(
        NODE_HSCROLL_BAR,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_SCROLL,
        lay.hscroll_track,
        "Column Scroll",
        &format!("{first_col}-{last_col} ({}/{})", sheet.scroll_col, COLS.saturating_sub(VISIBLE_COLS)),
    );

    // ── 2. Toolbar & Actions (30..55) ────────────────────────────────────────
    tree.button(
        NODE_BTN_SAVE,
        lay.btn_save,
        "Save Workbook",
        true,
        state.workbook.any_dirty(),
    );
    tree.button(NODE_BTN_CSV, lay.btn_csv, "Export CSV", true, false);
    tree.button(NODE_BTN_TSV, lay.btn_tsv, "Export TSV", true, false);
    tree.button(
        NODE_BTN_FILES,
        lay.btn_files,
        "Toggle Files Panel",
        true,
        state.side_tab == SideTab::Files,
    );

    let sort_asc_on = sheet.sort_col == Some(sheet.cursor_col) && sheet.sort_asc;
    let sort_desc_on = sheet.sort_col == Some(sheet.cursor_col) && !sheet.sort_asc;
    tree.button(
        NODE_BTN_SORT_ASC,
        lay.btn_sort_asc,
        "Sort A-Z",
        true,
        sort_asc_on,
    );
    tree.button(
        NODE_BTN_SORT_DESC,
        lay.btn_sort_desc,
        "Sort Z-A",
        true,
        sort_desc_on,
    );

    for (i, fmt) in NumberFormat::ALL.iter().enumerate() {
        tree.button(
            FORMAT_NODE_IDS[i],
            lay.btn_fmt[i],
            FORMAT_SEM_LABELS[i],
            true,
            cur_cell.fmt == *fmt,
        );
    }
    tree.checkbox(
        NODE_BTN_BOLD,
        lay.btn_bold,
        "Bold Cell",
        cur_cell.bold,
        true,
    );
    tree.button(NODE_BTN_ADD_ROW, lay.btn_add_row, "Insert Row", true, false);
    tree.button(
        NODE_BTN_UNDO,
        lay.btn_undo,
        "Undo Edit",
        sheet.can_undo(),
        false,
    );
    if has_filter {
        tree.button(
            NODE_BTN_FILTER_CLEAR,
            lay.filter_clear,
            "Clear Filter",
            true,
            false,
        );
    }

    tree.button(
        NODE_BTN_FX,
        lay.btn_fx,
        "Insert Formula",
        true,
        cur_cell.is_formula(),
    );
    if editing {
        tree.button(
            NODE_BTN_FORMULA_APPLY,
            lay.btn_formula_apply,
            "Apply Formula",
            true,
            true,
        );
        tree.button(
            NODE_BTN_FORMULA_CANCEL,
            lay.btn_formula_cancel,
            "Cancel Formula",
            true,
            false,
        );
    }

    match state.side_tab {
        SideTab::Inspector => {
            for i in 0..QuickFormula::ALL.len() {
                tree.button(
                    NODE_QF_BASE + i as u32,
                    lay.quick_formula_btns[i],
                    QUICK_FORMULA_SEM_LABELS[i],
                    true,
                    false,
                );
            }
        }
        SideTab::Files => {
            tree.button(
                NODE_BTN_FILE_REFRESH,
                lay.btn_file_refresh,
                "Refresh Files",
                true,
                false,
            );
            tree.button(
                NODE_BTN_FILE_NEW,
                lay.btn_new_sheet,
                "New Blank Sheet",
                total_sheets < MAX_SHEETS,
                false,
            );
            tree.button(
                NODE_BTN_FILE_RESET,
                lay.btn_file_reset,
                "Reset Starter Sheets",
                true,
                false,
            );
        }
    }

    // ── 3. Textboxes & Inputs (60..62) ───────────────────────────────────────
    let filter_rect = if has_filter {
        Rect::new(
            lay.filter_box.left,
            lay.filter_box.top,
            (lay.filter_clear.left - 1).max(lay.filter_box.left + 1),
            lay.filter_box.bottom,
        )
    } else {
        lay.filter_box
    };
    tree.textbox(
        NODE_INPUT_FILTER,
        filter_rect,
        "Filter Rows",
        &sheet.filter_query,
        state.focus == FocusTarget::FilterBox,
    );
    let formula_val = if editing {
        state.formula_buf.as_str()
    } else {
        cur_cell.raw.as_str()
    };
    tree.textbox(
        NODE_INPUT_FORMULA,
        lay.formula_input,
        "Formula Bar",
        formula_val,
        editing,
    );
    tree.textbox(
        NODE_INPUT_NAME_BOX,
        lay.name_box,
        "Cell Reference",
        &cur_addr,
        false,
    );

    // ── 4. Active Sheet Grid Document (parent of visible rows & active cells) ─
    let grid_val = if has_filter {
        format!(
            "{} | {cur_addr}={} | Filter '{}' ({} rows)",
            sheet.name,
            if cur_disp.is_empty() {
                "empty"
            } else {
                cur_disp.as_str()
            },
            sheet.filter_query,
            sheet.visible_rows.len().saturating_sub(1),
        )
    } else {
        format!(
            "{} | {cur_addr}={} | {} rows | Cols {first_col}-{last_col}",
            sheet.name,
            if cur_disp.is_empty() {
                "empty"
            } else {
                cur_disp.as_str()
            },
            sheet.populated_row_count(),
        )
    };
    let mut grid_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL | CAP_COMMAND;
    if state.focus == FocusTarget::Grid {
        grid_st |= ST_FOCUSED;
    }
    tree.push(
        NODE_OUT_GRID_SUMMARY,
        Role::Document,
        grid_st,
        lay.grid_cells_area,
        "Active Sheet Grid",
        &grid_val,
    );

    // ── 5. Visible Columns, Rows, Active Row Cells & Files (80..114) ─────────
    for vc in 0..VISIBLE_COLS {
        let col = (sheet.scroll_col + vc).min(COLS - 1);
        let col_ltr = col_to_letters(col);
        let hdr = sheet.display_text(col, 0);
        let mut label = if hdr.is_empty() {
            format!("Column {col_ltr}")
        } else {
            format!("Column {col_ltr}: {hdr}")
        };
        if sheet.sort_col == Some(col) {
            label.push_str(if sheet.sort_asc { " (A-Z)" } else { " (Z-A)" });
        }
        tree.button(
            NODE_COL_HDR_BASE + vc as u32,
            lay.col_headers[vc],
            &label,
            true,
            col == sheet.cursor_col,
        );
    }

    for vr in 0..VISIBLE_ROWS {
        let Some(&row) = sheet.visible_rows.get(sheet.scroll_row + vr) else {
            continue;
        };
        let first_val = sheet.display_text(sheet.scroll_col, row);
        let label = if first_val.is_empty() {
            format!("Row {}", row + 1)
        } else {
            format!("Row {}: {}", row + 1, short_prefix(&first_val, 30))
        };
        let row_summary = format_visible_row_summary(sheet, row, !first_val.is_empty());
        tree.list_item_in(
            NODE_ROW_BASE + vr as u32,
            NODE_OUT_GRID_SUMMARY,
            lay.row_headers[vr],
            &label,
            &row_summary,
            row == sheet.cursor_row,
        );
    }

    if let Some(vis_pos) = sheet
        .visible_rows
        .iter()
        .position(|&r| r == sheet.cursor_row)
    {
        if vis_pos >= sheet.scroll_row && vis_pos < sheet.scroll_row + VISIBLE_ROWS {
            let cursor_vr = vis_pos - sheet.scroll_row;
            for vc in 0..VISIBLE_COLS {
                let col = (sheet.scroll_col + vc).min(COLS - 1);
                let cell = sheet.cell(col, sheet.cursor_row);
                let disp = sheet.display_text(col, sheet.cursor_row);
                let addr = CellAddr {
                    col,
                    row: sheet.cursor_row,
                }
                .format_a1();
                let value = if cell.is_formula() {
                    format!("{disp} ({})", cell.raw)
                } else if disp.is_empty() {
                    String::from("(empty)")
                } else {
                    disp
                };
                let mut st = ST_VISIBLE
                    | ST_ENABLED
                    | ST_INTERACTIVE
                    | CAP_SELECT
                    | CAP_INVOKE
                    | CAP_SET_VALUE;
                if col == sheet.cursor_col {
                    st |= ST_SELECTED;
                }
                tree.push_child(
                    NODE_ACTIVE_CELL_BASE + vc as u32,
                    NODE_OUT_GRID_SUMMARY,
                    Role::ListItem,
                    st,
                    lay.cell_rect(vc, cursor_vr),
                    &format!("Cell {addr}"),
                    &value,
                );
            }
        }
    }

    if state.side_tab == SideTab::Files {
        tree.list(
            NODE_FILES_LIST,
            lay.files_list_area,
            "Files List",
            &format!("{} files", state.files.len()),
        );
        for (i, entry) in state.files.iter().take(VISIBLE_FILES).enumerate() {
            let label = format!("File {}: {}", i + 1, entry.name);
            let value = format!("{} | {}", format_bytes(entry.size as usize), entry.path);
            tree.list_item_in(
                NODE_FILE_ROW_BASE + i as u32,
                NODE_FILES_LIST,
                lay.file_rows[i],
                &label,
                &value,
                false,
            );
        }
    }

    // ── 6. Outputs, Computed Readouts & Status (120..126) ────────────────────
    match state.side_tab {
        SideTab::Inspector => {
            let shown_val = if cur_disp.is_empty() {
                "(empty)"
            } else {
                cur_disp.as_str()
            };
            let cell_val = if cur_cell.is_formula() {
                format!(
                    "{cur_addr} = {shown_val} | {} | {}{}",
                    cur_cell.raw,
                    cur_cell.fmt.name(),
                    if cur_cell.bold { " Bold" } else { "" }
                )
            } else {
                format!(
                    "{cur_addr} = {shown_val} | {}{}",
                    cur_cell.fmt.name(),
                    if cur_cell.bold { " Bold" } else { "" }
                )
            };
            tree.panel(NODE_OUT_CELL_CARD, lay.card_cell, "Selected Cell", &cell_val);

            let stats_val = if stats.count == 0 {
                format!(
                    "Col {} {}: no numeric values",
                    col_to_letters(stats.col),
                    stats.header
                )
            } else {
                format!(
                    "Col {} {} (n={}): SUM {} AVG {} MIN {} MAX {}",
                    col_to_letters(stats.col),
                    stats.header,
                    stats.count,
                    sheet.format_kpi_dec(&stats, stats.sum),
                    sheet.format_kpi_dec(&stats, stats.avg),
                    sheet.format_kpi_dec(&stats, stats.min),
                    sheet.format_kpi_dec(&stats, stats.max),
                )
            };
            tree.panel(
                NODE_OUT_COL_STATS,
                lay.card_stats,
                "Column Statistics",
                &stats_val,
            );
        }
        SideTab::Files => {
            tree.label_val(
                NODE_OUT_FILES_DIR,
                lay.files_dir_bar,
                "Files Directory",
                &format!("{APPDATA_DIR} ({} files)", state.files.len()),
            );
        }
    }

    if !editing {
        let preview_val = if cur_disp.is_empty() {
            String::from("Empty cell")
        } else {
            cur_disp.clone()
        };
        tree.label_val(
            NODE_OUT_FORMULA_PREVIEW,
            lay.formula_preview,
            "Computed Value",
            &preview_val,
        );
    }

    tree.label_val(
        NODE_OUT_STATUS,
        lay.status_bar,
        "Status",
        &state.status_msg,
    );

    let metrics_val = if stats.count > 0 {
        format!(
            "Col {} Sum: {} | Avg: {} | {} rows",
            col_to_letters(stats.col),
            sheet.format_stat_dec(&stats, stats.sum),
            sheet.format_stat_dec(&stats, stats.avg),
            sheet.populated_row_count()
        )
    } else {
        format!("{} populated rows", sheet.populated_row_count())
    };
    tree.label_val(
        NODE_OUT_SHEET_SUMMARY,
        lay.tabs_hint_area,
        "Sheet Metrics",
        &metrics_val,
    );

    tree
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_col_spec(s: &str) -> Option<usize> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(n) = t.parse::<usize>() {
        return (n < COLS).then_some(n);
    }
    if t.len() <= 2 && t.bytes().all(|b| b.is_ascii_alphabetic()) {
        let mut col = 0usize;
        for b in t.bytes() {
            col = col * 26 + ((b.to_ascii_uppercase() - b'A') as usize + 1);
        }
        let idx = col.checked_sub(1)?;
        return (idx < COLS).then_some(idx);
    }
    None
}

fn parse_format_spec(s: &str) -> Option<NumberFormat> {
    let t = s.trim();
    if verb_eq(t, "auto") || verb_eq(t, "gen") || verb_eq(t, "general") {
        Some(NumberFormat::Auto)
    } else if verb_eq(t, "currency") || verb_eq(t, "usd") || t == "$" {
        Some(NumberFormat::Currency)
    } else if verb_eq(t, "percent") || verb_eq(t, "pct") || t == "%" {
        Some(NumberFormat::Percent)
    } else if verb_eq(t, "fixed2") || verb_eq(t, "fixed") || t == ".00" || t == "0.00" {
        Some(NumberFormat::Fixed2)
    } else {
        None
    }
}

fn handle_row_scroll(state: &mut SheetState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur = state.workbook.active_sheet().scroll_row;
    let max_s = state
        .workbook
        .active_sheet()
        .visible_rows
        .len()
        .saturating_sub(VISIBLE_ROWS);
    let next = if verb_eq(s, "up") {
        cur.saturating_sub(3)
    } else if verb_eq(s, "down") {
        (cur + 3).min(max_s)
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        cur.saturating_sub(VISIBLE_ROWS)
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        (cur + VISIBLE_ROWS).min(max_s)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_s
    } else if let Some(v) = parse_adjust_delta(s, cur as i32, 3, 0, max_s as i32) {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.set_scroll_row(next);
    SemanticOutcome::Ok
}

fn handle_col_scroll(state: &mut SheetState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur = state.workbook.active_sheet().scroll_col;
    let max_c = COLS.saturating_sub(VISIBLE_COLS);
    let next = if verb_eq(s, "left") || verb_eq(s, "dec") {
        cur.saturating_sub(1)
    } else if verb_eq(s, "right") || verb_eq(s, "inc") {
        (cur + 1).min(max_c)
    } else if verb_eq(s, "start") || verb_eq(s, "home") || verb_eq(s, "min") {
        0
    } else if verb_eq(s, "end") || verb_eq(s, "max") {
        max_c
    } else if let Some(v) = parse_adjust_delta(s, cur as i32, 1, 0, max_c as i32) {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.set_scroll_col(next);
    SemanticOutcome::Ok
}

fn handle_grid_scroll(state: &mut SheetState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let row_kv = parse_kv_arg(s, "row").or_else(|| parse_kv_arg(s, "dy"));
    let col_kv = parse_kv_arg(s, "col").or_else(|| parse_kv_arg(s, "dx"));
    if row_kv.is_some() || col_kv.is_some() {
        if let Some(rv) = row_kv {
            if handle_row_scroll(state, rv) != SemanticOutcome::Ok {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(cv) = col_kv {
            if handle_col_scroll(state, cv) != SemanticOutcome::Ok {
                return SemanticOutcome::Unsupported;
            }
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") || verb_eq(s, "right") {
        return handle_col_scroll(state, s);
    }
    handle_row_scroll(state, s)
}

/// Execute a Semantic Control v3 command string against `SheetState`.
pub fn execute_command(state: &mut SheetState, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "cell.set") || verb_eq(verb, "set") {
        let ref_kv = parse_kv_arg(args, "ref");
        let val_kv = parse_kv_arg(args, "val").or_else(|| parse_kv_arg(args, "value"));
        if let Some(val) = val_kv {
            let (col, row) = if let Some(r_str) = ref_kv {
                match parse_cell_ref(r_str.trim(), COLS, ROWS) {
                    Some((c, r, _, _)) => (c, r),
                    None => return SemanticOutcome::Unsupported,
                }
            } else {
                let s = state.workbook.active_sheet();
                (s.cursor_col, s.cursor_row)
            };
            state.set_cell_raw_direct(col, row, val);
            return SemanticOutcome::Ok;
        }
        // Positional form: `cell.set B2 4200` or `cell.set B2 "=SUM(C2:C9)"`
        let (tok, rest) = parse_command_line(args);
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Some((col, row, _, _)) = parse_cell_ref(tok, COLS, ROWS) {
            state.set_cell_raw_direct(col, row, unquote_if_wrapped(rest));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "cell.get") || verb_eq(verb, "get") {
        let target_ref = parse_kv_arg(args, "ref").unwrap_or(args.trim());
        if !target_ref.is_empty() && !state.select_cell_by_ref(target_ref) {
            return SemanticOutcome::Unsupported;
        }
        let s = state.workbook.active_sheet();
        let addr = CellAddr {
            col: s.cursor_col,
            row: s.cursor_row,
        }
        .format_a1();
        let cell = s.cell(s.cursor_col, s.cursor_row);
        let disp = s.display_text(s.cursor_col, s.cursor_row);
        let msg = if cell.is_formula() {
            format!("{addr} = {disp} ({})", cell.raw)
        } else if disp.is_empty() {
            format!("{addr} = (empty)")
        } else {
            format!("{addr} = {disp}")
        };
        state.set_status(StatusTone::Info, msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cell.clear") || verb_eq(verb, "clear") {
        let target_ref = parse_kv_arg(args, "ref").unwrap_or(args.trim());
        let (col, row) = if target_ref.is_empty() {
            let s = state.workbook.active_sheet();
            (s.cursor_col, s.cursor_row)
        } else {
            match parse_cell_ref(target_ref, COLS, ROWS) {
                Some((c, r, _, _)) => (c, r),
                None => return SemanticOutcome::Unsupported,
            }
        };
        state.clear_cell_direct(col, row);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "goto") || verb_eq(verb, "select") {
        let target = parse_kv_arg(args, "ref").unwrap_or(args.trim());
        return if state.select_cell_by_ref(target) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "move") {
        let a = args.trim();
        let (dc, dr) = if verb_eq(a, "left") {
            (-1isize, 0isize)
        } else if verb_eq(a, "right") {
            (1, 0)
        } else if verb_eq(a, "up") {
            (0, -1)
        } else if verb_eq(a, "down") {
            (0, 1)
        } else {
            let dc_arg = parse_kv_arg(a, "dc");
            let dr_arg = parse_kv_arg(a, "dr");
            if dc_arg.is_none() && dr_arg.is_none() {
                return SemanticOutcome::Unsupported;
            }
            let dc = match dc_arg {
                Some(v) => match v.parse::<isize>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            let dr = match dr_arg {
                Some(v) => match v.parse::<isize>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            (dc, dr)
        };
        state.commit_formula_edit();
        state
            .workbook
            .active_sheet_mut()
            .move_cursor(dc, dr, VISIBLE_COLS, VISIBLE_ROWS);
        state.sync_formula_from_cursor();
        state.focus = FocusTarget::Grid;
        let s = state.workbook.active_sheet();
        let addr = CellAddr {
            col: s.cursor_col,
            row: s.cursor_row,
        }
        .format_a1();
        state.set_status(StatusTone::Info, format!("Moved to {addr}."));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "formula") || verb_eq(verb, "fx") {
        let a = unquote_if_wrapped(args);
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if a.starts_with('=') {
            let (col, row) = {
                let s = state.workbook.active_sheet();
                (s.cursor_col, s.cursor_row)
            };
            state.set_cell_raw_direct(col, row, a);
            return SemanticOutcome::Ok;
        }
        let qf = if verb_eq(a, "sum") {
            QuickFormula::Sum
        } else if verb_eq(a, "avg") || verb_eq(a, "average") {
            QuickFormula::Avg
        } else if verb_eq(a, "min") {
            QuickFormula::Min
        } else if verb_eq(a, "max") {
            QuickFormula::Max
        } else if verb_eq(a, "count") || verb_eq(a, "cnt") {
            QuickFormula::Count
        } else if verb_eq(a, "if") {
            QuickFormula::If
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.apply_quick_formula(qf);
        state.commit_formula_edit();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "format") || verb_eq(verb, "fmt") {
        let Some(fmt) = parse_format_spec(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_format_cursor(fmt);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bold") {
        let a = args.trim();
        let cur = {
            let s = state.workbook.active_sheet();
            s.cell(s.cursor_col, s.cursor_row).bold
        };
        let want = if a.is_empty() || verb_eq(a, "toggle") {
            !cur
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            true
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if want != cur {
            state.toggle_bold_cursor();
        } else {
            let s = state.workbook.active_sheet();
            let addr = CellAddr {
                col: s.cursor_col,
                row: s.cursor_row,
            }
            .format_a1();
            state.set_status(
                StatusTone::Info,
                format!("Bold {} on {addr}.", if want { "on" } else { "off" }),
            );
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sort") {
        if let Some(col_str) = parse_kv_arg(args, "col") {
            let Some(col) = parse_col_spec(col_str) else {
                return SemanticOutcome::Unsupported;
            };
            state.workbook.active_sheet_mut().cursor_col = col;
        }
        let dir_str = parse_kv_arg(args, "dir").unwrap_or_else(|| {
            args.split_whitespace()
                .find(|t| !t.contains('='))
                .unwrap_or("asc")
        });
        let asc = if verb_eq(dir_str, "asc") || verb_eq(dir_str, "az") || verb_eq(dir_str, "a-z") {
            true
        } else if verb_eq(dir_str, "desc") || verb_eq(dir_str, "za") || verb_eq(dir_str, "z-a") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.sort_cursor_column(asc);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() || verb_eq(q, "clear") || verb_eq(q, "off") {
            state.clear_filter();
        } else {
            state.set_filter_query(q);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "row.add") || verb_eq(verb, "add_row") {
        state.insert_data_row();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        state.undo_last_edit();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sheet.select") || verb_eq(verb, "sheet") {
        let a = unquote_if_wrapped(args);
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(idx) = a.parse::<usize>() {
            return if state.select_sheet_tab(idx) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        if verb_eq(a, "next") {
            let _ = state.step_sheet_tab(1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            let _ = state.step_sheet_tab(-1);
            return SemanticOutcome::Ok;
        }
        if let Some(pos) = state
            .workbook
            .sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(a) || s.slug.eq_ignore_ascii_case(a))
        {
            state.select_sheet_tab(pos);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "sheet.add") {
        if !state.add_blank_sheet() {
            return SemanticOutcome::Unsupported;
        }
        if let Some(name) = parse_kv_arg(args, "name") {
            let clean = crate::state::truncate_utf8_clean(name, 20);
            if !clean.is_empty() {
                let s = state.workbook.active_sheet_mut();
                s.name = clean.clone();
                s.slug = crate::csv_io::slugify_name(&clean);
                state.set_status(StatusTone::Ok, format!("Created sheet '{clean}'."));
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        return handle_grid_scroll(state, args);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "inspector") {
            state.handle_hit(Hit::SideTabInspector);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "files") {
            state.handle_hit(Hit::SideTabFiles);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "save") {
        state.handle_hit(Hit::BtnSave);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.csv") || verb_eq(verb, "csv") {
        state.handle_hit(Hit::BtnCsv);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.tsv") || verb_eq(verb, "tsv") {
        state.handle_hit(Hit::BtnTsv);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "file.open") {
        let a = unquote_if_wrapped(args);
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let idx = if let Ok(i) = a.parse::<usize>() {
            (i < state.files.len()).then_some(i)
        } else {
            state
                .files
                .iter()
                .position(|f| f.name.eq_ignore_ascii_case(a))
        };
        let Some(i) = idx else {
            return SemanticOutcome::Unsupported;
        };
        state.handle_hit(Hit::FileRow(i));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "file.refresh") {
        state.handle_hit(Hit::BtnFileRefresh);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset") {
        state.handle_hit(Hit::BtnFileReset);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.set_status(
            StatusTone::Info,
            "Cmds: cell.set/get/clear goto move formula format bold sort filter row.add undo sheet.* scroll save export.csv/tsv",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        state.set_status(
            StatusTone::Info,
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let s = state.workbook.active_sheet();
        let addr = CellAddr {
            col: s.cursor_col,
            row: s.cursor_row,
        }
        .format_a1();
        let disp = s.display_text(s.cursor_col, s.cursor_row);
        state.set_status(
            StatusTone::Info,
            format!(
                "{} ({}/{}) | {addr}={} | {} rows | filter='{}'",
                s.name,
                state.workbook.active + 1,
                state.workbook.sheets.len(),
                if disp.is_empty() { "empty" } else { disp.as_str() },
                s.populated_row_count(),
                s.filter_query
            ),
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch a direct zero-coordinate OS-native `OP_SEMANTIC_ACT` against `SheetState`.
pub fn handle_semantic_act(
    state: &mut SheetState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_SIDE_TAB_INSPECTOR => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.handle_hit(Hit::SideTabInspector);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                state.handle_hit(Hit::BtnFiles);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_SIDE_TAB_FILES => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.handle_hit(Hit::SideTabFiles);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                state.handle_hit(Hit::BtnFiles);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NODE_SHEET_TAB_BASE..NODE_SHEET_TAB_BASE + MAX_SHEETS as u32).contains(&id) => {
            let idx = (id - NODE_SHEET_TAB_BASE) as usize;
            if idx >= state.workbook.sheets.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.select_sheet_tab(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_SHEET_ADD => {
            if state.workbook.sheets.len() >= MAX_SHEETS {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.add_blank_sheet();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_HSCROLL_LEFT => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::HScrollLeft);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_col_scroll(state, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_HSCROLL_RIGHT => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::HScrollRight);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_col_scroll(state, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_VSCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_row_scroll(state, arg)
            }
            SemanticAction::Focus => {
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_HSCROLL_BAR => match action {
            SemanticAction::Adjust(arg)
            | SemanticAction::SetValue(arg)
            | SemanticAction::Scroll(arg) => handle_col_scroll(state, arg),
            SemanticAction::Focus => {
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_SAVE => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::BtnSave);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_CSV => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::BtnCsv);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_TSV => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::BtnTsv);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_FILES => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.handle_hit(Hit::BtnFiles);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_SORT_ASC => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::BtnSortAsc);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_SORT_DESC => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::BtnSortDesc);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_FMT_AUTO
        | NODE_BTN_FMT_CURRENCY
        | NODE_BTN_FMT_PERCENT
        | NODE_BTN_FMT_FIXED2 => {
            let fmt = match node_id {
                NODE_BTN_FMT_AUTO => NumberFormat::Auto,
                NODE_BTN_FMT_CURRENCY => NumberFormat::Currency,
                NODE_BTN_FMT_PERCENT => NumberFormat::Percent,
                _ => NumberFormat::Fixed2,
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.set_format_cursor(fmt);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_BOLD => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_bold_cursor();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_ADD_ROW => match action {
            SemanticAction::Invoke => {
                state.insert_data_row();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_UNDO => match action {
            SemanticAction::Invoke => {
                state.undo_last_edit();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_FILTER_CLEAR => {
            if state.workbook.active_sheet().filter_query.is_empty() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.clear_filter();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_FX => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::BtnFx);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_FORMULA_APPLY => {
            if state.focus != FocusTarget::FormulaBar {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.commit_formula_edit();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_FORMULA_CANCEL => {
            if state.focus != FocusTarget::FormulaBar {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.cancel_formula_edit();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NODE_QF_BASE..NODE_QF_BASE + QuickFormula::ALL.len() as u32).contains(&id) => {
            if state.side_tab != SideTab::Inspector {
                return SemanticOutcome::NotFound;
            }
            let idx = (id - NODE_QF_BASE) as usize;
            match action {
                SemanticAction::Invoke => {
                    state.apply_quick_formula(QuickFormula::ALL[idx]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_FILE_REFRESH => {
            if state.side_tab != SideTab::Files {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.handle_hit(Hit::BtnFileRefresh);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_FILE_NEW => {
            if state.side_tab != SideTab::Files {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.add_blank_sheet();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_FILE_RESET => {
            if state.side_tab != SideTab::Files {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.handle_hit(Hit::BtnFileReset);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_INPUT_FILTER => match action {
            SemanticAction::SetValue(q) => {
                state.set_filter_query(q);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.handle_hit(Hit::FilterInput);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_INPUT_FORMULA => match action {
            SemanticAction::SetValue(text) => {
                let (col, row) = {
                    let s = state.workbook.active_sheet();
                    (s.cursor_col, s.cursor_row)
                };
                state.set_cell_raw_direct(col, row, text);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.begin_formula_edit(None);
                let s = state.workbook.active_sheet();
                let addr = CellAddr {
                    col: s.cursor_col,
                    row: s.cursor_row,
                }
                .format_a1();
                state.set_status(StatusTone::Info, format!("Editing {addr} in Formula Bar."));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_INPUT_NAME_BOX => match action {
            SemanticAction::SetValue(ref_str) => {
                if state.select_cell_by_ref(ref_str) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.commit_formula_edit();
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NODE_COL_HDR_BASE..NODE_COL_HDR_BASE + VISIBLE_COLS as u32).contains(&id) => {
            let vc = (id - NODE_COL_HDR_BASE) as usize;
            match action {
                SemanticAction::Select => {
                    state.commit_formula_edit();
                    let col = (state.workbook.active_sheet().scroll_col + vc).min(COLS - 1);
                    state.workbook.active_sheet_mut().cursor_col = col;
                    state.sync_formula_from_cursor();
                    state.focus = FocusTarget::Grid;
                    state.set_status(
                        StatusTone::Info,
                        format!("Selected Column {}.", col_to_letters(col)),
                    );
                    SemanticOutcome::Ok
                }
                SemanticAction::Invoke => {
                    state.handle_hit(Hit::ColHeader(vc));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NODE_ROW_BASE..NODE_ROW_BASE + VISIBLE_ROWS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_row_scroll(state, arg);
            }
            let vr = (id - NODE_ROW_BASE) as usize;
            let vis_idx = state.workbook.active_sheet().scroll_row + vr;
            if vis_idx >= state.workbook.active_sheet().visible_rows.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.handle_hit(Hit::RowHeader(vr));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NODE_ACTIVE_CELL_BASE..NODE_ACTIVE_CELL_BASE + VISIBLE_COLS as u32).contains(&id) => {
            let vc = (id - NODE_ACTIVE_CELL_BASE) as usize;
            let (visible, col, row) = {
                let s = state.workbook.active_sheet();
                let vis = s
                    .visible_rows
                    .iter()
                    .position(|&r| r == s.cursor_row)
                    .map(|p| p >= s.scroll_row && p < s.scroll_row + VISIBLE_ROWS)
                    .unwrap_or(false);
                (vis, (s.scroll_col + vc).min(COLS - 1), s.cursor_row)
            };
            if !visible {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    state.commit_formula_edit();
                    state.workbook.active_sheet_mut().cursor_col = col;
                    state.sync_formula_from_cursor();
                    state.focus = FocusTarget::Grid;
                    let addr = CellAddr { col, row }.format_a1();
                    let disp = state.workbook.active_sheet().display_text(col, row);
                    state.set_status(
                        StatusTone::Info,
                        if disp.is_empty() {
                            format!("Selected {addr} (empty).")
                        } else {
                            format!("Selected {addr} = {disp}.")
                        },
                    );
                    SemanticOutcome::Ok
                }
                SemanticAction::Invoke => {
                    state.commit_formula_edit();
                    state.workbook.active_sheet_mut().cursor_col = col;
                    state.begin_formula_edit(None);
                    let addr = CellAddr { col, row }.format_a1();
                    state.set_status(StatusTone::Info, format!("Editing {addr} in Formula Bar."));
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(text) => {
                    state.set_cell_raw_direct(col, row, text);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_FILES_LIST => {
            if state.side_tab != SideTab::Files {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NODE_FILE_ROW_BASE..NODE_FILE_ROW_BASE + VISIBLE_FILES as u32).contains(&id) => {
            if state.side_tab != SideTab::Files {
                return SemanticOutcome::NotFound;
            }
            let i = (id - NODE_FILE_ROW_BASE) as usize;
            if i >= state.files.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.handle_hit(Hit::FileRow(i));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_OUT_GRID_SUMMARY => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.commit_formula_edit();
                state.focus = FocusTarget::Grid;
                state.set_status(StatusTone::Info, "Focus: Sheet Grid.");
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_grid_scroll(state, arg),
            SemanticAction::Command(cmd) => execute_command(state, cmd),
            SemanticAction::SetValue(text) => {
                let (col, row) = {
                    let s = state.workbook.active_sheet();
                    (s.cursor_col, s.cursor_row)
                };
                state.set_cell_raw_direct(col, row, text);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_OUT_CELL_CARD
        | NODE_OUT_FORMULA_PREVIEW
        | NODE_OUT_COL_STATS
        | NODE_OUT_STATUS
        | NODE_OUT_SHEET_SUMMARY
        | NODE_OUT_FILES_DIR => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

fn short_prefix(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    out
}

fn format_visible_row_summary(sheet: &crate::engine::Sheet, row: usize, skip_first: bool) -> String {
    let start_vc = if skip_first { 1 } else { 0 };
    let mut vals: Vec<String> = Vec::with_capacity(VISIBLE_COLS);
    for vc in start_vc..VISIBLE_COLS {
        let col = (sheet.scroll_col + vc).min(COLS - 1);
        vals.push(sheet.display_text(col, row));
    }
    while vals.last().map(|s| s.is_empty()).unwrap_or(false) {
        vals.pop();
    }
    if vals.is_empty() {
        if skip_first {
            String::new()
        } else {
            String::from("(empty)")
        }
    } else {
        let mut out = String::new();
        for (idx, v) in vals.iter().enumerate() {
            if idx > 0 {
                out.push_str(" | ");
            }
            if v.is_empty() {
                out.push('-');
            } else {
                out.push_str(v);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{WIN_H, WIN_W};
    use crate::state::AppEffect;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SCHEMA_JSON_MAX,
        ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    };

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive semantic label '{}' on node {}",
                    n.label,
                    n.id
                );
                labels.push(n.label.as_str());
            }
        }
    }

    fn validate_json(s: &str) -> Result<(), String> {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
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
            fn val(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str_lit(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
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
            fn obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.str_lit()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.val()?;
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
            fn arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.val()?;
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
            fn str_lit(&mut self) -> Result<(), String> {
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
                                    self.i += 5;
                                }
                                other => return Err(format!("bad escape {:?}", other)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("control byte {}", c)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn num(&mut self) -> Result<(), String> {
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
        let mut p = P {
            b: s.as_bytes(),
            i: 0,
        };
        p.val()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_v3_across_default_editing_filtered_files_and_max_sheets() {
        let mut state = SheetState::starter_for_test();

        // 1. Default state (Inspector + Q4 Budget + D10 selected)
        let t_default = build_semantic_tree(&state);
        t_default.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_default);
        assert_eq!(t_default.find(NID_APP_CTL).unwrap().label, "SheetLite Control");
        assert_eq!(t_default.find(NODE_INPUT_NAME_BOX).unwrap().value, "D10");
        assert_eq!(
            t_default.find(NODE_OUT_FORMULA_PREVIEW).unwrap().value,
            "$64,280.00"
        );
        assert!(t_default
            .find(NODE_OUT_COL_STATS)
            .unwrap()
            .value
            .contains("SUM $64,280"));
        assert_ne!(
            t_default.find(NODE_BTN_BOLD).unwrap().states & ST_CHECKED,
            0
        );
        assert_ne!(
            t_default.find(NODE_SHEET_TAB_BASE).unwrap().states & ST_SELECTED,
            0
        );
        assert_eq!(
            t_default.find(NODE_ROW_BASE).unwrap().parent_id,
            NODE_OUT_GRID_SUMMARY
        );
        assert_eq!(
            t_default.find(NODE_ACTIVE_CELL_BASE).unwrap().parent_id,
            NODE_OUT_GRID_SUMMARY
        );

        // 2. FormulaBar editing state
        state.begin_formula_edit(None);
        let t_edit = build_semantic_tree(&state);
        t_edit.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_edit);
        assert!(t_edit.find(NODE_BTN_FORMULA_APPLY).is_some());
        assert!(t_edit.find(NODE_BTN_FORMULA_CANCEL).is_some());
        assert!(t_edit.find(NODE_OUT_FORMULA_PREVIEW).is_none());
        assert_ne!(
            t_edit.find(NODE_INPUT_FORMULA).unwrap().states & ST_FOCUSED,
            0
        );
        state.cancel_formula_edit();

        // 3. Active row filter state
        state.set_filter_query("Infra");
        let t_filtered = build_semantic_tree(&state);
        t_filtered.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_filtered);
        assert!(t_filtered.find(NODE_BTN_FILTER_CLEAR).is_some());
        assert_eq!(t_filtered.find(NODE_INPUT_FILTER).unwrap().value, "Infra");
        assert!(t_filtered
            .find(NODE_OUT_GRID_SUMMARY)
            .unwrap()
            .value
            .contains("Filter 'Infra'"));

        // 4. Files drawer + Max sheets (6) + Filter active + Editing (worst-case node budget!)
        state.side_tab = SideTab::Files;
        while state.workbook.sheets.len() < MAX_SHEETS {
            assert!(state.add_blank_sheet());
        }
        state.set_filter_query("Item");
        state.begin_formula_edit(None);
        let t_max = build_semantic_tree(&state);
        t_max.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_max);
        assert!(t_max.find(NODE_SHEET_ADD).is_none());
        assert!(t_max.find(NODE_BTN_FILE_REFRESH).is_some());
        assert_eq!(
            t_max.find(NODE_FILE_ROW_BASE).unwrap().parent_id,
            NODE_FILES_LIST
        );
        assert!(t_max.len() <= app_semantic::MAX_NODES);
    }

    #[test]
    fn semantic_act_handles_all_8_variants_including_scroll_adjust_and_commands() {
        let mut state = SheetState::starter_for_test();

        // Select: switch to Sales Q4 tab
        assert_eq!(
            handle_semantic_act(&mut state, NODE_SHEET_TAB_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active, 1);
        assert_eq!(state.workbook.active_sheet().name, "Sales Q4");

        // Switch back to Q4 Budget via Invoke
        assert_eq!(
            handle_semantic_act(&mut state, NODE_SHEET_TAB_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active, 0);

        // Toggle: toggle Bold checkbox on D10 (initially true -> false)
        assert!(state.workbook.active_sheet().cell(3, 9).bold);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_BOLD, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!state.workbook.active_sheet().cell(3, 9).bold);

        // SetValue on Cell Reference jumps to C2
        assert_eq!(
            handle_semantic_act(&mut state, NODE_INPUT_NAME_BOX, SemanticAction::SetValue("C2")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().cursor_col, 2);
        assert_eq!(state.workbook.active_sheet().cursor_row, 1);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NODE_INPUT_NAME_BOX,
                SemanticAction::SetValue("NOT_A_REF")
            ),
            SemanticOutcome::Unsupported
        );

        // SetValue on Formula Bar updates C2 and live-recalculates Total C10!
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NODE_INPUT_FORMULA,
                SemanticAction::SetValue("20000")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(2, 9), "$68,700.00");

        // Invoke Undo restores original C10 total!
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(2, 9), "$63,200.00");

        // Scroll on Grid Document & VScroll & HScroll slider
        assert_eq!(
            handle_semantic_act(&mut state, NODE_OUT_GRID_SUMMARY, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 3);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_VSCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 0);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_VSCROLL, SemanticAction::Adjust("+5")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 5);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_VSCROLL, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 0);

        // Adjust & SetValue on Column Scroll slider
        assert_eq!(
            handle_semantic_act(&mut state, NODE_HSCROLL_BAR, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_col, 2);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_HSCROLL_BAR, SemanticAction::SetValue("=0")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_col, 0);

        // SetValue on Filter Rows + Invoke Clear Filter
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NODE_INPUT_FILTER,
                SemanticAction::SetValue("Infra")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().visible_rows, alloc::vec![0, 1, 2]);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_FILTER_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(state.workbook.active_sheet().filter_query.is_empty());
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_FILTER_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Focus on Formula Bar + Cancel + Focus on Grid Summary
        assert_eq!(
            handle_semantic_act(&mut state, NODE_INPUT_FORMULA, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focus, FocusTarget::FormulaBar);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_FORMULA_CANCEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focus, FocusTarget::Grid);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_OUT_GRID_SUMMARY, SemanticAction::Focus),
            SemanticOutcome::Ok
        );

        // Files tab + FileRow effect
        assert_eq!(
            handle_semantic_act(&mut state, NODE_SIDE_TAB_FILES, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.side_tab, SideTab::Files);
        assert_eq!(state.take_effect(), Some(AppEffect::RefreshFiles));
        assert_eq!(
            handle_semantic_act(&mut state, NODE_FILE_ROW_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::OpenFile(0)));

        // Unknown node ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut state, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn app_ctl_commands_and_set_value_fallback_exercise_every_feature() {
        let mut state = SheetState::starter_for_test();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::SetValue("cell.set ref=C2 val=20000")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(2, 9), "$68,700.00");

        // cell.get, undo, cell.clear, goto, move
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("cell.get ref=C10")),
            SemanticOutcome::Ok
        );
        assert!(state.status_msg.contains("$68,700.00"));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(2, 9), "$63,200.00");

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("goto B2")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().cursor_col, 1);
        assert_eq!(state.workbook.active_sheet().cursor_row, 1);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("move dc=1 dr=1")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().cursor_col, 2);
        assert_eq!(state.workbook.active_sheet().cursor_row, 2);

        // formula, format, bold, sort, filter, row.add
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("cell.set G2 \"=SUM(C2:C9)\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(6, 1), "63,200");
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("format currency")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(6, 1), "$63,200.00");
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("bold on")),
            SemanticOutcome::Ok
        );
        assert!(state.workbook.active_sheet().cell(6, 1).bold);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("cell.clear ref=G2")),
            SemanticOutcome::Ok
        );
        assert!(state.workbook.active_sheet().cell(6, 1).raw.is_empty());

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("sort col=D asc")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(0, 1), "Design Tools");

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("filter Infra")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().visible_rows.len(), 3);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("filter clear")),
            SemanticOutcome::Ok
        );
        assert!(state.workbook.active_sheet().filter_query.is_empty());

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("row.add")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("formula sum")),
            SemanticOutcome::Ok
        );
        assert!(state.workbook.active_sheet().cell(0, 9).is_formula());

        // sheet.select, sheet.add, scroll, tab, save, export.csv/tsv, file.*, reset
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("sheet.select \"Sales Q4\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active, 1);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("sheet.add name=Forecast")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().name, "Forecast");

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("scroll row=4 col=2")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 4);
        assert_eq!(state.workbook.active_sheet().scroll_col, 2);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("tab files")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.side_tab, SideTab::Files);
        assert_eq!(state.take_effect(), Some(AppEffect::RefreshFiles));

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("file.open 0")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::OpenFile(0)));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("file.refresh")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::RefreshFiles));

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("save")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::SaveWorkbook));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("export.csv")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::ExportCsv));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("export.tsv")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::ExportTsv));

        // help, schema, status, reset
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(state.status_msg.contains("cell.set"));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(state.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(state.status_msg.contains("Forecast"));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::ResetStarter));

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown", "goto Z999", "format bogus", "sort dir=sideways", "tab bogus"] {
            assert_eq!(
                handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut state = SheetState::starter_for_test();
        state.record_startup(100, "sheets=3");
        let tree = build_semantic_tree(&state);
        let mut log = core::mem::replace(&mut state.sem_log, SemanticLogger::new("sheetlite"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("cell.set ref=C2 val=15500")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut state, nid, act),
        );
        let domain = core::mem::replace(&mut state.sem_log, log);
        merge_semantic_log(&mut state.sem_log, &domain);

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(state.sem_log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(state.sem_log.last().unwrap().target, "SheetLite Control");
        assert_eq!(state.workbook.active_sheet().display_text(2, 1), "$15,500.00");

        assert_logger_bounded_and_redacted(&mut state.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let state = SheetState::starter_for_test();
        let json = schema_json(&state);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"sheetlite\""));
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
            "checked-in semantic.schema.json must match schema_json(&starter_for_test())"
        );
    }

    #[test]
    fn semantic_act_active_cells_rows_columns_quick_formulas_and_formatting() {
        let mut state = SheetState::starter_for_test();

        // Select Row 2 (index 1 -> vr=1 on default scroll_row=0)
        assert_eq!(
            handle_semantic_act(&mut state, NODE_ROW_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().cursor_row, 1);

        // SetValue directly on Active Row Cell C2 (vc=2)
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NODE_ACTIVE_CELL_BASE + 2,
                SemanticAction::SetValue("15000")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().display_text(2, 1), "$15,000.00");
        assert_eq!(state.workbook.active_sheet().display_text(2, 9), "$63,700.00");

        // Change format to Percent and back to Currency
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_FMT_PERCENT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.workbook.active_sheet().cell(2, 1).fmt,
            NumberFormat::Percent
        );
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_FMT_CURRENCY, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.workbook.active_sheet().cell(2, 1).fmt,
            NumberFormat::Currency
        );

        // Scroll columns right then left
        assert_eq!(
            handle_semantic_act(&mut state, NODE_HSCROLL_RIGHT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_col, 1);
        let t_scrolled = build_semantic_tree(&state);
        t_scrolled.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_scrolled);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_HSCROLL_LEFT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_col, 0);

        // Insert a new row, then apply Quick Formula SUM in column C and verify tree
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_ADD_ROW, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().cursor_row, 9);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_COL_HDR_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NODE_QF_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focus, FocusTarget::FormulaBar);
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_FORMULA_APPLY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focus, FocusTarget::Grid);
        assert_eq!(state.workbook.active_sheet().display_text(2, 9), "$63,700.00");

        // Focus pane cycle and sheet step helpers
        state.cycle_focus_pane(false);
        assert_eq!(state.focus, FocusTarget::FormulaBar);
        state.cycle_focus_pane(false);
        assert_eq!(state.focus, FocusTarget::FilterBox);
        state.cycle_focus_pane(false);
        assert_eq!(state.focus, FocusTarget::Grid);
        assert!(state.step_sheet_tab(1));
        assert_eq!(state.workbook.active, 1);
        assert!(state.step_sheet_tab(-1));
        assert_eq!(state.workbook.active, 0);
    }
}
