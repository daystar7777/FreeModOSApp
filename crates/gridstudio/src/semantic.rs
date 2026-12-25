//! Full OS-Native Semantic UI tree (`<= 96` nodes) and `OP_SEMANTIC_ACT` dispatcher.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::{
    engine::ChartType,
    formula::CellAddr,
    layout::{
        FocusTarget, Hit, SideTab, MAX_VISIBLE_FILES, MAX_VISIBLE_SHEETS, VISIBLE_ROWS,
    },
    state::{AppEffect, GridState, StatusTone},
};

// Deterministic Semantic Node IDs
pub const NID_BTN_NEW: u32 = 10;
pub const NID_BTN_OPEN: u32 = 11;
pub const NID_BTN_SAVE_XLSX: u32 = 12;
pub const NID_BTN_EXPORT_CSV: u32 = 13;
pub const NID_BTN_EXPORT_PDF: u32 = 14;
pub const NID_BTN_AUTOSUM: u32 = 15;
pub const NID_BTN_BOLD: u32 = 16;
pub const NID_BTN_FORMAT: u32 = 17;
pub const NID_BTN_ALIGN: u32 = 18;
pub const NID_BTN_SORT_ASC: u32 = 19;
pub const NID_BTN_SORT_DESC: u32 = 20;
pub const NID_BTN_ADD_ROW: u32 = 21;
pub const NID_BTN_ADD_COL: u32 = 22;
pub const NID_BTN_CHART_MODE: u32 = 23;
pub const NID_BTN_UNDO: u32 = 24;
pub const NID_BTN_REDO: u32 = 25;

pub const NID_FORMULA_INPUT: u32 = 30;
pub const NID_FILTER_INPUT: u32 = 31;
pub const NID_PATH_INPUT: u32 = 32;
pub const NID_CELL_BADGE: u32 = 33;

pub const NID_SHEET_TAB_BASE: u32 = 40; // 40..45
pub const NID_BTN_ADD_SHEET: u32 = 48;
pub const NID_BTN_DEL_SHEET: u32 = 49;

pub const NID_SIDE_TAB_CHART: u32 = 50;
pub const NID_SIDE_TAB_FILES: u32 = 51;
pub const NID_CHART_BAR: u32 = 52;
pub const NID_CHART_LINE: u32 = 53;
pub const NID_CHART_PIE: u32 = 54;
pub const NID_FILE_REFRESH: u32 = 55;
pub const NID_FILE_ROW_BASE: u32 = 56; // 56..63 (up to 8 visible file items)

pub const NID_DOCUMENT: u32 = 70;
pub const NID_STATUS: u32 = 90;

/// Up to 24 interactive visible grid cell items (4 cols x 6 rows around cursor/top-left).
pub const NID_GRID_CELL_BASE: u32 = 100; // 100..123
const SEM_CELL_COLS: usize = 4;
const SEM_CELL_ROWS: usize = 6;

fn sem_cell_origin(state: &GridState) -> (usize, usize) {
    let s = state.workbook.active_sheet();
    let max_vc = state.layout.visible_cols.saturating_sub(SEM_CELL_COLS);
    let max_vr = VISIBLE_ROWS.saturating_sub(SEM_CELL_ROWS);
    let rel_c = s.cursor_col.saturating_sub(s.scroll_col);
    let rel_r = s.cursor_row.saturating_sub(s.scroll_row);
    let vc0 = rel_c.saturating_sub(1).min(max_vc);
    let vr0 = rel_r.saturating_sub(1).min(max_vr);
    (vc0, vr0)
}

