//! Cross-target interactive application state & pure command controller for SheetLite.
//! Shared between host unit tests (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use crate::{
    engine::{NumberFormat, QuickFormula, SavedFileEntry, Workbook, COLS, MAX_SHEETS, ROWS},
    formula::{col_to_letters, parse_cell_ref, CellAddr},
    layout::{FocusTarget, Hit, Layout, SideTab, VISIBLE_COLS, VISIBLE_ROWS},
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

pub const FILTER_MAX_BYTES: usize = 48;
pub const FORMULA_MAX_BYTES: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Ok,
    Info,
    Warn,
    Error,
}

/// OS VFS side-effects requested by pure UI / Semantic actions and executed by the platform shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEffect {
    SaveWorkbook,
    ExportCsv,
    ExportTsv,
    RefreshFiles,
    ResetStarter,
    OpenFile(usize),
}

pub struct SheetState {
    pub layout: Layout,
    pub workbook: Workbook,
    pub side_tab: SideTab,
    pub focus: FocusTarget,
    pub formula_buf: String,
    pub formula_caret: usize,
    pub filter_caret: usize,
    pub files: Vec<SavedFileEntry>,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub fx_cycle: usize,
    pub pending_effect: Option<AppEffect>,
    pub sem_log: SemanticLogger,
}

impl SheetState {
    pub fn new(workbook: Workbook, files: Vec<SavedFileEntry>, status_msg: String) -> Self {
        let raw = workbook
            .active_sheet()
            .cell(
                workbook.active_sheet().cursor_col,
                workbook.active_sheet().cursor_row,
            )
            .raw
            .clone();
        let caret = raw.len();
        Self {
            layout: Layout::compute(),
            workbook,
            side_tab: SideTab::Inspector,
            focus: FocusTarget::Grid,
            formula_buf: raw,
            formula_caret: caret,
            filter_caret: 0,
            files,
            status_msg,
            status_tone: StatusTone::Ok,
            fx_cycle: 0,
            pending_effect: None,
            sem_log: SemanticLogger::new("sheetlite"),
        }
    }

