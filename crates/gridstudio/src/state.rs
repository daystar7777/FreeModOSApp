//! Pure application state (`GridState`), effect queue, and `FsBackend`-generic I/O helpers.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::{
    engine::{ChartType, Workbook},
    formula::{format_number_general, CellAddr},
    layout::{FocusTarget, Hit, Layout, SideTab, VISIBLE_ROWS},
    xlsx::{export_delimited, export_pdf, parse_delimited, parse_xlsx, write_xlsx},
};

pub const DEFAULT_FILE_PATH: &str = "/home/workbook.xlsx";
pub const HOME_DIR: &str = "/home";
pub const FORMULA_MAX_BYTES: usize = 256;
pub const FILTER_MAX_BYTES: usize = 64;
pub const PATH_MAX_BYTES: usize = 128;
pub const MAX_FILE_READ_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Info,
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEffect {
    SaveXlsx,
    OpenPath(String),
    ExportCsv,
    ExportPdf,
    RefreshFiles,
}

pub struct GridState {
    pub workbook: Workbook,
    pub layout: Layout,
    pub focus: FocusTarget,
    pub side_tab: SideTab,
    pub chart_mode: ChartType,
    pub formula_buf: String,
    pub formula_caret: usize,
    pub filter_query: String,
    pub filter_caret: usize,
    pub path_buf: String,
    pub path_caret: usize,
    pub files: Vec<FileEntry>,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub sem_log: SemanticLogger,
    pub log_ts_ms: u64,
    pending_effect: Option<AppEffect>,
    effect_actor: LogActor,
}

impl GridState {
    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub fn new(workbook: Workbook, files: Vec<FileEntry>, status_msg: impl Into<String>) -> Self {
        Self::new_at(workbook, files, status_msg, 0)
    }