pub fn build_semantic_tree(state: &GridState) -> SemanticTree {
    let mut t = SemanticTree::new();
    let lay = &state.layout;
    let sheet = state.workbook.active_sheet();
    let cur = sheet.cell_or_default(sheet.cursor_col, sheet.cursor_row);
    let addr = CellAddr {
        col: sheet.cursor_col,
        row: sheet.cursor_row,
    }
    .format_a1();

    // 1. Toolbar buttons (16 nodes)
    t.button(NID_BTN_NEW, lay.btn_new, "New Workbook", true, false);
    t.button(
        NID_BTN_OPEN,
        lay.btn_open,
        "Open /home",
        true,
        state.side_tab == SideTab::Files && lay.sidebar_open,
    );
    t.button(
        NID_BTN_SAVE_XLSX,
        lay.btn_save,
        "Save XLSX",
        true,
        state.workbook.dirty,
    );
    t.button(NID_BTN_EXPORT_CSV, lay.btn_csv, "Export CSV", true, false);
    t.button(NID_BTN_EXPORT_PDF, lay.btn_pdf, "Export PDF", true, false);
    t.button(NID_BTN_AUTOSUM, lay.btn_autosum, "AutoSum", true, false);
    t.button(NID_BTN_BOLD, lay.btn_bold, "Bold", true, cur.bold);
    t.button(
        NID_BTN_FORMAT,
        lay.btn_fmt,
        &format!("Format {}", cur.fmt.short_label()),
        true,
        false,
    );
    t.button(
        NID_BTN_ALIGN,
        lay.btn_align,
        &format!("Align {}", cur.align.label()),
        true,
        false,
    );
    t.button(
        NID_BTN_SORT_ASC,
        lay.btn_sort_asc,
        "Sort A-Z",
        true,
        sheet.sort_col == Some(sheet.cursor_col) && sheet.sort_asc,
    );
    t.button(
        NID_BTN_SORT_DESC,
        lay.btn_sort_desc,
        "Sort Z-A",
        true,
        sheet.sort_col == Some(sheet.cursor_col) && !sheet.sort_asc,
    );
    t.button(NID_BTN_ADD_ROW, lay.btn_add_row, "Add Row", true, false);
    t.button(NID_BTN_ADD_COL, lay.btn_add_col, "Add Column", true, false);
    t.button(
        NID_BTN_CHART_MODE,
        lay.btn_chart,
        state.chart_mode.toolbar_label(),
        true,
        state.chart_mode != ChartType::Off,
    );
    t.button(
        NID_BTN_UNDO,
        lay.btn_undo,
        "Undo",
        state.workbook.can_undo(),
        false,
    );
    t.button(
        NID_BTN_REDO,
        lay.btn_redo,
        "Redo",
        state.workbook.can_redo(),
        false,
    );

    // 2. Formula Bar, Filter, Filename (4 nodes)
    t.label_val(NID_CELL_BADGE, lay.cell_badge, "Active Cell", &addr);
    t.textbox(
        NID_FORMULA_INPUT,
        lay.formula_input,
        "Formula",
        &state.formula_buf,
        state.focus == FocusTarget::FormulaBar,
    );
    t.textbox(
        NID_FILTER_INPUT,
        lay.filter_input,
        "Filter Search",
        &state.filter_query,
        state.focus == FocusTarget::FilterBar,
    );
    t.textbox(
        NID_PATH_INPUT,
        lay.path_input,
        "Filename",
        &state.path_buf,
        state.focus == FocusTarget::FilePathBar,
    );

    // 3. Active sheet Document summary (1 node)
    let (used_r, used_c) = sheet.used_bounds();
    let doc_val = format!(
        "{addr}={} ({}) | {}x{} used | {}",
        cur.display_text(),
        if cur.raw.is_empty() { "empty" } else { cur.raw.as_str() },
        used_r,
        used_c,
        state.chart_mode.toolbar_label()
    );
    t.document(
        NID_DOCUMENT,
        lay.grid_panel,
        &format!("Sheet: {}", sheet.name),
        &doc_val,
        state.focus == FocusTarget::Grid,
    );

    // 4. Visible grid cells around cursor (up to 24 interactive ListItems)
    let (vc0, vr0) = sem_cell_origin(state);
    for dr in 0..SEM_CELL_ROWS {
        let vr = vr0 + dr;
        if vr >= VISIBLE_ROWS {
            continue;
        }
        let row = sheet.scroll_row + vr;
        if row >= sheet.rows {
            continue;
        }
        for dc in 0..SEM_CELL_COLS {
            let vc = vc0 + dc;
            if vc >= lay.visible_cols {
                continue;
            }
            let col = sheet.scroll_col + vc;
            if col >= sheet.cols {
                continue;
            }
            let nid = NID_GRID_CELL_BASE + (dr * SEM_CELL_COLS + dc) as u32;
            let cell_addr = CellAddr { col, row }.format_a1();
            let disp = sheet.display_at(col, row);
            let selected = col == sheet.cursor_col && row == sheet.cursor_row;
            t.list_item(nid, lay.cell_rect(vc, vr), &format!("Cell {cell_addr}"), &disp, selected);
        }
    }

    // 5. Right Sidebar (Chart or Files)
    if lay.sidebar_open {
        t.tab(
            NID_SIDE_TAB_CHART,
            lay.side_tab_chart,
            "Chart Panel",
            state.side_tab == SideTab::Chart,
            false,
        );
        t.tab(
            NID_SIDE_TAB_FILES,
            lay.side_tab_files,
            "Files Panel",
            state.side_tab == SideTab::Files,
            false,
        );
        match state.side_tab {
            SideTab::Chart => {
                t.button(
                    NID_CHART_BAR,
                    lay.chart_btn_bar,
                    "Bar Chart",
                    true,
                    state.chart_mode == ChartType::Bar,
                );
                t.button(
                    NID_CHART_LINE,
                    lay.chart_btn_line,
                    "Line Chart",
                    true,
                    state.chart_mode == ChartType::Line,
                );
                t.button(
                    NID_CHART_PIE,
                    lay.chart_btn_pie,
                    "Pie Chart",
                    true,
                    state.chart_mode == ChartType::Pie,
                );
            }
            SideTab::Files => {
                t.button(NID_FILE_REFRESH, lay.file_refresh_btn, "Refresh Files", true, false);
                for (i, f) in state
                    .files
                    .iter()
                    .take(MAX_VISIBLE_FILES.min(8))
                    .enumerate()
                {
                    t.list_item(
                        NID_FILE_ROW_BASE + i as u32,
                        lay.file_rows[i],
                        &f.name,
                        &format!("{} B", f.size),
                        state.path_buf == f.path,
                    );
                }
            }
        }
    }

    // 6. Bottom Sheet Tabs
    for (i, sh) in state
        .workbook
        .sheets
        .iter()
        .take(MAX_VISIBLE_SHEETS)
        .enumerate()
    {
        t.tab(
            NID_SHEET_TAB_BASE + i as u32,
            lay.sheet_tabs[i],
            &sh.name,
            i == state.workbook.active_sheet,
            false,
        );
    }
    t.button(NID_BTN_ADD_SHEET, lay.btn_add_sheet, "Add Sheet", true, false);
    t.button(
        NID_BTN_DEL_SHEET,
        lay.btn_del_sheet,
        "Delete Sheet",
        state.workbook.sheets.len() > 1,
        false,
    );

    // 7. Status Bar (1 node)
    let status_val = format!("{} | {}", state.status_summary_right(), state.status_msg);
    t.label_val(NID_STATUS, lay.status_bar, "Status", &status_val);

    t
}

