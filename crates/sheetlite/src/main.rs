//! SheetLite — Lightweight native FreeModOS `uitk` Rust spreadsheet and CSV workbench.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod csv_io;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod decimal;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod formula;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod state;
#[cfg(target_os = "none")]
mod fs_os;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use crate::{
        csv_io::format_bytes,
        engine::{NumberFormat, Workbook, APPDATA_DIR, COLS, WORKBOOK_PATH},
        formula::CellAddr,
        fs_os,
        layout::{
            FocusTarget, Hit, SideTab, VISIBLE_COLS, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
        },
        semantic::{
            self, build_semantic_tree, handle_semantic_act, merge_semantic_log, NID_APP_CTL,
            NODE_BTN_BOLD, NODE_BTN_CSV, NODE_BTN_SAVE, NODE_BTN_TSV, NODE_BTN_UNDO,
            NODE_HSCROLL_BAR, NODE_INPUT_FILTER, NODE_INPUT_FORMULA, NODE_OUT_GRID_SUMMARY,
            NODE_SHEET_ADD, NODE_VSCROLL,
        },
        state::{AppEffect, SheetState, StatusTone, FILTER_MAX_BYTES, FORMULA_MAX_BYTES},
        ui::{self, UiSnapshot},
    };
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    const VK_F2: u16 = 0x71;
    const VK_F6: u16 = 0x75;
    const VK_B: u16 = 0x42;
    const VK_C: u16 = 0x43;
    const VK_F: u16 = 0x46;
    const VK_N: u16 = 0x4E;
    const VK_S: u16 = 0x53;
    const VK_V: u16 = 0x56;
    const VK_Z: u16 = 0x5A;

    struct App {
        state: SheetState,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
        last_title: String,
    }

    impl App {
        fn new() -> Self {
            let ts = now_ms();
            let seeded = fs_os::seed_starter_csvs(false);
            let mut loaded_saved = false;
            let (workbook, status_msg) = if let Some(saved) = fs_os::load_workbook() {
                loaded_saved = true;
                (saved, format!("Loaded saved workbook from {APPDATA_DIR}"))
            } else {
                let wb = Workbook::starter();
                let msg = if seeded > 0 {
                    format!("Ready — 3 starter sheets seeded in {APPDATA_DIR}")
                } else {
                    String::from("Ready — 3 starter sheets (SUM, AVG, MIN, MAX, COUNT, IF)")
                };
                (wb, msg)
            };
            let files = fs_os::list_spreadsheet_files();
            let mut state = SheetState::new(workbook, files, status_msg);
            if loaded_saved {
                state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "workbook.load",
                    WORKBOOK_PATH,
                    &format!("{} sheets", state.workbook.sheets.len()),
                );
            }
            let start_detail = format!(
                "sheets={} active={} files={}",
                state.workbook.sheets.len(),
                state.workbook.active_sheet().name,
                state.files.len()
            );
            state.record_startup(ts, &start_detail);
            let last_title = state.window_title();
            Self {
                state,
                hover: None,
                pressed: None,
                drag: None,
                semantic_hash: 0,
                last_title,
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.state.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "sheetlite",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn sync_title(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let title = self.state.window_title();
            if title != self.last_title {
                let _ = client.set_title(win.wid, &title);
                self.last_title = title;
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn save_all(&mut self, actor: LogActor) {
            let ts = now_ms();
            self.state.commit_formula_edit();
            match fs_os::save_workbook(&self.state.workbook) {
                Ok(bytes) => {
                    for s in &mut self.state.workbook.sheets {
                        s.dirty = false;
                    }
                    self.state.files = fs_os::list_spreadsheet_files();
                    self.state.set_status(
                        StatusTone::Ok,
                        format!(
                            "Saved workbook + CSV ({}) to {APPDATA_DIR}",
                            format_bytes(bytes)
                        ),
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "workbook.save",
                        WORKBOOK_PATH,
                        &format!("{}B {} sheets", bytes, self.state.workbook.sheets.len()),
                    );
                }
                Err(e) => {
                    self.state
                        .set_status(StatusTone::Warn, format!("Save note: {e}"));
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_SAVE,
                        "workbook.save",
                        WORKBOOK_PATH,
                        &e,
                    );
                }
            }
        }

        fn export_file(&mut self, delimiter: char, ext: &str, actor: LogActor) {
            let ts = now_ms();
            self.state.commit_formula_edit();
            let (slug, content) = {
                let s = self.state.workbook.active_sheet();
                (s.slug.clone(), s.export_delimited(delimiter, true))
            };
            let verb = if ext == "tsv" { "export.tsv" } else { "export.csv" };
            let nid = if ext == "tsv" { NODE_BTN_TSV } else { NODE_BTN_CSV };
            match fs_os::export_sheet_file(&slug, ext, &content) {
                Ok((name, bytes)) => {
                    self.state.files = fs_os::list_spreadsheet_files();
                    self.state.set_status(
                        StatusTone::Ok,
                        format!(
                            "Exported {name} ({}) to {APPDATA_DIR}",
                            format_bytes(bytes)
                        ),
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        verb,
                        &name,
                        &format!("{}B", bytes),
                    );
                }
                Err(e) => {
                    self.state
                        .set_status(StatusTone::Error, format!("Export failed: {e}"));
                    self.state.sem_log.log_error(ts, nid, verb, &slug, &e);
                }
            }
        }

        fn flush_pending_effect(&mut self, actor: LogActor) {
            let Some(eff) = self.state.take_effect() else {
                return;
            };
            let ts = now_ms();
            match eff {
                AppEffect::SaveWorkbook => self.save_all(actor),
                AppEffect::ExportCsv => self.export_file(',', "csv", actor),
                AppEffect::ExportTsv => self.export_file('\t', "tsv", actor),
                AppEffect::RefreshFiles => {
                    self.state.files = fs_os::list_spreadsheet_files();
                    if self.state.side_tab == SideTab::Files
                        && self.state.status_msg.starts_with("Found ")
                    {
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Found {} CSV/TSV files.", self.state.files.len()),
                        );
                    }
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "files.refresh",
                        APPDATA_DIR,
                        &format!("{} files", self.state.files.len()),
                    );
                }
                AppEffect::ResetStarter => {
                    let n = fs_os::seed_starter_csvs(true);
                    self.state.files = fs_os::list_spreadsheet_files();
                    let _ = fs_os::save_workbook(&self.state.workbook);
                    self.state.set_status(
                        StatusTone::Ok,
                        format!("Restored 3 starter sheets ({n} CSV files refreshed)."),
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "starter.reset",
                        APPDATA_DIR,
                        &format!("{n} csv files"),
                    );
                }
                AppEffect::OpenFile(i) => {
                    if let Some(entry) = self.state.files.get(i).cloned() {
                        if let Some(text) = fs_os::read_file_text(&entry.path) {
                            let idx = self.state.workbook.open_delimited(&entry.name, &text);
                            self.state.sync_formula_from_cursor();
                            self.state.focus = FocusTarget::Grid;
                            self.state.side_tab = SideTab::Inspector;
                            let rows = self.state.workbook.sheets[idx].populated_row_count();
                            self.state.set_status(
                                StatusTone::Ok,
                                format!("Opened {} ({rows} rows).", entry.name),
                            );
                            self.state.sem_log.log_file(
                                ts,
                                actor,
                                "file.open",
                                &entry.path,
                                &format!("{rows} rows"),
                            );
                        } else {
                            self.state.set_status(
                                StatusTone::Error,
                                format!("Could not read {}.", entry.name),
                            );
                            self.state.sem_log.log_error(
                                ts,
                                0,
                                "file.open",
                                &entry.path,
                                "read failed",
                            );
                        }
                    }
                }
            }
        }

        fn handle_scrollbar_click(&mut self, hit: Hit, px: i32, py: i32) {
            let ts = now_ms();
            match hit {
                Hit::VScrollTrack => {
                    let track = self.state.layout.vscroll_track;
                    let s = self.state.workbook.active_sheet_mut();
                    let max_scroll = s.visible_rows.len().saturating_sub(VISIBLE_ROWS);
                    if max_scroll > 0 && track.height() > 1 {
                        let rel = (py - track.top).clamp(0, track.height() - 1);
                        s.scroll_row =
                            ((rel as usize) * max_scroll) / (track.height() as usize - 1);
                        let row_pos = s.scroll_row;
                        self.state.sem_log.log_human(
                            ts,
                            NODE_VSCROLL,
                            "scroll.v",
                            "Grid Vertical Scroll",
                            &format!("row={row_pos}"),
                        );
                    }
                }
                Hit::HScrollTrack => {
                    let track = self.state.layout.hscroll_track;
                    let s = self.state.workbook.active_sheet_mut();
                    let max_sc = COLS.saturating_sub(VISIBLE_COLS);
                    if max_sc > 0 && track.width() > 1 {
                        let rel = (px - track.left).clamp(0, track.width() - 1);
                        s.scroll_col = ((rel as usize) * max_sc) / (track.width() as usize - 1);
                        let col_pos = s.scroll_col;
                        self.state.sem_log.log_human(
                            ts,
                            NODE_HSCROLL_BAR,
                            "scroll.h",
                            "Column Scroll",
                            &format!("col={col_pos}"),
                        );
                    }
                }
                _ => {}
            }
        }

        fn log_human_hit(&mut self, target: Hit) {
            let ts = now_ms();
            let (nid, verb, tgt) = match target {
                Hit::BtnSave => (NODE_BTN_SAVE, "click.save", "Save Workbook"),
                Hit::BtnCsv => (NODE_BTN_CSV, "click.csv", "Export CSV"),
                Hit::BtnTsv => (NODE_BTN_TSV, "click.tsv", "Export TSV"),
                Hit::BtnFiles => (semantic::NODE_BTN_FILES, "click.files", "Files Panel"),
                Hit::BtnSortAsc => (semantic::NODE_BTN_SORT_ASC, "click.sort", "Sort A-Z"),
                Hit::BtnSortDesc => (semantic::NODE_BTN_SORT_DESC, "click.sort", "Sort Z-A"),
                Hit::BtnFormat(_) => (semantic::NODE_BTN_FMT_AUTO, "click.format", "Number Format"),
                Hit::BtnBold => (NODE_BTN_BOLD, "click.bold", "Bold Cell"),
                Hit::BtnAddRow => (semantic::NODE_BTN_ADD_ROW, "click.add_row", "Insert Row"),
                Hit::BtnUndo => (NODE_BTN_UNDO, "click.undo", "Undo Edit"),
                Hit::FilterInput => (NODE_INPUT_FILTER, "focus.filter", "Filter Rows"),
                Hit::FilterClear => (semantic::NODE_BTN_FILTER_CLEAR, "click.clear_filter", "Clear Filter"),
                Hit::BtnFx => (semantic::NODE_BTN_FX, "click.fx", "Insert Formula"),
                Hit::FormulaInput => (NODE_INPUT_FORMULA, "focus.formula", "Formula Bar"),
                Hit::BtnFormulaApply => (semantic::NODE_BTN_FORMULA_APPLY, "formula.apply", "Formula Bar"),
                Hit::BtnFormulaCancel => (semantic::NODE_BTN_FORMULA_CANCEL, "formula.cancel", "Formula Bar"),
                Hit::ColHeader(vc) => (semantic::NODE_COL_HDR_BASE + vc as u32, "click.col", "Column Header"),
                Hit::RowHeader(vr) => (semantic::NODE_ROW_BASE + vr as u32, "click.row", "Row Header"),
                Hit::Cell(_, _) => (NODE_OUT_GRID_SUMMARY, "click.cell", "Active Sheet Grid"),
                Hit::HScrollLeft => (semantic::NODE_HSCROLL_LEFT, "scroll.left", "Column Scroll"),
                Hit::HScrollRight => (semantic::NODE_HSCROLL_RIGHT, "scroll.right", "Column Scroll"),
                Hit::SideTabInspector => (semantic::NODE_SIDE_TAB_INSPECTOR, "tab.inspector", "Inspector Tab"),
                Hit::SideTabFiles => (semantic::NODE_SIDE_TAB_FILES, "tab.files", "Files Tab"),
                Hit::QuickFormula(_) => (semantic::NODE_QF_BASE, "click.quick_fx", "Quick Formula"),
                Hit::BtnFileRefresh => (semantic::NODE_BTN_FILE_REFRESH, "click.refresh", "Refresh Files"),
                Hit::BtnNewSheet => (semantic::NODE_BTN_FILE_NEW, "click.new_sheet", "New Blank Sheet"),
                Hit::BtnFileReset => (semantic::NODE_BTN_FILE_RESET, "click.reset", "Reset Starter"),
                Hit::FileRow(i) => (semantic::NODE_FILE_ROW_BASE + i as u32, "click.file", "Files List"),
                Hit::SheetTab(idx) => (semantic::NODE_SHEET_TAB_BASE + idx as u32, "tab.sheet", "Sheet Tab"),
                Hit::SheetAdd => (NODE_SHEET_ADD, "click.sheet_add", "New Sheet"),
                Hit::VScrollTrack | Hit::HScrollTrack => return,
            };
            let detail = self.state.status_msg.clone();
            self.state.sem_log.log_human(ts, nid, verb, tgt, &detail);
        }

        fn keyboard(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            // Alt+1..6 switches sheet tabs
            if alt && (0x31..=0x36).contains(&vk) {
                let idx = (vk - 0x31) as usize;
                return self.state.select_sheet_tab(idx);
            }

            // F6 cycles keyboard focus: Grid -> FormulaBar -> FilterBox
            if vk == VK_F6 && !ctrl && !alt {
                self.state.cycle_focus_pane(shift);
                return true;
            }

            // Global Ctrl shortcuts
            let ts = now_ms();
            if ctrl {
                match vk {
                    VK_S => {
                        self.save_all(LogActor::Human);
                        return true;
                    }
                    VK_Z => {
                        self.state.undo_last_edit();
                        let msg = self.state.status_msg.clone();
                        self.state
                            .sem_log
                            .log_human(ts, NODE_BTN_UNDO, "key.undo", "Undo Edit", &msg);
                        return true;
                    }
                    VK_F => {
                        self.state.handle_hit(Hit::FilterInput);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_INPUT_FILTER,
                            "key.filter",
                            "Filter Rows",
                            "focus",
                        );
                        return true;
                    }
                    VK_B => {
                        self.state.toggle_bold_cursor();
                        let msg = self.state.status_msg.clone();
                        self.state
                            .sem_log
                            .log_human(ts, NODE_BTN_BOLD, "key.bold", "Bold Cell", &msg);
                        return true;
                    }
                    VK_N => {
                        self.state.add_blank_sheet();
                        let msg = self.state.status_msg.clone();
                        self.state.sem_log.log_human(
                            ts,
                            NODE_SHEET_ADD,
                            "key.new_sheet",
                            "New Sheet",
                            &msg,
                        );
                        return true;
                    }
                    VK_TAB => {
                        let ok = self.state.step_sheet_tab(if shift { -1 } else { 1 });
                        if ok {
                            let name = self.state.workbook.active_sheet().name.clone();
                            self.state.sem_log.log_human(
                                ts,
                                NID_APP_CTL,
                                "key.sheet",
                                "Sheet Tab",
                                &name,
                            );
                        }
                        return ok;
                    }
                    VK_C => {
                        let (payload, label) = match self.state.focus {
                            FocusTarget::FormulaBar => {
                                (self.state.formula_buf.clone(), String::from("Formula Bar"))
                            }
                            FocusTarget::FilterBox => (
                                self.state.workbook.active_sheet().filter_query.clone(),
                                String::from("Filter"),
                            ),
                            FocusTarget::Grid => {
                                let s = self.state.workbook.active_sheet();
                                let raw = s.cell(s.cursor_col, s.cursor_row).raw.clone();
                                let text = if raw.is_empty() {
                                    s.display_text(s.cursor_col, s.cursor_row)
                                } else {
                                    raw
                                };
                                let addr = CellAddr {
                                    col: s.cursor_col,
                                    row: s.cursor_row,
                                }
                                .format_a1();
                                (text, addr)
                            }
                        };
                        let _ = clipboard::fs_set_text(&payload);
                        self.state
                            .set_status(StatusTone::Info, format!("Copied {label} to clipboard."));
                        return true;
                    }
                    VK_V => {
                        if let Some(clip) = clipboard::fs_get_text() {
                            let first_line =
                                clip.lines().next().unwrap_or("").trim_end_matches('\r');
                            if self.state.focus == FocusTarget::FormulaBar {
                                insert_str_at(
                                    &mut self.state.formula_buf,
                                    &mut self.state.formula_caret,
                                    first_line,
                                    FORMULA_MAX_BYTES,
                                );
                            } else if self.state.focus == FocusTarget::FilterBox {
                                let mut q =
                                    self.state.workbook.active_sheet().filter_query.clone();
                                insert_str_at(
                                    &mut q,
                                    &mut self.state.filter_caret,
                                    first_line,
                                    FILTER_MAX_BYTES,
                                );
                                self.state.workbook.active_sheet_mut().set_filter(q);
                            } else {
                                let (c, r) = {
                                    let s = self.state.workbook.active_sheet();
                                    (s.cursor_col, s.cursor_row)
                                };
                                self.state.set_cell_raw_direct(c, r, first_line);
                                self.state.set_status(
                                    StatusTone::Ok,
                                    format!(
                                        "Pasted into {}.",
                                        CellAddr { col: c, row: r }.format_a1()
                                    ),
                                );
                            }
                            return true;
                        }
                        return false;
                    }
                    0x31..=0x34 => {
                        let fmt = NumberFormat::ALL[(vk - 0x31) as usize];
                        self.state.set_format_cursor(fmt);
                        return true;
                    }
                    _ => return false,
                }
            }

            match self.state.focus {
                FocusTarget::FormulaBar => self.keyboard_formula(vk, mods, input, shift),
                FocusTarget::FilterBox => self.keyboard_filter(vk, mods, input, shift),
                FocusTarget::Grid => self.keyboard_grid(vk, mods, input, shift),
            }
        }

        fn keyboard_formula(&mut self, vk: u16, mods: u32, input: u32, shift: bool) -> bool {
            match vk {
                VK_RETURN => {
                    self.state.commit_formula_edit();
                    self.state
                        .workbook
                        .active_sheet_mut()
                        .move_cursor(0, 1, VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_TAB => {
                    self.state.commit_formula_edit();
                    self.state.workbook.active_sheet_mut().move_cursor(
                        if shift { -1 } else { 1 },
                        0,
                        VISIBLE_COLS,
                        VISIBLE_ROWS,
                    );
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_ESCAPE => {
                    self.state.cancel_formula_edit();
                    true
                }
                VK_LEFT => {
                    self.state.formula_caret =
                        prev_char_boundary(&self.state.formula_buf, self.state.formula_caret);
                    true
                }
                VK_RIGHT => {
                    self.state.formula_caret =
                        next_char_boundary(&self.state.formula_buf, self.state.formula_caret);
                    true
                }
                VK_HOME => {
                    self.state.formula_caret = 0;
                    true
                }
                VK_END => {
                    self.state.formula_caret = self.state.formula_buf.len();
                    true
                }
                VK_BACK => {
                    delete_prev_char(&mut self.state.formula_buf, &mut self.state.formula_caret);
                    true
                }
                VK_DELETE => {
                    delete_next_char(&mut self.state.formula_buf, self.state.formula_caret);
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        if self.state.formula_buf.len() + ch.len_utf8() <= FORMULA_MAX_BYTES {
                            insert_char_at(
                                &mut self.state.formula_buf,
                                &mut self.state.formula_caret,
                                ch,
                            );
                            return true;
                        }
                    }
                    false
                }
            }
        }

        fn keyboard_filter(&mut self, vk: u16, mods: u32, input: u32, shift: bool) -> bool {
            match vk {
                VK_RETURN => {
                    self.state.focus = FocusTarget::Grid;
                    self.state.set_status(StatusTone::Info, "Focus: Sheet Grid.");
                    true
                }
                VK_TAB => {
                    if shift {
                        self.state.begin_formula_edit(None);
                        self.state
                            .set_status(StatusTone::Info, "Focus: Formula Bar.");
                    } else {
                        self.state.focus = FocusTarget::Grid;
                        self.state.set_status(StatusTone::Info, "Focus: Sheet Grid.");
                    }
                    true
                }
                VK_ESCAPE => {
                    self.state.clear_filter();
                    true
                }
                VK_LEFT => {
                    let q = &self.state.workbook.active_sheet().filter_query;
                    self.state.filter_caret = prev_char_boundary(q, self.state.filter_caret);
                    true
                }
                VK_RIGHT => {
                    let q = &self.state.workbook.active_sheet().filter_query;
                    self.state.filter_caret = next_char_boundary(q, self.state.filter_caret);
                    true
                }
                VK_HOME => {
                    self.state.filter_caret = 0;
                    true
                }
                VK_END => {
                    self.state.filter_caret = self.state.workbook.active_sheet().filter_query.len();
                    true
                }
                VK_BACK => {
                    let mut q = self.state.workbook.active_sheet().filter_query.clone();
                    delete_prev_char(&mut q, &mut self.state.filter_caret);
                    self.state.workbook.active_sheet_mut().set_filter(q);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_DELETE => {
                    let mut q = self.state.workbook.active_sheet().filter_query.clone();
                    delete_next_char(&mut q, self.state.filter_caret);
                    self.state.workbook.active_sheet_mut().set_filter(q);
                    self.state.sync_formula_from_cursor();
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        let mut q = self.state.workbook.active_sheet().filter_query.clone();
                        if q.len() + ch.len_utf8() <= FILTER_MAX_BYTES {
                            insert_char_at(&mut q, &mut self.state.filter_caret, ch);
                            self.state.workbook.active_sheet_mut().set_filter(q);
                            self.state.sync_formula_from_cursor();
                            return true;
                        }
                    }
                    false
                }
            }
        }

        fn keyboard_grid(&mut self, vk: u16, mods: u32, input: u32, shift: bool) -> bool {
            match vk {
                VK_LEFT => {
                    self.state
                        .workbook
                        .active_sheet_mut()
                        .move_cursor(-1, 0, VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_RIGHT => {
                    self.state
                        .workbook
                        .active_sheet_mut()
                        .move_cursor(1, 0, VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_UP => {
                    self.state
                        .workbook
                        .active_sheet_mut()
                        .move_cursor(0, -1, VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_DOWN => {
                    self.state
                        .workbook
                        .active_sheet_mut()
                        .move_cursor(0, 1, VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_TAB => {
                    self.state.workbook.active_sheet_mut().move_cursor(
                        if shift { -1 } else { 1 },
                        0,
                        VISIBLE_COLS,
                        VISIBLE_ROWS,
                    );
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_PRIOR => {
                    self.state
                        .workbook
                        .active_sheet_mut()
                        .move_cursor(0, -10, VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_NEXT => {
                    self.state
                        .workbook
                        .active_sheet_mut()
                        .move_cursor(0, 10, VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_HOME => {
                    let s = self.state.workbook.active_sheet_mut();
                    s.cursor_col = 0;
                    s.ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_END => {
                    let s = self.state.workbook.active_sheet_mut();
                    let row = s.cursor_row;
                    s.cursor_col = s.last_populated_col(row);
                    s.ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_F2 | VK_RETURN => {
                    self.state.begin_formula_edit(None);
                    let s = self.state.workbook.active_sheet();
                    let addr = CellAddr {
                        col: s.cursor_col,
                        row: s.cursor_row,
                    }
                    .format_a1();
                    self.state
                        .set_status(StatusTone::Info, format!("Editing {addr} in Formula Bar."));
                    true
                }
                VK_DELETE | VK_BACK => {
                    let (c, r) = {
                        let s = self.state.workbook.active_sheet_mut();
                        let (c, r) = (s.cursor_col, s.cursor_row);
                        s.clear_cell(c, r);
                        (c, r)
                    };
                    self.state.sync_formula_from_cursor();
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Cleared {}.", CellAddr { col: c, row: r }.format_a1()),
                    );
                    true
                }
                VK_ESCAPE => {
                    if !self.state.workbook.active_sheet().filter_query.is_empty() {
                        self.state.clear_filter();
                        return true;
                    }
                    if self.state.side_tab == SideTab::Files {
                        self.state.side_tab = SideTab::Inspector;
                        self.state
                            .set_status(StatusTone::Info, "Viewing Inspector panel.");
                        return true;
                    }
                    false
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        self.state.begin_formula_edit(Some(ch));
                        return true;
                    }
                    false
                }
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let title = self.state.window_title();
            let snap = UiSnapshot {
                layout: &self.state.layout,
                workbook: &self.state.workbook,
                active_title: &title,
                window_active: win.active,
                side_tab: self.state.side_tab,
                focus: self.state.focus,
                formula_buf: &self.state.formula_buf,
                formula_caret: self.state.formula_caret,
                filter_caret: self.state.filter_caret,
                files: &self.state.files,
                hover: self.hover,
                pressed: self.pressed,
                status_msg: &self.state.status_msg,
                status_tone: self.state.status_tone,
            };
            {
                let mut surf = client.surface_mut(win);
                ui::paint(&mut surf, font, &snap);
            }
            let _ = client.commit_full(win);
        }
    }

    fn typed_char(vk: u16, mods: u32, input: u32) -> Option<char> {
        match vk {
            0x60..=0x69 => return Some((b'0' + (vk - 0x60) as u8) as char),
            0x6A => return Some('*'),
            0x6B => return Some('+'),
            0x6D => return Some('-'),
            0x6E => return Some('.'),
            0x6F => return Some('/'),
            _ => {}
        }
        if let Some(ch) = key_char(vk, mods, input) {
            if !ch.is_control() {
                return Some(ch);
            }
        }
        let b = vk_to_ascii(vk, mods)?;
        if (0x20..0x7F).contains(&b) {
            Some(b as char)
        } else {
            None
        }
    }

    fn clamp_boundary(s: &str, mut idx: usize) -> usize {
        if idx > s.len() {
            idx = s.len();
        }
        while idx > 0 && !s.is_char_boundary(idx) {
            idx -= 1;
        }
        idx
    }

    fn prev_char_boundary(s: &str, idx: usize) -> usize {
        let idx = clamp_boundary(s, idx);
        if idx == 0 {
            return 0;
        }
        s[..idx]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_char_boundary(s: &str, idx: usize) -> usize {
        let idx = clamp_boundary(s, idx);
        if idx >= s.len() {
            return s.len();
        }
        let mut it = s[idx..].chars();
        if let Some(ch) = it.next() {
            idx + ch.len_utf8()
        } else {
            s.len()
        }
    }

    fn insert_char_at(s: &mut String, caret: &mut usize, ch: char) {
        let pos = clamp_boundary(s, *caret);
        s.insert(pos, ch);
        *caret = pos + ch.len_utf8();
    }

    fn insert_str_at(s: &mut String, caret: &mut usize, add: &str, max_bytes: usize) {
        for ch in add.chars() {
            if ch.is_control() {
                continue;
            }
            if s.len() + ch.len_utf8() > max_bytes {
                break;
            }
            insert_char_at(s, caret, ch);
        }
    }

    fn delete_prev_char(s: &mut String, caret: &mut usize) {
        let pos = clamp_boundary(s, *caret);
        if pos == 0 {
            return;
        }
        let prev = prev_char_boundary(s, pos);
        s.replace_range(prev..pos, "");
        *caret = prev;
    }

    fn delete_next_char(s: &mut String, caret: usize) {
        let pos = clamp_boundary(s, caret);
        if pos >= s.len() {
            return;
        }
        let next = next_char_boundary(s, pos);
        s.replace_range(pos..next, "");
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 16_384)
        else {
            return 1;
        };
        let mut app = App::new();
        let initial_title = app.state.window_title();
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            &initial_title,
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
        let mut last_win_pos = (win.x, win.y);

        loop {
            let mut redraw = false;
            let mut persist_dirty = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.hover = None;
                            app.pressed = None;
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = build_semantic_tree(&app.state);
                        let mut log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("sheetlite"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut app.state, nid, action),
                        );
                        let domain_log = core::mem::replace(&mut app.state.sem_log, log);
                        merge_semantic_log(&mut app.state.sem_log, &domain_log);
                        app.flush_pending_effect(LogActor::Agent);
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            persist_dirty = true;
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let prev_focus = app.state.focus;
                        let prev_status = app.state.status_msg.clone();
                        if app.keyboard(k.vk, k.modifiers, k.input) {
                            if (prev_focus == FocusTarget::FormulaBar && app.state.focus == FocusTarget::Grid)
                                || (prev_focus == FocusTarget::Grid && app.state.status_msg != prev_status)
                            {
                                let msg = app.state.status_msg.clone();
                                app.state.sem_log.log_human(
                                    now_ms(),
                                    NODE_OUT_GRID_SUMMARY,
                                    "key.edit",
                                    "Active Sheet Grid",
                                    &msg,
                                );
                            }
                            app.flush_pending_effect(LogActor::Human);
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => {
                        let editing = app.state.focus == FocusTarget::FormulaBar;
                        let has_filter = !app.state.workbook.active_sheet().filter_query.is_empty();
                        let sheet_count = app.state.workbook.sheets.len();
                        let file_count = app.state.files.len();

                        match p.kind {
                            POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                                if win.close_btn_rect().contains_point(p.x, p.y) {
                                    app.log_exit(&mut client, win.wid, "close_button");
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                let hit = app.state.layout.hit_test(
                                    p.x,
                                    p.y,
                                    app.state.side_tab,
                                    editing,
                                    has_filter,
                                    sheet_count,
                                    file_count,
                                );
                                app.hover = hit;
                                app.pressed = hit;
                                if let Some(h @ (Hit::VScrollTrack | Hit::HScrollTrack)) = hit {
                                    app.handle_scrollbar_click(h, p.x, p.y);
                                } else if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                    app.drag = Some((p.x, p.y));
                                }
                                redraw = true;
                            }
                            POINTER_KIND_MOVE => {
                                if let Some((dx, dy)) = app.drag {
                                    let nx = p.screen_x - dx;
                                    let ny = (p.screen_y - dy).max(0);
                                    if (nx, ny) != (win.x, win.y) {
                                        let _ = client.move_window(&mut win, nx, ny);
                                    }
                                } else {
                                    let hit = app.state.layout.hit_test(
                                        p.x,
                                        p.y,
                                        app.state.side_tab,
                                        editing,
                                        has_filter,
                                        sheet_count,
                                        file_count,
                                    );
                                    if app.hover != hit {
                                        app.hover = hit;
                                        redraw = true;
                                    }
                                }
                            }
                            POINTER_KIND_UP => {
                                if let Some(target) = app.pressed.take() {
                                    let now = app.state.layout.hit_test(
                                        p.x,
                                        p.y,
                                        app.state.side_tab,
                                        editing,
                                        has_filter,
                                        sheet_count,
                                        file_count,
                                    );
                                    app.hover = now;
                                    if now == Some(target) {
                                        app.state.handle_hit(target);
                                        app.log_human_hit(target);
                                        app.flush_pending_effect(LogActor::Human);
                                    }
                                    redraw = true;
                                }
                                app.drag = None;
                            }
                            POINTER_KIND_WHEEL => {
                                if app.state.layout.grid_panel.contains_point(p.x, p.y) {
                                    let s = app.state.workbook.active_sheet_mut();
                                    let max_scroll =
                                        s.visible_rows.len().saturating_sub(VISIBLE_ROWS);
                                    if p.wheel < 0 {
                                        s.scroll_row = (s.scroll_row + 3).min(max_scroll);
                                    } else if p.wheel > 0 {
                                        s.scroll_row = s.scroll_row.saturating_sub(3);
                                    }
                                    let row_pos = s.scroll_row;
                                    app.state.sem_log.log_human(
                                        now_ms(),
                                        NODE_OUT_GRID_SUMMARY,
                                        "wheel.scroll",
                                        "Active Sheet Grid",
                                        &format!("row={row_pos}"),
                                    );
                                    redraw = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            if redraw {
                app.sync_title(&mut client, &win);
                app.draw(&mut client, &mut win, &font);
                app.publish_semantic(&mut client, &win);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                app.publish_semantic(&mut client, &win);
                last_win_pos = (win.x, win.y);
            }
            if persist_dirty && app.state.workbook.any_dirty() {
                if let Ok(bytes) = fs_os::save_workbook(&app.state.workbook) {
                    app.state.sem_log.log_file(
                        now_ms(),
                        LogActor::App,
                        "workbook.autosave",
                        WORKBOOK_PATH,
                        &format!("{}B", bytes),
                    );
                }
            }
            let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = state::SheetState::starter_for_test();
        println!("{}", semantic::schema_json(&state));
    }
}
