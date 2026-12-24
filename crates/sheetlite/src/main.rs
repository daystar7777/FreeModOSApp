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
#[cfg(target_os = "none")]
mod fs_os;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use crate::{
        csv_io::format_bytes,
        engine::{NumberFormat, QuickFormula, SavedFileEntry, Workbook, APPDATA_DIR, COLS},
        formula::{col_to_letters, CellAddr},
        fs_os,
        layout::{
            FocusTarget, Hit, Layout, SideTab, VISIBLE_COLS, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X,
            WIN_Y,
        },
        ui::{self, StatusTone, UiSnapshot},
    };
    use alloc::{format, string::String, vec::Vec};
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    const VK_F2: u16 = 0x71;
    const VK_B: u16 = 0x42;
    const VK_C: u16 = 0x43;
    const VK_F: u16 = 0x46;
    const VK_S: u16 = 0x53;
    const VK_V: u16 = 0x56;
    const VK_Z: u16 = 0x5A;

    struct App {
        layout: Layout,
        workbook: Workbook,
        side_tab: SideTab,
        focus: FocusTarget,
        formula_buf: String,
        formula_caret: usize,
        filter_caret: usize,
        files: Vec<SavedFileEntry>,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        status_msg: String,
        status_tone: StatusTone,
        fx_cycle: usize,
    }

    impl App {
        fn new() -> Self {
            let seeded = fs_os::seed_starter_csvs(false);
            let (workbook, status_msg) = if let Some(saved) = fs_os::load_workbook() {
                (
                    saved,
                    format!("Loaded saved workbook from {APPDATA_DIR}"),
                )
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
                hover: None,
                pressed: None,
                drag: None,
                status_msg,
                status_tone: StatusTone::Ok,
                fx_cycle: 0,
            }
        }

        fn window_title(&self) -> String {
            let s = self.workbook.active_sheet();
            if s.dirty {
                format!("SheetLite — {}*", s.name)
            } else {
                format!("SheetLite — {}", s.name)
            }
        }

        fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
            self.status_tone = tone;
            self.status_msg = msg.into();
        }

        fn sync_formula_from_cursor(&mut self) {
            let s = self.workbook.active_sheet();
            self.formula_buf = s.cell(s.cursor_col, s.cursor_row).raw.clone();
            self.formula_caret = self.formula_buf.len();
        }

        fn begin_formula_edit(&mut self, replace_with: Option<char>) {
            if let Some(ch) = replace_with {
                self.formula_buf.clear();
                self.formula_buf.push(ch);
                self.formula_caret = self.formula_buf.len();
            } else {
                self.sync_formula_from_cursor();
            }
            self.focus = FocusTarget::FormulaBar;
        }

        fn commit_formula_edit(&mut self) -> bool {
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
            let addr = CellAddr { col, row }.format_a1();
            let val = self.workbook.active_sheet().display_text(col, row);
            self.set_status(StatusTone::Ok, format!("Updated {addr} -> {val}"));
            true
        }

        fn cancel_formula_edit(&mut self) {
            self.sync_formula_from_cursor();
            self.focus = FocusTarget::Grid;
            self.set_status(StatusTone::Info, "Edit cancelled.");
        }

        fn save_all(&mut self) {
            self.commit_formula_edit();
            match fs_os::save_workbook(&self.workbook) {
                Ok(bytes) => {
                    for s in &mut self.workbook.sheets {
                        s.dirty = false;
                    }
                    self.files = fs_os::list_spreadsheet_files();
                    self.set_status(
                        StatusTone::Ok,
                        format!("Saved workbook + CSV ({}) to {APPDATA_DIR}", format_bytes(bytes)),
                    );
                }
                Err(e) => {
                    self.set_status(StatusTone::Warn, format!("Save note: {e}"));
                }
            }
        }

        fn export_file(&mut self, delimiter: char, ext: &str) {
            self.commit_formula_edit();
            let (slug, content) = {
                let s = self.workbook.active_sheet();
                (s.slug.clone(), s.export_delimited(delimiter, true))
            };
            match fs_os::export_sheet_file(&slug, ext, &content) {
                Ok((name, bytes)) => {
                    self.files = fs_os::list_spreadsheet_files();
                    self.set_status(
                        StatusTone::Ok,
                        format!("Exported {name} ({}) to {APPDATA_DIR}", format_bytes(bytes)),
                    );
                }
                Err(e) => {
                    self.set_status(StatusTone::Error, format!("Export failed: {e}"));
                }
            }
        }

        fn apply_quick_formula(&mut self, kind: QuickFormula) {
            self.commit_formula_edit();
            let expr = self.workbook.active_sheet().build_quick_formula(kind);
            self.formula_buf = expr;
            self.formula_caret = self.formula_buf.len();
            self.focus = FocusTarget::FormulaBar;
            self.set_status(
                StatusTone::Info,
                format!("Inserted {} — press Enter to apply.", kind.label()),
            );
        }

        fn click(&mut self, hit: Hit, client: &mut GuiClient, win: &mut ShmWindow) {
            match hit {
                Hit::BtnSave => self.save_all(),
                Hit::BtnCsv => self.export_file(',', "csv"),
                Hit::BtnTsv => self.export_file('\t', "tsv"),
                Hit::BtnFiles => {
                    self.side_tab = if self.side_tab == SideTab::Files {
                        SideTab::Inspector
                    } else {
                        self.files = fs_os::list_spreadsheet_files();
                        SideTab::Files
                    };
                }
                Hit::BtnSortAsc => {
                    self.commit_formula_edit();
                    let col = self.workbook.active_sheet().cursor_col;
                    let n = self.workbook.active_sheet_mut().sort_by_column(col, true);
                    self.sync_formula_from_cursor();
                    self.set_status(
                        StatusTone::Info,
                        format!("Sorted {n} rows by Col {} ascending.", col_to_letters(col)),
                    );
                }
                Hit::BtnSortDesc => {
                    self.commit_formula_edit();
                    let col = self.workbook.active_sheet().cursor_col;
                    let n = self.workbook.active_sheet_mut().sort_by_column(col, false);
                    self.sync_formula_from_cursor();
                    self.set_status(
                        StatusTone::Info,
                        format!("Sorted {n} rows by Col {} descending.", col_to_letters(col)),
                    );
                }
                Hit::BtnFormat(fmt) => {
                    self.commit_formula_edit();
                    let s = self.workbook.active_sheet_mut();
                    let (c, r) = (s.cursor_col, s.cursor_row);
                    s.set_format(c, r, fmt, true);
                    self.set_status(
                        StatusTone::Ok,
                        format!(
                            "Formatted {} as {}.",
                            CellAddr { col: c, row: r }.format_a1(),
                            fmt.name()
                        ),
                    );
                }
                Hit::BtnBold => {
                    self.commit_formula_edit();
                    let s = self.workbook.active_sheet_mut();
                    let (c, r) = (s.cursor_col, s.cursor_row);
                    s.toggle_bold(c, r, true);
                    self.set_status(
                        StatusTone::Info,
                        format!("Toggled bold on {}.", CellAddr { col: c, row: r }.format_a1()),
                    );
                }
                Hit::BtnAddRow => {
                    self.commit_formula_edit();
                    if let Some(r) = self.workbook.active_sheet_mut().insert_data_row() {
                        self.workbook
                            .active_sheet_mut()
                            .ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
                        self.sync_formula_from_cursor();
                        self.set_status(StatusTone::Ok, format!("Inserted new row {}.", r + 1));
                    } else {
                        self.set_status(StatusTone::Warn, "Sheet row limit reached (50 rows).");
                    }
                }
                Hit::BtnUndo => {
                    self.focus = FocusTarget::Grid;
                    if self.workbook.active_sheet_mut().undo() {
                        self.sync_formula_from_cursor();
                        self.set_status(StatusTone::Info, "Undid last edit.");
                    } else {
                        self.set_status(StatusTone::Warn, "Nothing to undo.");
                    }
                }
                Hit::FilterInput => {
                    self.commit_formula_edit();
                    self.focus = FocusTarget::FilterBox;
                    self.filter_caret = self.workbook.active_sheet().filter_query.len();
                }
                Hit::FilterClear => {
                    self.workbook.active_sheet_mut().set_filter("");
                    self.filter_caret = 0;
                    self.focus = FocusTarget::Grid;
                    self.set_status(StatusTone::Info, "Cleared row filter.");
                }
                Hit::BtnFx => {
                    let qf = QuickFormula::ALL[self.fx_cycle % QuickFormula::ALL.len()];
                    self.fx_cycle = self.fx_cycle.wrapping_add(1);
                    self.apply_quick_formula(qf);
                }
                Hit::FormulaInput => {
                    if self.focus != FocusTarget::FormulaBar {
                        self.begin_formula_edit(None);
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
                            format!("Selected Column {} (click again to sort).", col_to_letters(col)),
                        );
                    }
                    self.sync_formula_from_cursor();
                    self.focus = FocusTarget::Grid;
                }
                Hit::RowHeader(vr) => {
                    self.commit_formula_edit();
                    let s = self.workbook.active_sheet_mut();
                    let vis_idx = s.scroll_row + vr;
                    if let Some(&row) = s.visible_rows.get(vis_idx) {
                        s.cursor_row = row;
                    }
                    self.sync_formula_from_cursor();
                    self.focus = FocusTarget::Grid;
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
                Hit::VScrollTrack => {}
                Hit::HScrollLeft => {
                    let s = self.workbook.active_sheet_mut();
                    s.scroll_col = s.scroll_col.saturating_sub(1);
                }
                Hit::HScrollRight => {
                    let s = self.workbook.active_sheet_mut();
                    let max_sc = COLS.saturating_sub(VISIBLE_COLS);
                    if s.scroll_col < max_sc {
                        s.scroll_col += 1;
                    }
                }
                Hit::HScrollTrack => {}
                Hit::SideTabInspector => {
                    self.side_tab = SideTab::Inspector;
                }
                Hit::SideTabFiles => {
                    self.files = fs_os::list_spreadsheet_files();
                    self.side_tab = SideTab::Files;
                }
                Hit::QuickFormula(qf) => {
                    self.apply_quick_formula(qf);
                }
                Hit::BtnFileRefresh => {
                    self.files = fs_os::list_spreadsheet_files();
                    self.set_status(
                        StatusTone::Info,
                        format!("Found {} CSV/TSV files.", self.files.len()),
                    );
                }
                Hit::BtnNewSheet | Hit::SheetAdd => {
                    self.commit_formula_edit();
                    if let Some(idx) = self.workbook.add_blank_sheet() {
                        self.sync_formula_from_cursor();
                        self.focus = FocusTarget::Grid;
                        let title = self.window_title();
                        let _ = client.set_title(win.wid, &title);
                        self.set_status(
                            StatusTone::Ok,
                            format!("Created blank sheet '{}'.", self.workbook.sheets[idx].name),
                        );
                    } else {
                        self.set_status(StatusTone::Warn, "Maximum 6 sheets open.");
                    }
                }
                Hit::BtnFileReset => {
                    let n = fs_os::seed_starter_csvs(true);
                    self.workbook = Workbook::starter();
                    self.files = fs_os::list_spreadsheet_files();
                    self.sync_formula_from_cursor();
                    self.focus = FocusTarget::Grid;
                    let title = self.window_title();
                    let _ = client.set_title(win.wid, &title);
                    self.set_status(
                        StatusTone::Ok,
                        format!("Restored 3 starter sheets ({n} CSV files refreshed)."),
                    );
                }
                Hit::FileRow(i) => {
                    if let Some(entry) = self.files.get(i).cloned() {
                        self.commit_formula_edit();
                        if let Some(text) = fs_os::read_file_text(&entry.path) {
                            let idx = self.workbook.open_delimited(&entry.name, &text);
                            self.sync_formula_from_cursor();
                            self.focus = FocusTarget::Grid;
                            self.side_tab = SideTab::Inspector;
                            let title = self.window_title();
                            let _ = client.set_title(win.wid, &title);
                            self.set_status(
                                StatusTone::Ok,
                                format!(
                                    "Opened {} ({} rows).",
                                    entry.name,
                                    self.workbook.sheets[idx].populated_row_count()
                                ),
                            );
                        } else {
                            self.set_status(
                                StatusTone::Error,
                                format!("Could not read {}.", entry.name),
                            );
                        }
                    }
                }
                Hit::SheetTab(idx) => {
                    self.commit_formula_edit();
                    if self.workbook.select_sheet(idx) {
                        self.sync_formula_from_cursor();
                        self.focus = FocusTarget::Grid;
                        let title = self.window_title();
                        let _ = client.set_title(win.wid, &title);
                        self.set_status(
                            StatusTone::Info,
                            format!("Switched to sheet '{}'.", self.workbook.active_sheet().name),
                        );
                    }
                }
            }
        }

        fn handle_scrollbar_click(&mut self, hit: Hit, px: i32, py: i32) {
            match hit {
                Hit::VScrollTrack => {
                    let track = self.layout.vscroll_track;
                    let s = self.workbook.active_sheet_mut();
                    let max_scroll = s.visible_rows.len().saturating_sub(VISIBLE_ROWS);
                    if max_scroll > 0 && track.height() > 1 {
                        let rel = (py - track.top).clamp(0, track.height() - 1);
                        s.scroll_row = ((rel as usize) * max_scroll) / (track.height() as usize - 1);
                    }
                }
                Hit::HScrollTrack => {
                    let track = self.layout.hscroll_track;
                    let s = self.workbook.active_sheet_mut();
                    let max_sc = COLS.saturating_sub(VISIBLE_COLS);
                    if max_sc > 0 && track.width() > 1 {
                        let rel = (px - track.left).clamp(0, track.width() - 1);
                        s.scroll_col = ((rel as usize) * max_sc) / (track.width() as usize - 1);
                    }
                }
                _ => {}
            }
        }

        fn keyboard(
            &mut self,
            vk: u16,
            mods: u32,
            input: u32,
            client: &mut GuiClient,
            win: &mut ShmWindow,
        ) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            // Alt+1..6 switches sheet tabs
            if alt && (0x31..=0x36).contains(&vk) {
                let idx = (vk - 0x31) as usize;
                self.commit_formula_edit();
                if self.workbook.select_sheet(idx) {
                    self.sync_formula_from_cursor();
                    self.focus = FocusTarget::Grid;
                    let title = self.window_title();
                    let _ = client.set_title(win.wid, &title);
                    self.set_status(
                        StatusTone::Info,
                        format!("Switched to sheet '{}'.", self.workbook.active_sheet().name),
                    );
                    return true;
                }
                return false;
            }

            // Global Ctrl shortcuts
            if ctrl {
                match vk {
                    VK_S => {
                        self.save_all();
                        return true;
                    }
                    VK_Z => {
                        self.focus = FocusTarget::Grid;
                        if self.workbook.active_sheet_mut().undo() {
                            self.sync_formula_from_cursor();
                            self.set_status(StatusTone::Info, "Undid last edit.");
                        }
                        return true;
                    }
                    VK_F => {
                        self.commit_formula_edit();
                        self.focus = FocusTarget::FilterBox;
                        self.filter_caret = self.workbook.active_sheet().filter_query.len();
                        return true;
                    }
                    VK_B => {
                        self.commit_formula_edit();
                        let s = self.workbook.active_sheet_mut();
                        let (c, r) = (s.cursor_col, s.cursor_row);
                        s.toggle_bold(c, r, true);
                        return true;
                    }
                    VK_C => {
                        let s = self.workbook.active_sheet();
                        let raw = s.cell(s.cursor_col, s.cursor_row).raw.clone();
                        let payload = if raw.is_empty() {
                            s.display_text(s.cursor_col, s.cursor_row)
                        } else {
                            raw
                        };
                        let _ = clipboard::fs_set_text(&payload);
                        self.set_status(
                            StatusTone::Info,
                            format!(
                                "Copied {} to clipboard.",
                                CellAddr {
                                    col: s.cursor_col,
                                    row: s.cursor_row
                                }
                                .format_a1()
                            ),
                        );
                        return true;
                    }
                    VK_V => {
                        if let Some(clip) = clipboard::fs_get_text() {
                            let first_line = clip.lines().next().unwrap_or("").trim_end_matches('\r');
                            if self.focus == FocusTarget::FormulaBar {
                                insert_str_at(&mut self.formula_buf, &mut self.formula_caret, first_line);
                            } else if self.focus == FocusTarget::FilterBox {
                                let mut q = self.workbook.active_sheet().filter_query.clone();
                                insert_str_at(&mut q, &mut self.filter_caret, first_line);
                                self.workbook.active_sheet_mut().set_filter(q);
                            } else {
                                let s = self.workbook.active_sheet_mut();
                                let (c, r) = (s.cursor_col, s.cursor_row);
                                s.set_raw(c, r, first_line, true);
                                self.sync_formula_from_cursor();
                                self.set_status(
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
                        self.commit_formula_edit();
                        let s = self.workbook.active_sheet_mut();
                        let (c, r) = (s.cursor_col, s.cursor_row);
                        s.set_format(c, r, fmt, true);
                        self.set_status(StatusTone::Ok, format!("Format set to {}.", fmt.name()));
                        return true;
                    }
                    _ => return false,
                }
            }

            match self.focus {
                FocusTarget::FormulaBar => self.keyboard_formula(vk, mods, input, shift),
                FocusTarget::FilterBox => self.keyboard_filter(vk, mods, input),
                FocusTarget::Grid => self.keyboard_grid(vk, mods, input, shift),
            }
        }

        fn keyboard_formula(&mut self, vk: u16, mods: u32, input: u32, shift: bool) -> bool {
            match vk {
                VK_RETURN => {
                    self.commit_formula_edit();
                    self.workbook
                        .active_sheet_mut()
                        .move_cursor(0, 1, VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_TAB => {
                    self.commit_formula_edit();
                    self.workbook.active_sheet_mut().move_cursor(
                        if shift { -1 } else { 1 },
                        0,
                        VISIBLE_COLS,
                        VISIBLE_ROWS,
                    );
                    self.sync_formula_from_cursor();
                    true
                }
                VK_ESCAPE => {
                    self.cancel_formula_edit();
                    true
                }
                VK_LEFT => {
                    self.formula_caret = prev_char_boundary(&self.formula_buf, self.formula_caret);
                    true
                }
                VK_RIGHT => {
                    self.formula_caret = next_char_boundary(&self.formula_buf, self.formula_caret);
                    true
                }
                VK_HOME => {
                    self.formula_caret = 0;
                    true
                }
                VK_END => {
                    self.formula_caret = self.formula_buf.len();
                    true
                }
                VK_BACK => {
                    delete_prev_char(&mut self.formula_buf, &mut self.formula_caret);
                    true
                }
                VK_DELETE => {
                    delete_next_char(&mut self.formula_buf, self.formula_caret);
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        if self.formula_buf.len() < 160 {
                            insert_char_at(&mut self.formula_buf, &mut self.formula_caret, ch);
                            return true;
                        }
                    }
                    false
                }
            }
        }

        fn keyboard_filter(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            match vk {
                VK_RETURN => {
                    self.focus = FocusTarget::Grid;
                    true
                }
                VK_ESCAPE => {
                    self.workbook.active_sheet_mut().set_filter("");
                    self.filter_caret = 0;
                    self.focus = FocusTarget::Grid;
                    self.set_status(StatusTone::Info, "Cleared row filter.");
                    true
                }
                VK_LEFT => {
                    let q = &self.workbook.active_sheet().filter_query;
                    self.filter_caret = prev_char_boundary(q, self.filter_caret);
                    true
                }
                VK_RIGHT => {
                    let q = &self.workbook.active_sheet().filter_query;
                    self.filter_caret = next_char_boundary(q, self.filter_caret);
                    true
                }
                VK_HOME => {
                    self.filter_caret = 0;
                    true
                }
                VK_END => {
                    self.filter_caret = self.workbook.active_sheet().filter_query.len();
                    true
                }
                VK_BACK => {
                    let mut q = self.workbook.active_sheet().filter_query.clone();
                    delete_prev_char(&mut q, &mut self.filter_caret);
                    self.workbook.active_sheet_mut().set_filter(q);
                    true
                }
                VK_DELETE => {
                    let mut q = self.workbook.active_sheet().filter_query.clone();
                    delete_next_char(&mut q, self.filter_caret);
                    self.workbook.active_sheet_mut().set_filter(q);
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        let mut q = self.workbook.active_sheet().filter_query.clone();
                        if q.len() < 48 {
                            insert_char_at(&mut q, &mut self.filter_caret, ch);
                            self.workbook.active_sheet_mut().set_filter(q);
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
                    self.workbook
                        .active_sheet_mut()
                        .move_cursor(-1, 0, VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_RIGHT => {
                    self.workbook
                        .active_sheet_mut()
                        .move_cursor(1, 0, VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_UP => {
                    self.workbook
                        .active_sheet_mut()
                        .move_cursor(0, -1, VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_DOWN => {
                    self.workbook
                        .active_sheet_mut()
                        .move_cursor(0, 1, VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_TAB => {
                    self.workbook.active_sheet_mut().move_cursor(
                        if shift { -1 } else { 1 },
                        0,
                        VISIBLE_COLS,
                        VISIBLE_ROWS,
                    );
                    self.sync_formula_from_cursor();
                    true
                }
                VK_PRIOR => {
                    self.workbook
                        .active_sheet_mut()
                        .move_cursor(0, -10, VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_NEXT => {
                    self.workbook
                        .active_sheet_mut()
                        .move_cursor(0, 10, VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_HOME => {
                    let s = self.workbook.active_sheet_mut();
                    s.cursor_col = 0;
                    s.ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_END => {
                    let s = self.workbook.active_sheet_mut();
                    s.cursor_col = 5;
                    s.ensure_cursor_visible(VISIBLE_COLS, VISIBLE_ROWS);
                    self.sync_formula_from_cursor();
                    true
                }
                VK_F2 | VK_RETURN => {
                    self.begin_formula_edit(None);
                    true
                }
                VK_DELETE | VK_BACK => {
                    let (c, r) = {
                        let s = self.workbook.active_sheet_mut();
                        let (c, r) = (s.cursor_col, s.cursor_row);
                        s.clear_cell(c, r);
                        (c, r)
                    };
                    self.sync_formula_from_cursor();
                    self.set_status(
                        StatusTone::Info,
                        format!("Cleared {}.", CellAddr { col: c, row: r }.format_a1()),
                    );
                    true
                }
                VK_ESCAPE => {
                    if !self.workbook.active_sheet().filter_query.is_empty() {
                        self.workbook.active_sheet_mut().set_filter("");
                        self.filter_caret = 0;
                        self.set_status(StatusTone::Info, "Cleared row filter.");
                        return true;
                    }
                    false
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        self.begin_formula_edit(Some(ch));
                        return true;
                    }
                    false
                }
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let title = self.window_title();
            let snap = UiSnapshot {
                layout: &self.layout,
                workbook: &self.workbook,
                active_title: &title,
                window_active: win.active,
                side_tab: self.side_tab,
                focus: self.focus,
                formula_buf: &self.formula_buf,
                formula_caret: self.formula_caret,
                filter_caret: self.filter_caret,
                files: &self.files,
                hover: self.hover,
                pressed: self.pressed,
                status_msg: &self.status_msg,
                status_tone: self.status_tone,
            };
            {
                let mut surf = client.surface_mut(win);
                ui::paint(&mut surf, font, &snap);
            }
            let _ = client.commit_full(win);
        }
    }

    fn typed_char(vk: u16, mods: u32, input: u32) -> Option<char> {
        // Numpad digits & operators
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

    fn insert_str_at(s: &mut String, caret: &mut usize, add: &str) {
        let pos = clamp_boundary(s, *caret);
        s.insert_str(pos, add);
        *caret = pos + add.len();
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
        let initial_title = app.window_title();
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

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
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
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        redraw |= app.keyboard(k.vk, k.modifiers, k.input, &mut client, &mut win);
                    }
                    UiEvent::Pointer(p) => {
                        let editing = app.focus == FocusTarget::FormulaBar;
                        let has_filter = !app.workbook.active_sheet().filter_query.is_empty();
                        let sheet_count = app.workbook.sheets.len();
                        let file_count = app.files.len();

                        match p.kind {
                            POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                                if win.close_btn_rect().contains_point(p.x, p.y) {
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                let hit = app.layout.hit_test(
                                    p.x,
                                    p.y,
                                    app.side_tab,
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
                                    let hit = app.layout.hit_test(
                                        p.x,
                                        p.y,
                                        app.side_tab,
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
                                    let now = app.layout.hit_test(
                                        p.x,
                                        p.y,
                                        app.side_tab,
                                        editing,
                                        has_filter,
                                        sheet_count,
                                        file_count,
                                    );
                                    app.hover = now;
                                    if now == Some(target) {
                                        app.click(target, &mut client, &mut win);
                                    }
                                    redraw = true;
                                }
                                app.drag = None;
                            }
                            POINTER_KIND_WHEEL => {
                                if app.layout.grid_panel.contains_point(p.x, p.y) {
                                    let s = app.workbook.active_sheet_mut();
                                    let max_scroll = s.visible_rows.len().saturating_sub(VISIBLE_ROWS);
                                    if p.wheel < 0 {
                                        s.scroll_row = (s.scroll_row + 3).min(max_scroll);
                                    } else if p.wheel > 0 {
                                        s.scroll_row = s.scroll_row.saturating_sub(3);
                                    }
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
                app.draw(&mut client, &mut win, &font);
            }
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