    pub fn record_startup(&mut self, ts_ms: u64, detail: &str) {
        self.sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "sheetlite",
            detail,
        );
    }

    #[cfg(not(target_os = "none"))]
    pub fn starter_for_test() -> Self {
        let files = alloc::vec![
            SavedFileEntry {
                name: String::from("gradebook.csv"),
                path: String::from("/home/.appdata/sheetlite/gradebook.csv"),
                size: 812,
            },
            SavedFileEntry {
                name: String::from("q4_budget.csv"),
                path: String::from("/home/.appdata/sheetlite/q4_budget.csv"),
                size: 942,
            },
            SavedFileEntry {
                name: String::from("sales_q4.csv"),
                path: String::from("/home/.appdata/sheetlite/sales_q4.csv"),
                size: 874,
            },
        ];
        Self::new(
            Workbook::starter(),
            files,
            String::from("Ready — 3 starter sheets seeded in /home/.appdata/sheetlite"),
        )
    }

    pub fn window_title(&self) -> String {
        let s = self.workbook.active_sheet();
        if s.dirty {
            format!("SheetLite — {}*", s.name)
        } else {
            format!("SheetLite — {}", s.name)
        }
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn take_effect(&mut self) -> Option<AppEffect> {
        self.pending_effect.take()
    }

    pub fn sync_formula_from_cursor(&mut self) {
        let s = self.workbook.active_sheet();
        self.formula_buf = s.cell(s.cursor_col, s.cursor_row).raw.clone();
        self.formula_caret = self.formula_buf.len();
    }

    pub fn begin_formula_edit(&mut self, replace_with: Option<char>) {
        if let Some(ch) = replace_with {
            self.formula_buf.clear();
            self.formula_buf.push(ch);
            self.formula_caret = self.formula_buf.len();
        } else {
            self.sync_formula_from_cursor();
        }
        self.focus = FocusTarget::FormulaBar;
    }

    pub fn commit_formula_edit(&mut self) -> bool {
        if self.focus != FocusTarget::FormulaBar {
            return false;
        }
        let text = self.formula_buf.clone();
        let (col, row) = {
            let s = self.workbook.active_sheet_mut();
            let (c, r) = (s.cursor_col, s.cursor_row);
            s.set_raw(c, r, text, true);
            (c, r)
        };
        self.focus = FocusTarget::Grid;
        self.sync_formula_from_cursor();
        let addr = CellAddr { col, row }.format_a1();
        let val = self.workbook.active_sheet().display_text(col, row);
        let shown = if val.is_empty() {
            String::from("(empty)")
        } else {
            val
        };
        self.set_status(StatusTone::Ok, format!("Updated {addr} -> {shown}"));
        true
    }

    pub fn cancel_formula_edit(&mut self) {
        self.sync_formula_from_cursor();
        self.focus = FocusTarget::Grid;
        self.set_status(StatusTone::Info, "Edit cancelled.");
    }

    pub fn set_cell_raw_direct(&mut self, col: usize, row: usize, raw: &str) {
        let clipped = truncate_utf8_clean(raw, FORMULA_MAX_BYTES);
        let col = col.min(COLS - 1);
        let row = row.min(ROWS - 1);
        {
            let s = self.workbook.active_sheet_mut();
            s.cursor_col = col;
            s.cursor_row = row;
            s.set_raw(col, row, clipped, true);
            s.ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
        }
        self.focus = FocusTarget::Grid;
        self.sync_formula_from_cursor();
        let addr = CellAddr { col, row }.format_a1();
        let val = self.workbook.active_sheet().display_text(col, row);
        let shown = if val.is_empty() {
            String::from("(empty)")
        } else {
            val
        };
        self.set_status(StatusTone::Ok, format!("Updated {addr} -> {shown}"));
    }

    pub fn select_cell_by_ref(&mut self, ref_str: &str) -> bool {
        let Some((col, row, _, _)) = parse_cell_ref(ref_str.trim(), COLS, ROWS) else {
            return false;
        };
        self.commit_formula_edit();
        {
            let s = self.workbook.active_sheet_mut();
            if !s.visible_rows.contains(&row) && !s.filter_query.is_empty() {
                s.set_filter("");
                self.filter_caret = 0;
            }
            s.cursor_col = col;
            s.cursor_row = row;
            s.ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
        }
        self.focus = FocusTarget::Grid;
        self.sync_formula_from_cursor();
        let addr = CellAddr { col, row }.format_a1();
        let disp = self.workbook.active_sheet().display_text(col, row);
        if disp.is_empty() {
            self.set_status(StatusTone::Info, format!("Selected {addr} (empty)."));
        } else {
            self.set_status(StatusTone::Info, format!("Selected {addr} = {disp}."));
        }
        true
    }

    pub fn apply_quick_formula(&mut self, kind: QuickFormula) {
        self.commit_formula_edit();
        let expr = self.workbook.active_sheet().build_quick_formula(kind);
        self.formula_buf = expr;
        self.formula_caret = self.formula_buf.len();
        self.focus = FocusTarget::FormulaBar;
        self.set_status(
            StatusTone::Info,
            format!("Inserted {} — press Enter or Apply.", kind.label()),
        );
    }

    pub fn set_filter_query(&mut self, query: &str) {
        self.commit_formula_edit();
        let cleaned = truncate_utf8_clean(query, FILTER_MAX_BYTES);
        self.filter_caret = cleaned.len();
        self.workbook.active_sheet_mut().set_filter(cleaned.clone());
        self.sync_formula_from_cursor();
        if cleaned.is_empty() {
            self.focus = FocusTarget::Grid;
            self.set_status(StatusTone::Info, "Cleared row filter.");
        } else {
            let matches = self
                .workbook
                .active_sheet()
                .visible_rows
                .len()
                .saturating_sub(1);
            self.focus = FocusTarget::FilterBox;
            self.set_status(
                StatusTone::Info,
                format!("Filter \"{cleaned}\" — {matches} matching rows."),
            );
        }
    }

    pub fn clear_filter(&mut self) {
        self.workbook.active_sheet_mut().set_filter("");
        self.filter_caret = 0;
        self.focus = FocusTarget::Grid;
        self.sync_formula_from_cursor();
        self.set_status(StatusTone::Info, "Cleared row filter.");
    }

    pub fn select_sheet_tab(&mut self, idx: usize) -> bool {
        if idx >= self.workbook.sheets.len() {
            return false;
        }
        self.commit_formula_edit();
        let switched = self.workbook.select_sheet(idx);
        self.sync_formula_from_cursor();
        self.focus = FocusTarget::Grid;
        let name = self.workbook.active_sheet().name.clone();
        if switched {
            self.set_status(StatusTone::Info, format!("Switched to sheet '{name}'."));
        } else {
            self.set_status(StatusTone::Info, format!("Active sheet '{name}'."));
        }
        true
    }

    pub fn step_sheet_tab(&mut self, delta: isize) -> bool {
        let len = self.workbook.sheets.len();
        if len <= 1 {
            return false;
        }
        let next = ((self.workbook.active as isize + delta).rem_euclid(len as isize)) as usize;
        self.select_sheet_tab(next)
    }

    pub fn add_blank_sheet(&mut self) -> bool {
        self.commit_formula_edit();
        if let Some(idx) = self.workbook.add_blank_sheet() {
            self.sync_formula_from_cursor();
            self.focus = FocusTarget::Grid;
            let name = self.workbook.sheets[idx].name.clone();
            self.set_status(StatusTone::Ok, format!("Created blank sheet '{name}'."));
            true
        } else {
            self.set_status(
                StatusTone::Warn,
                format!("Maximum {MAX_SHEETS} sheets open."),
            );
            false
        }
    }

    pub fn toggle_bold_cursor(&mut self) {
        self.commit_formula_edit();
        let (c, r, bold) = {
            let s = self.workbook.active_sheet_mut();
            let (c, r) = (s.cursor_col, s.cursor_row);
            s.toggle_bold(c, r, true);
            (c, r, s.cell(c, r).bold)
        };
        let addr = CellAddr { col: c, row: r }.format_a1();
        self.set_status(
            StatusTone::Info,
            format!(
                "{} bold on {addr}.",
                if bold { "Enabled" } else { "Disabled" }
            ),
        );
    }

    pub fn set_format_cursor(&mut self, fmt: NumberFormat) {
        self.commit_formula_edit();
        let (c, r) = {
            let s = self.workbook.active_sheet_mut();
            let (c, r) = (s.cursor_col, s.cursor_row);
            s.set_format(c, r, fmt, true);
            (c, r)
        };
        self.set_status(
            StatusTone::Ok,
            format!(
                "Formatted {} as {}.",
                CellAddr { col: c, row: r }.format_a1(),
                fmt.name()
            ),
        );
    }

    pub fn sort_cursor_column(&mut self, ascending: bool) {
        self.commit_formula_edit();
        let col = self.workbook.active_sheet().cursor_col;
        let n = self
            .workbook
            .active_sheet_mut()
            .sort_by_column(col, ascending);
        self.sync_formula_from_cursor();
        self.set_status(
            StatusTone::Info,
            format!(
                "Sorted {n} rows by Col {} {}.",
                col_to_letters(col),
                if ascending { "ascending" } else { "descending" }
            ),
        );
    }

    pub fn insert_data_row(&mut self) {
        self.commit_formula_edit();
        if let Some(r) = self.workbook.active_sheet_mut().insert_data_row() {
            self.filter_caret = 0;
            self.workbook
                .active_sheet_mut()
                .ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
            self.sync_formula_from_cursor();
            self.focus = FocusTarget::Grid;
            self.set_status(StatusTone::Ok, format!("Inserted new row {}.", r + 1));
        } else {
            self.set_status(StatusTone::Warn, "Sheet row limit reached (50 rows).");
        }
    }

    pub fn undo_last_edit(&mut self) {
        self.focus = FocusTarget::Grid;
        if self.workbook.active_sheet_mut().undo() {
            self.sync_formula_from_cursor();
            self.set_status(StatusTone::Info, "Undid last edit.");
        } else {
            self.set_status(StatusTone::Warn, "Nothing to undo.");
        }
    }

    pub fn set_scroll_row(&mut self, next_row: usize) -> usize {
        let s = self.workbook.active_sheet_mut();
        let max_scroll = s.visible_rows.len().saturating_sub(VISIBLE_ROWS);
        s.scroll_row = next_row.min(max_scroll);
        let cur = s.scroll_row;
        self.set_status(
            StatusTone::Info,
            format!("Grid rows scroll {}/{}.", cur, max_scroll),
        );
        cur
    }

    pub fn set_scroll_col(&mut self, next_col: usize) -> usize {
        let s = self.workbook.active_sheet_mut();
        let max_sc = COLS.saturating_sub(VISIBLE_COLS);
        s.scroll_col = next_col.min(max_sc);
        let cur = s.scroll_col;
        let first = col_to_letters(cur);
        let last = col_to_letters((cur + VISIBLE_COLS - 1).min(COLS - 1));
        self.set_status(StatusTone::Info, format!("Columns {first}..{last} visible."));
        cur
    }

    pub fn clear_cell_direct(&mut self, col: usize, row: usize) {
        let col = col.min(COLS - 1);
        let row = row.min(ROWS - 1);
        self.commit_formula_edit();
        {
            let s = self.workbook.active_sheet_mut();
            s.cursor_col = col;
            s.cursor_row = row;
            s.clear_cell(col, row);
            s.ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
        }
        self.focus = FocusTarget::Grid;
        self.sync_formula_from_cursor();
        let addr = CellAddr { col, row }.format_a1();
        self.set_status(StatusTone::Info, format!("Cleared {addr}."));
    }

    pub fn cycle_focus_pane(&mut self, reverse: bool) {
        let prev = self.focus;
        if prev == FocusTarget::FormulaBar {
            self.commit_formula_edit();
        }
        self.focus = match (prev, reverse) {
            (FocusTarget::Grid, false) => {
                self.sync_formula_from_cursor();
                FocusTarget::FormulaBar
            }
            (FocusTarget::FormulaBar, false) => {
                self.filter_caret = self.workbook.active_sheet().filter_query.len();
                FocusTarget::FilterBox
            }
            (FocusTarget::FilterBox, false) => FocusTarget::Grid,
            (FocusTarget::Grid, true) => {
                self.filter_caret = self.workbook.active_sheet().filter_query.len();
                FocusTarget::FilterBox
            }
            (FocusTarget::FilterBox, true) => {
                self.sync_formula_from_cursor();
                FocusTarget::FormulaBar
            }
            (FocusTarget::FormulaBar, true) => FocusTarget::Grid,
        };
        let msg = match self.focus {
            FocusTarget::Grid => "Focus: Sheet Grid.",
            FocusTarget::FormulaBar => "Focus: Formula Bar (Enter to apply, Esc to cancel).",
            FocusTarget::FilterBox => "Focus: Filter Rows (type to filter, Esc to clear).",
        };
        self.set_status(StatusTone::Info, msg);
    }

    pub fn handle_hit(&mut self, hit: Hit) {
        match hit {
            Hit::BtnSave => {
                self.commit_formula_edit();
                self.pending_effect = Some(AppEffect::SaveWorkbook);
                self.set_status(StatusTone::Ok, "Saving workbook...");
            }
            Hit::BtnCsv => {
                self.commit_formula_edit();
                self.pending_effect = Some(AppEffect::ExportCsv);
                self.set_status(StatusTone::Info, "Exporting CSV...");
            }
            Hit::BtnTsv => {
                self.commit_formula_edit();
                self.pending_effect = Some(AppEffect::ExportTsv);
                self.set_status(StatusTone::Info, "Exporting TSV...");
            }
            Hit::BtnFiles => {
                if self.side_tab == SideTab::Files {
                    self.side_tab = SideTab::Inspector;
                    self.set_status(StatusTone::Info, "Viewing Inspector panel.");
                } else {
                    self.side_tab = SideTab::Files;
                    self.pending_effect = Some(AppEffect::RefreshFiles);
                    self.set_status(StatusTone::Info, "Viewing Files panel.");
                }
            }
            Hit::BtnSortAsc => self.sort_cursor_column(true),
            Hit::BtnSortDesc => self.sort_cursor_column(false),
            Hit::BtnFormat(fmt) => self.set_format_cursor(fmt),
            Hit::BtnBold => self.toggle_bold_cursor(),
            Hit::BtnAddRow => self.insert_data_row(),
            Hit::BtnUndo => self.undo_last_edit(),
            Hit::FilterInput => {
                self.commit_formula_edit();
                self.focus = FocusTarget::FilterBox;
                self.filter_caret = self.workbook.active_sheet().filter_query.len();
                self.set_status(
                    StatusTone::Info,
                    "Filter rows — type to match, Esc to clear.",
                );
            }
            Hit::FilterClear => self.clear_filter(),
            Hit::BtnFx => {
                let qf = QuickFormula::ALL[self.fx_cycle % QuickFormula::ALL.len()];
                self.fx_cycle = self.fx_cycle.wrapping_add(1);
                self.apply_quick_formula(qf);
            }
            Hit::FormulaInput => {
                if self.focus != FocusTarget::FormulaBar {
                    self.begin_formula_edit(None);
                    let s = self.workbook.active_sheet();
                    let addr = CellAddr {
                        col: s.cursor_col,
                        row: s.cursor_row,
                    }
                    .format_a1();
                    self.set_status(StatusTone::Info, format!("Editing {addr} in Formula Bar."));
                }
            }
            Hit::BtnFormulaApply => {
                self.commit_formula_edit();
            }
            Hit::BtnFormulaCancel => {
                self.cancel_formula_edit();
            }
            Hit::ColHeader(vc) => {
                self.commit_formula_edit();
                let col = (self.workbook.active_sheet().scroll_col + vc).min(COLS - 1);
                let already_selected = self.workbook.active_sheet().cursor_col == col;
                if already_selected {
                    let asc = match self.workbook.active_sheet().sort_col {
                        Some(sc) if sc == col => !self.workbook.active_sheet().sort_asc,
                        _ => true,
                    };
                    let n = self.workbook.active_sheet_mut().sort_by_column(col, asc);
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Sorted {n} rows by Col {} ({}).",
                            col_to_letters(col),
                            if asc { "A-Z" } else { "Z-A" }
                        ),
                    );
                } else {
                    self.workbook.active_sheet_mut().cursor_col = col;
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Selected Column {} (click again to sort).",
                            col_to_letters(col)
                        ),
                    );
                }
                self.sync_formula_from_cursor();
                self.focus = FocusTarget::Grid;
            }
            Hit::RowHeader(vr) => {
                self.commit_formula_edit();
                let row_opt = {
                    let s = self.workbook.active_sheet_mut();
                    let vis_idx = s.scroll_row + vr;
                    if let Some(&row) = s.visible_rows.get(vis_idx) {
                        s.cursor_row = row;
                        Some(row)
                    } else {
                        None
                    }
                };
                self.sync_formula_from_cursor();
                self.focus = FocusTarget::Grid;
                if let Some(row) = row_opt {
                    let col = self.workbook.active_sheet().cursor_col;
                    let addr = CellAddr { col, row }.format_a1();
                    let disp = self.workbook.active_sheet().display_text(col, row);
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Selected Row {} ({addr}{}).",
                            row + 1,
                            if disp.is_empty() {
                                String::new()
                            } else {
                                format!(" = {disp}")
                            }
                        ),
                    );
                }
            }
            Hit::Cell(vc, vr) => {
                let (target_col, target_row_opt) = {
                    let s = self.workbook.active_sheet();
                    let c = (s.scroll_col + vc).min(COLS - 1);
                    let r = s.visible_rows.get(s.scroll_row + vr).copied();
                    (c, r)
                };
                if let Some(target_row) = target_row_opt {
                    let same = target_col == self.workbook.active_sheet().cursor_col
                        && target_row == self.workbook.active_sheet().cursor_row;
                    if same && self.focus == FocusTarget::Grid {
                        self.begin_formula_edit(None);
                    } else {
                        self.commit_formula_edit();
                        let s = self.workbook.active_sheet_mut();
                        s.cursor_col = target_col;
                        s.cursor_row = target_row;
                        self.sync_formula_from_cursor();
                        self.focus = FocusTarget::Grid;
                    }
                }
            }
            Hit::VScrollTrack | Hit::HScrollTrack => {}
            Hit::HScrollLeft => {
                let s = self.workbook.active_sheet_mut();
                s.scroll_col = s.scroll_col.saturating_sub(1);
                let first = col_to_letters(s.scroll_col);
                let last = col_to_letters((s.scroll_col + VISIBLE_COLS - 1).min(COLS - 1));
                self.set_status(StatusTone::Info, format!("Columns {first}..{last} visible."));
            }
            Hit::HScrollRight => {
                let s = self.workbook.active_sheet_mut();
                let max_sc = COLS.saturating_sub(VISIBLE_COLS);
                if s.scroll_col < max_sc {
                    s.scroll_col += 1;
                }
                let first = col_to_letters(s.scroll_col);
                let last = col_to_letters((s.scroll_col + VISIBLE_COLS - 1).min(COLS - 1));
                self.set_status(StatusTone::Info, format!("Columns {first}..{last} visible."));
            }
            Hit::SideTabInspector => {
                self.side_tab = SideTab::Inspector;
                self.set_status(StatusTone::Info, "Viewing Inspector panel.");
            }
            Hit::SideTabFiles => {
                self.side_tab = SideTab::Files;
                self.pending_effect = Some(AppEffect::RefreshFiles);
                self.set_status(StatusTone::Info, "Viewing Files panel.");
            }
            Hit::QuickFormula(qf) => self.apply_quick_formula(qf),
            Hit::BtnFileRefresh => {
                self.pending_effect = Some(AppEffect::RefreshFiles);
                self.set_status(
                    StatusTone::Info,
                    format!("Found {} CSV/TSV files.", self.files.len()),
                );
            }
            Hit::BtnNewSheet | Hit::SheetAdd => {
                self.add_blank_sheet();
            }
            Hit::BtnFileReset => {
                self.workbook = Workbook::starter();
                self.sync_formula_from_cursor();
                self.filter_caret = 0;
                self.focus = FocusTarget::Grid;
                self.pending_effect = Some(AppEffect::ResetStarter);
                self.set_status(StatusTone::Ok, "Restored 3 starter sheets.");
            }
            Hit::FileRow(i) => {
                if let Some(entry) = self.files.get(i) {
                    let name = entry.name.clone();
                    self.commit_formula_edit();
                    self.pending_effect = Some(AppEffect::OpenFile(i));
                    self.set_status(StatusTone::Info, format!("Opening {name}..."));
                }
            }
            Hit::SheetTab(idx) => {
                let _ = self.select_sheet_tab(idx);
            }
        }
    }
}

pub fn truncate_utf8_clean(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c if (c as u32) < 0x20 || (c as u32) == 0x7F => continue,
            c => c,
        };
        if out.len() + mapped.len_utf8() > max_bytes {
            break;
        }
        out.push(mapped);
    }
    out
}
