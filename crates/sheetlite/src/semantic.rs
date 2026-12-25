//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for SheetLite.
//! Pure and cross-target: compiles and unit-tests on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use crate::{
    csv_io::format_bytes,
    engine::{NumberFormat, QuickFormula, APPDATA_DIR, COLS, MAX_SHEETS},
    formula::{col_to_letters, CellAddr},
    layout::{FocusTarget, Hit, SideTab, VISIBLE_COLS, VISIBLE_FILES, VISIBLE_ROWS},
    state::{SheetState, StatusTone},
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

// Stable Semantic Node IDs:
// 10..29 : Tabs & Navigation
pub const NODE_SIDE_TAB_INSPECTOR: u32 = 10;
pub const NODE_SIDE_TAB_FILES: u32 = 11;
pub const NODE_SHEET_TAB_BASE: u32 = 12; // 12..=17 (up to MAX_SHEETS = 6)
pub const NODE_SHEET_ADD: u32 = 18;
pub const NODE_HSCROLL_LEFT: u32 = 19;
pub const NODE_HSCROLL_RIGHT: u32 = 20;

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

// 120..139 : Outputs, Computed Readouts, Inspector Panels & Status
pub const NODE_OUT_CELL_CARD: u32 = 120;
pub const NODE_OUT_FORMULA_PREVIEW: u32 = 121;
pub const NODE_OUT_COL_STATS: u32 = 122;
pub const NODE_OUT_GRID_SUMMARY: u32 = 123;
pub const NODE_OUT_STATUS: u32 = 124;
pub const NODE_OUT_SHEET_SUMMARY: u32 = 125;
pub const NODE_OUT_FILES_DIR: u32 = 126;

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

/// Build the complete deterministic OS-native Semantic UI tree for SheetLite.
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

    // ── 1. Tabs & Navigation (10..20) ────────────────────────────────────────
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

    // ── 4. Visible Columns, Rows, Active Row Cells & Files (80..114) ─────────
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
        tree.list_item(
            NODE_ROW_BASE + vr as u32,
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
                tree.list_item(
                    NODE_ACTIVE_CELL_BASE + vc as u32,
                    lay.cell_rect(vc, cursor_vr),
                    &format!("Cell {addr}"),
                    &value,
                    col == sheet.cursor_col,
                );
            }
        }
    }

    if state.side_tab == SideTab::Files {
        for (i, entry) in state.files.iter().take(VISIBLE_FILES).enumerate() {
            let label = format!("File {}: {}", i + 1, entry.name);
            let value = format!("{} | {}", format_bytes(entry.size as usize), entry.path);
            tree.list_item(
                NODE_FILE_ROW_BASE + i as u32,
                lay.file_rows[i],
                &label,
                &value,
                false,
            );
        }
    }

    // ── 5. Outputs, Computed Readouts & Status (120..126) ────────────────────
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

    let first_col = col_to_letters(sheet.scroll_col);
    let last_col = col_to_letters((sheet.scroll_col + VISIBLE_COLS - 1).min(COLS - 1));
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
    tree.document(
        NODE_OUT_GRID_SUMMARY,
        lay.grid_cells_area,
        "Active Sheet Grid",
        &grid_val,
        state.focus == FocusTarget::Grid,
    );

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

/// Dispatch a direct zero-coordinate OS-native `OP_SEMANTIC_ACT` against `SheetState`.
pub fn handle_semantic_act(
    state: &mut SheetState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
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
            _ => SemanticOutcome::Unsupported,
        },
        NODE_HSCROLL_RIGHT => match action {
            SemanticAction::Invoke => {
                state.handle_hit(Hit::HScrollRight);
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
            _ => SemanticOutcome::Unsupported,
        },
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
    use app_semantic::{ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};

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

    #[test]
    fn semantic_tree_valid_across_default_editing_filtered_files_and_max_sheets() {
        let mut state = SheetState::starter_for_test();

        // 1. Default state (Inspector + Q4 Budget + D10 selected)
        let t_default = build_semantic_tree(&state);
        t_default.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_default);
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

        // 2. FormulaBar editing state
        state.begin_formula_edit(None);
        let t_edit = build_semantic_tree(&state);
        t_edit.assert_valid(WIN_W as i32, WIN_H as i32);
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
        t_filtered.assert_valid(WIN_W as i32, WIN_H as i32);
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
        t_max.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_max);
        assert!(t_max.find(NODE_SHEET_ADD).is_none());
        assert!(t_max.find(NODE_BTN_FILE_REFRESH).is_some());
        assert!(t_max.find(NODE_FILE_ROW_BASE).is_some());
        assert!(t_max.len() <= app_semantic::MAX_NODES);
    }

    #[test]
    fn semantic_act_handles_invoke_select_toggle_set_value_focus_and_not_found() {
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
        // Clear Filter is now hidden -> NotFound
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_FILTER_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Focus on Formula Bar, then Quick Formula + Cancel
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

        // Focus on Grid Summary document
        assert_eq!(
            handle_semantic_act(&mut state, NODE_OUT_GRID_SUMMARY, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focus, FocusTarget::Grid);

        // Invoke Sort A-Z + Save Workbook effect
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_SORT_ASC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NODE_BTN_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.take_effect(), Some(AppEffect::SaveWorkbook));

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
        t_scrolled.assert_valid(WIN_W as i32, WIN_H as i32);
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