    pub fn new_at(
        workbook: Workbook,
        files: Vec<FileEntry>,
        status_msg: impl Into<String>,
        ts_ms: u64,
    ) -> Self {
        let sheets_len = workbook.sheets.len();
        let active_name = workbook.active_sheet().name.clone();
        let mut sem_log = SemanticLogger::new("gridstudio");
        sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "gridstudio",
            &format!("sheets={sheets_len} active={active_name}"),
        );
        let mut s = Self {
            workbook,
            layout: Layout::compute(true),
            focus: FocusTarget::Grid,
            side_tab: SideTab::Chart,
            chart_mode: ChartType::Bar,
            formula_buf: String::new(),
            formula_caret: 0,
            filter_query: String::new(),
            filter_caret: 0,
            path_buf: String::from(DEFAULT_FILE_PATH),
            path_caret: DEFAULT_FILE_PATH.len(),
            files,
            status_msg: status_msg.into(),
            status_tone: StatusTone::Ok,
            sem_log,
            log_ts_ms: ts_ms,
            pending_effect: None,
            effect_actor: LogActor::App,
        };
        s.sync_formula_from_cursor();
        s
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.log_ts_ms = ts_ms;
    }

    pub fn window_title(&self) -> String {
        let mark = if self.workbook.dirty { "*" } else { "" };
        format!(
            "GridStudio Pro — {} ({}{})",
            self.workbook.active_sheet().name,
            self.path_buf,
            mark
        )
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn take_effect(&mut self) -> Option<AppEffect> {
        self.pending_effect.take()
    }

    pub fn queue_effect(&mut self, eff: AppEffect) {
        self.pending_effect = Some(eff);
    }

    pub fn queue_effect_as(&mut self, eff: AppEffect, actor: LogActor) {
        self.effect_actor = actor;
        self.pending_effect = Some(eff);
    }

    pub fn recompute_layout(&mut self) {
        let open = self.side_tab == SideTab::Files || self.chart_mode != ChartType::Off;
        self.layout = Layout::compute(open);
    }

    pub fn sync_formula_from_cursor(&mut self) {
        let s = self.workbook.active_sheet();
        let raw = s.raw_at(s.cursor_col, s.cursor_row);
        self.formula_buf = String::from(raw);
        self.formula_caret = self.formula_buf.len();
    }

    pub fn begin_formula_edit(&mut self, initial_char: Option<char>) {
        self.focus = FocusTarget::FormulaBar;
        if let Some(ch) = initial_char {
            self.formula_buf.clear();
            self.formula_buf.push(ch);
            self.formula_caret = self.formula_buf.len();
        } else {
            self.sync_formula_from_cursor();
        }
    }

    pub fn commit_formula_edit(&mut self) {
        if self.focus != FocusTarget::FormulaBar {
            return;
        }
        let (c, r) = {
            let s = self.workbook.active_sheet();
            (s.cursor_col, s.cursor_row)
        };
        let next = self.formula_buf.clone();
        let prev = self.workbook.active_sheet().raw_at(c, r);
        if prev != next {
            self.workbook.set_cell_raw(c, r, next);
            let addr = CellAddr { col: c, row: r }.format_a1();
            let disp = self.workbook.active_sheet().display_at(c, r);
            self.set_status(StatusTone::Ok, format!("Updated {addr} = {disp}"));
        }
        self.focus = FocusTarget::Grid;
        self.sync_formula_from_cursor();
    }

    pub fn cancel_formula_edit(&mut self) {
        self.focus = FocusTarget::Grid;
        self.sync_formula_from_cursor();
        self.set_status(StatusTone::Info, "Edit cancelled.");
    }

    pub fn set_cell_direct(&mut self, col: usize, row: usize, raw: &str) {
        self.workbook.set_cell_raw(col, row, raw);
        let vc = self.layout.visible_cols;
        {
            let s = self.workbook.active_sheet_mut();
            s.cursor_col = col.min(s.cols.saturating_sub(1));
            s.cursor_row = row.min(s.rows.saturating_sub(1));
            s.ensure_cursor_visible(vc, VISIBLE_ROWS);
        }
        self.sync_formula_from_cursor();
        let addr = CellAddr { col, row }.format_a1();
        let disp = self.workbook.active_sheet().display_at(col, row);
        self.set_status(StatusTone::Ok, format!("Set {addr} -> {disp}"));
    }

    pub fn set_filter(&mut self, query: String) {
        self.filter_query = query;
        self.filter_caret = self.filter_caret.min(self.filter_query.len());
        let q = self.filter_query.trim().to_lowercase();
        if q.is_empty() {
            self.set_status(StatusTone::Info, "Filter cleared.");
            return;
        }
        let (used_r, _) = self.workbook.active_sheet().used_bounds();
        let mut first_match = None;
        let mut matches = 0usize;
        for r in 0..used_r {
            if self.workbook.active_sheet().row_matches_filter(r, &q) {
                if first_match.is_none() {
                    first_match = Some(r);
                }
                matches += 1;
            }
        }
        if let Some(r) = first_match {
            let vc = self.layout.visible_cols;
            let s = self.workbook.active_sheet_mut();
            s.cursor_row = r;
            s.ensure_cursor_visible(vc, VISIBLE_ROWS);
            self.sync_formula_from_cursor();
            self.set_status(
                StatusTone::Ok,
                format!("Filter '{}': {matches} matching row(s).", self.filter_query),
            );
        } else {
            self.set_status(
                StatusTone::Warn,
                format!("Filter '{}': 0 matches.", self.filter_query),
            );
        }
    }

    pub fn select_sheet(&mut self, idx: usize) -> bool {
        if idx >= self.workbook.sheets.len() {
            return false;
        }
        self.commit_formula_edit();
        self.workbook.active_sheet = idx;
        self.sync_formula_from_cursor();
        self.set_status(
            StatusTone::Info,
            format!("Switched to sheet '{}'.", self.workbook.active_sheet().name),
        );
        true
    }

    pub fn set_chart_mode(&mut self, mode: ChartType) {
        self.chart_mode = mode;
        if mode != ChartType::Off {
            self.side_tab = SideTab::Chart;
        }
        self.recompute_layout();
        self.set_status(StatusTone::Info, format!("Chart mode: {}", mode.toolbar_label()));
    }

    pub fn handle_hit(&mut self, hit: Hit) {
        if !matches!(hit, Hit::FormulaInput) && self.focus == FocusTarget::FormulaBar {
            self.commit_formula_edit();
        }
        match hit {
            Hit::BtnNew => {
                self.workbook = Workbook::starter();
                self.path_buf = String::from(DEFAULT_FILE_PATH);
                self.path_caret = self.path_buf.len();
                self.filter_query.clear();
                self.filter_caret = 0;
                self.focus = FocusTarget::Grid;
                self.sync_formula_from_cursor();
                self.set_status(
                    StatusTone::Ok,
                    "Loaded fresh 3-sheet starter workbook (Q1 Budget, KPI Tracker, Loan Calc).",
                );
            }
            Hit::BtnOpen => {
                self.side_tab = SideTab::Files;
                self.recompute_layout();
                self.queue_effect(AppEffect::RefreshFiles);
                self.set_status(StatusTone::Info, "Browsing /home spreadsheets (.xlsx/.csv).");
            }
            Hit::BtnSaveXlsx => {
                self.queue_effect(AppEffect::SaveXlsx);
            }
            Hit::BtnExportCsv => {
                self.queue_effect(AppEffect::ExportCsv);
            }
            Hit::BtnExportPdf => {
                self.queue_effect(AppEffect::ExportPdf);
            }
            Hit::BtnAutoSum => {
                if let Some(f) = self.workbook.apply_autosum() {
                    self.sync_formula_from_cursor();
                    let s = self.workbook.active_sheet();
                    let disp = s.display_at(s.cursor_col, s.cursor_row);
                    self.set_status(StatusTone::Ok, format!("AutoSum inserted {f} = {disp}"));
                } else {
                    self.set_status(
                        StatusTone::Warn,
                        "AutoSum: select a cell below or right of numeric cells.",
                    );
                }
            }
            Hit::BtnBold => {
                let on = self.workbook.toggle_bold_active();
                self.set_status(
                    StatusTone::Info,
                    if on { "Bold ON." } else { "Bold OFF." },
                );
            }
            Hit::BtnFormat => {
                let fmt = self.workbook.cycle_format_active();
                self.set_status(
                    StatusTone::Info,
                    format!("Number format: {}", fmt.short_label()),
                );
            }
            Hit::BtnAlign => {
                let al = self.workbook.cycle_align_active();
                self.set_status(StatusTone::Info, format!("Alignment: {}", al.label()));
            }
            Hit::BtnSortAsc => {
                let n = self.workbook.sort_active_column(true);
                self.sync_formula_from_cursor();
                self.set_status(StatusTone::Ok, format!("Sorted {n} rows A-Z."));
            }
            Hit::BtnSortDesc => {
                let n = self.workbook.sort_active_column(false);
                self.sync_formula_from_cursor();
                self.set_status(StatusTone::Ok, format!("Sorted {n} rows Z-A."));
            }
            Hit::BtnAddRow => {
                let rows = self.workbook.add_row();
                self.set_status(StatusTone::Info, format!("Grid now has {rows} rows."));
            }
            Hit::BtnAddCol => {
                let cols = self.workbook.add_col();
                self.set_status(StatusTone::Info, format!("Grid now has {cols} columns."));
            }
            Hit::BtnChartMode => {
                let next = self.chart_mode.next();
                self.set_chart_mode(next);
            }
            Hit::BtnUndo => {
                if self.workbook.undo() {
                    self.sync_formula_from_cursor();
                    self.set_status(StatusTone::Info, "Undid last edit.");
                } else {
                    self.set_status(StatusTone::Warn, "Nothing to undo.");
                }
            }
            Hit::BtnRedo => {
                if self.workbook.redo() {
                    self.sync_formula_from_cursor();
                    self.set_status(StatusTone::Info, "Redid edit.");
                } else {
                    self.set_status(StatusTone::Warn, "Nothing to redo.");
                }
            }
            Hit::FormulaInput => {
                self.begin_formula_edit(None);
            }
            Hit::FilterInput => {
                self.focus = FocusTarget::FilterBar;
                self.filter_caret = self.filter_query.len();
            }
            Hit::PathInput => {
                self.focus = FocusTarget::FilePathBar;
                self.path_caret = self.path_buf.len();
            }
            Hit::GridCell { vis_col, vis_row } => {
                let s = self.workbook.active_sheet_mut();
                let c = (s.scroll_col + vis_col).min(s.cols.saturating_sub(1));
                let r = (s.scroll_row + vis_row).min(s.rows.saturating_sub(1));
                s.cursor_col = c;
                s.cursor_row = r;
                self.focus = FocusTarget::Grid;
                self.sync_formula_from_cursor();
            }
            Hit::ColHeader(vis_col) => {
                let s = self.workbook.active_sheet_mut();
                s.cursor_col = (s.scroll_col + vis_col).min(s.cols.saturating_sub(1));
                self.focus = FocusTarget::Grid;
                self.sync_formula_from_cursor();
            }
            Hit::SideTabChart => {
                self.side_tab = SideTab::Chart;
                if self.chart_mode == ChartType::Off {
                    self.chart_mode = ChartType::Bar;
                }
                self.recompute_layout();
            }
            Hit::SideTabFiles => {
                self.side_tab = SideTab::Files;
                self.recompute_layout();
                self.queue_effect(AppEffect::RefreshFiles);
            }
            Hit::ChartTypeBar => self.set_chart_mode(ChartType::Bar),
            Hit::ChartTypeLine => self.set_chart_mode(ChartType::Line),
            Hit::ChartTypePie => self.set_chart_mode(ChartType::Pie),
            Hit::FileRefresh => {
                self.queue_effect(AppEffect::RefreshFiles);
            }
            Hit::FileRow(idx) => {
                if let Some(entry) = self.files.get(idx).cloned() {
                    self.path_buf = entry.path.clone();
                    self.path_caret = self.path_buf.len();
                    self.queue_effect(AppEffect::OpenPath(entry.path));
                }
            }
            Hit::SheetTab(idx) => {
                self.select_sheet(idx);
            }
            Hit::BtnAddSheet => {
                if let Some(i) = self.workbook.add_sheet() {
                    self.sync_formula_from_cursor();
                    self.set_status(
                        StatusTone::Ok,
                        format!("Added sheet '{}'.", self.workbook.sheets[i].name),
                    );
                } else {
                    self.set_status(StatusTone::Warn, "Maximum 8 sheets reached.");
                }
            }
            Hit::BtnDelSheet => {
                if self.workbook.delete_active_sheet() {
                    self.sync_formula_from_cursor();
                    self.set_status(StatusTone::Info, "Removed sheet.");
                } else {
                    self.set_status(StatusTone::Warn, "Cannot delete the last remaining sheet.");
                }
            }
            Hit::VScrollTrack | Hit::HScrollTrack => {}
        }
    }

    pub fn status_summary_right(&self) -> String {
        let s = self.workbook.active_sheet();
        let st = s.column_stats(s.cursor_col);
        let saved = if self.workbook.dirty { "Modified" } else { "Saved" };
        if st.count > 0 {
            format!(
                "SUM={}  AVG={}  COUNT={} | {} sheets | {}",
                format_number_general(st.sum),
                format_number_general(st.avg),
                st.count,
                self.workbook.sheets.len(),
                saved
            )
        } else {
            format!("{} sheets | {}", self.workbook.sheets.len(), saved)
        }
    }

    /// Execute any queued filesystem effect against an `FsBackend` (`NativeFs` or `MemoryFs`).
    pub fn execute_effect<F: FsBackend>(&mut self, fs: &mut F) {
        let Some(eff) = self.take_effect() else {
            return;
        };
        let ts = self.log_ts_ms;
        let actor = self.effect_actor;
        self.effect_actor = LogActor::App;
        match eff {
            AppEffect::RefreshFiles => {
                self.files = list_spreadsheet_files(fs);
                let count = self.files.len();
                self.sem_log.log_file(
                    ts,
                    actor,
                    "files.refresh",
                    HOME_DIR,
                    &format!("{count} file(s)"),
                );
                self.set_status(
                    StatusTone::Info,
                    format!("Found {count} file(s) in {HOME_DIR}."),
                );
            }
            AppEffect::SaveXlsx => {
                self.commit_formula_edit();
                let path = normalize_save_path(&self.path_buf, "xlsx");
                self.path_buf = path.clone();
                self.path_caret = self.path_buf.len();
                let bytes = write_xlsx(&self.workbook);
                match fs.write_file(&path, &bytes) {
                    Ok(()) => {
                        self.workbook.dirty = false;
                        self.files = list_spreadsheet_files(fs);
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "xlsx.save",
                            &path,
                            &format!("{}B {} sheets", bytes.len(), self.workbook.sheets.len()),
                        );
                        self.set_status(
                            StatusTone::Ok,
                            format!("Saved {} ({} bytes).", path, bytes.len()),
                        );
                    }
                    Err(e) => {
                        let msg = format!("Save failed: {e}");
                        self.sem_log.log_error(ts, 12, "xlsx.save", &path, &msg);
                        self.set_status(StatusTone::Error, msg);
                    }
                }
            }
            AppEffect::ExportCsv => {
                self.commit_formula_edit();
                let path = replace_ext(&self.path_buf, "csv");
                let csv = export_delimited(self.workbook.active_sheet(), ',');
                match fs.write_file(&path, csv.as_bytes()) {
                    Ok(()) => {
                        self.files = list_spreadsheet_files(fs);
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "csv.export",
                            &path,
                            &format!("{}B", csv.len()),
                        );
                        self.set_status(
                            StatusTone::Ok,
                            format!("Exported CSV {} ({} bytes).", path, csv.len()),
                        );
                    }
                    Err(e) => {
                        let msg = format!("CSV export failed: {e}");
                        self.sem_log.log_error(ts, 13, "csv.export", &path, &msg);
                        self.set_status(StatusTone::Error, msg);
                    }
                }
            }
            AppEffect::ExportPdf => {
                self.commit_formula_edit();
                let path = replace_ext(&self.path_buf, "pdf");
                let pdf = export_pdf(&self.workbook);
                match fs.write_file(&path, &pdf) {
                    Ok(()) => {
                        self.files = list_spreadsheet_files(fs);
                        self.sem_log.log_file(
                            ts,
                            actor,
                            "pdf.export",
                            &path,
                            &format!("{}B", pdf.len()),
                        );
                        self.set_status(
                            StatusTone::Ok,
                            format!("Exported PDF {} ({} bytes).", path, pdf.len()),
                        );
                    }
                    Err(e) => {
                        let msg = format!("PDF export failed: {e}");
                        self.sem_log.log_error(ts, 14, "pdf.export", &path, &msg);
                        self.set_status(StatusTone::Error, msg);
                    }
                }
            }
            AppEffect::OpenPath(path) => {
                match fs.read_file(&path, MAX_FILE_READ_BYTES) {
                    Ok(bytes) => {
                        let low = path.to_lowercase();
                        if low.ends_with(".xlsx") {
                            match parse_xlsx(&bytes) {
                                Ok(wb) => {
                                    let sc = wb.sheets.len();
                                    self.workbook = wb;
                                    self.path_buf = path.clone();
                                    self.path_caret = self.path_buf.len();
                                    self.side_tab = SideTab::Chart;
                                    self.recompute_layout();
                                    self.sync_formula_from_cursor();
                                    self.sem_log.log_file(
                                        ts,
                                        actor,
                                        "xlsx.open",
                                        &path,
                                        &format!("{}B {} sheets", bytes.len(), sc),
                                    );
                                    self.set_status(
                                        StatusTone::Ok,
                                        format!("Opened {path} ({sc} sheets)."),
                                    );
                                }
                                Err(e) => {
                                    let msg = format!("XLSX parse error: {e}");
                                    self.sem_log.log_error(ts, 11, "xlsx.open", &path, &msg);
                                    self.set_status(StatusTone::Error, msg);
                                }
                            }
                        } else if low.ends_with(".csv") || low.ends_with(".tsv") {
                            let delim = if low.ends_with(".tsv") { '\t' } else { ',' };
                            let text = core::str::from_utf8(&bytes).unwrap_or("");
                            let title = path
                                .rsplit('/')
                                .next()
                                .unwrap_or("Imported")
                                .trim_end_matches(".csv")
                                .trim_end_matches(".tsv");
                            let sheet = parse_delimited(title, text, delim);
                            let mut wb = Workbook::empty();
                            wb.sheets[0] = sheet;
                            wb.recalc_all();
                            self.workbook = wb;
                            self.path_buf = path.clone();
                            self.path_caret = self.path_buf.len();
                            self.side_tab = SideTab::Chart;
                            self.recompute_layout();
                            self.sync_formula_from_cursor();
                            self.sem_log.log_file(
                                ts,
                                actor,
                                "csv.open",
                                &path,
                                &format!("{}B", bytes.len()),
                            );
                            self.set_status(StatusTone::Ok, format!("Imported {path}."));
                        } else {
                            let msg = format!("Cannot open non-spreadsheet file: {path}");
                            self.sem_log.log_error(ts, 11, "file.open", &path, &msg);
                            self.set_status(StatusTone::Warn, msg);
                        }
                    }
                    Err(e) => {
                        let msg = format!("Open failed: {e}");
                        self.sem_log.log_error(ts, 11, "file.open", &path, &msg);
                        self.set_status(StatusTone::Error, msg);
                    }
                }
            }
        }
    }
}