pub fn handle_semantic_act(
    state: &mut GridState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_BTN_NEW => invoke_hit(state, action, Hit::BtnNew),
        NID_BTN_OPEN => invoke_hit(state, action, Hit::BtnOpen),
        NID_BTN_SAVE_XLSX => invoke_hit(state, action, Hit::BtnSaveXlsx),
        NID_BTN_EXPORT_CSV => invoke_hit(state, action, Hit::BtnExportCsv),
        NID_BTN_EXPORT_PDF => invoke_hit(state, action, Hit::BtnExportPdf),
        NID_BTN_AUTOSUM => invoke_hit(state, action, Hit::BtnAutoSum),
        NID_BTN_BOLD => invoke_or_toggle(state, action, Hit::BtnBold),
        NID_BTN_FORMAT => invoke_hit(state, action, Hit::BtnFormat),
        NID_BTN_ALIGN => invoke_hit(state, action, Hit::BtnAlign),
        NID_BTN_SORT_ASC => invoke_hit(state, action, Hit::BtnSortAsc),
        NID_BTN_SORT_DESC => invoke_hit(state, action, Hit::BtnSortDesc),
        NID_BTN_ADD_ROW => invoke_hit(state, action, Hit::BtnAddRow),
        NID_BTN_ADD_COL => invoke_hit(state, action, Hit::BtnAddCol),
        NID_BTN_CHART_MODE => invoke_or_toggle(state, action, Hit::BtnChartMode),
        NID_BTN_UNDO => invoke_hit(state, action, Hit::BtnUndo),
        NID_BTN_REDO => invoke_hit(state, action, Hit::BtnRedo),

        NID_FORMULA_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.begin_formula_edit(None);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let (c, r) = {
                    let s = state.workbook.active_sheet();
                    (s.cursor_col, s.cursor_row)
                };
                state.set_cell_direct(c, r, val);
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusTarget::FilterBar;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.set_filter(String::from(val));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusTarget::FilePathBar;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.path_buf = String::from(val.trim());
                state.path_caret = state.path_buf.len();
                state.set_status(StatusTone::Info, format!("File path set to {}", state.path_buf));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_SIDE_TAB_CHART => select_or_invoke(state, action, Hit::SideTabChart),
        NID_SIDE_TAB_FILES => select_or_invoke(state, action, Hit::SideTabFiles),
        NID_CHART_BAR => select_or_invoke(state, action, Hit::ChartTypeBar),
        NID_CHART_LINE => select_or_invoke(state, action, Hit::ChartTypeLine),
        NID_CHART_PIE => select_or_invoke(state, action, Hit::ChartTypePie),
        NID_FILE_REFRESH => invoke_hit(state, action, Hit::FileRefresh),

        NID_BTN_ADD_SHEET => invoke_hit(state, action, Hit::BtnAddSheet),
        NID_BTN_DEL_SHEET => invoke_hit(state, action, Hit::BtnDelSheet),

        NID_DOCUMENT => match action {
            SemanticAction::Focus | SemanticAction::Select => {
                state.focus = FocusTarget::Grid;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        id if (NID_SHEET_TAB_BASE..NID_SHEET_TAB_BASE + MAX_VISIBLE_SHEETS as u32)
            .contains(&id) =>
        {
            let idx = (id - NID_SHEET_TAB_BASE) as usize;
            if idx >= state.workbook.sheets.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.select_sheet(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(name) => {
                    state.select_sheet(idx);
                    if state.workbook.rename_active_sheet(name) {
                        state.set_status(
                            StatusTone::Ok,
                            format!("Renamed sheet to '{}'.", state.workbook.active_sheet().name),
                        );
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        id if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + 8).contains(&id) => {
            let idx = (id - NID_FILE_ROW_BASE) as usize;
            if idx >= state.files.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let path = state.files[idx].path.clone();
                    state.path_buf = path.clone();
                    state.path_caret = state.path_buf.len();
                    state.queue_effect(AppEffect::OpenPath(path));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        id if (NID_GRID_CELL_BASE..NID_GRID_CELL_BASE + (SEM_CELL_COLS * SEM_CELL_ROWS) as u32)
            .contains(&id) =>
        {
            let offset = (id - NID_GRID_CELL_BASE) as usize;
            let dr = offset / SEM_CELL_COLS;
            let dc = offset % SEM_CELL_COLS;
            let (vc0, vr0) = sem_cell_origin(state);
            let s = state.workbook.active_sheet();
            let col = s.scroll_col + vc0 + dc;
            let row = s.scroll_row + vr0 + dr;
            if col >= s.cols || row >= s.rows {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    let sh = state.workbook.active_sheet_mut();
                    sh.cursor_col = col;
                    sh.cursor_row = row;
                    state.focus = FocusTarget::Grid;
                    state.sync_formula_from_cursor();
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(val) => {
                    state.set_cell_direct(col, row, val);
                    state.focus = FocusTarget::Grid;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        _ => SemanticOutcome::NotFound,
    }
}

fn invoke_hit(state: &mut GridState, action: SemanticAction<'_>, hit: Hit) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Select => {
            state.handle_hit(hit);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

fn invoke_or_toggle(
    state: &mut GridState,
    action: SemanticAction<'_>,
    hit: Hit,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
            state.handle_hit(hit);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

fn select_or_invoke(
    state: &mut GridState,
    action: SemanticAction<'_>,
    hit: Hit,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
            state.handle_hit(hit);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}