pub fn list_spreadsheet_files<F: FsBackend>(fs: &F) -> Vec<FileEntry> {
    let mut out = Vec::new();
    if let Ok(entries) = fs.list_dir(HOME_DIR) {
        for e in entries {
            if e.is_dir {
                continue;
            }
            let low = e.name.to_lowercase();
            if low.ends_with(".xlsx")
                || low.ends_with(".csv")
                || low.ends_with(".tsv")
                || low.ends_with(".pdf")
            {
                out.push(FileEntry {
                    path: format!("{HOME_DIR}/{}", e.name),
                    name: e.name,
                    size: e.size,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn normalize_save_path(raw: &str, ext: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return format!("{HOME_DIR}/workbook.{ext}");
    }
    let with_dir = if t.starts_with('/') {
        String::from(t)
    } else {
        format!("{HOME_DIR}/{t}")
    };
    let suffix = format!(".{ext}");
    if with_dir.to_lowercase().ends_with(&suffix) {
        with_dir
    } else {
        format!("{with_dir}{suffix}")
    }
}

pub fn replace_ext(raw: &str, new_ext: &str) -> String {
    let base = normalize_save_path(raw, new_ext);
    if let Some(dot) = base.rfind('.') {
        if base[dot..].len() <= 5 {
            return format!("{}.{}", &base[..dot], new_ext);
        }
    }
    format!("{base}.{new_ext}")
}
