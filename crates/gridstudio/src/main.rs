//! GridStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! Excel-compatible `.xlsx` multi-sheet spreadsheet, 70+ formula engine & live chart studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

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
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod xlsx;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::Workbook,
        formula::CellAddr,
        layout::{FocusTarget, Hit, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y},
        semantic::{
            build_semantic_tree, handle_semantic_act, merge_semantic_log, NID_APP_CTL,
            NID_BTN_ADD_COL, NID_BTN_ADD_ROW, NID_BTN_ADD_SHEET, NID_BTN_ALIGN, NID_BTN_AUTOSUM,
            NID_BTN_BOLD, NID_BTN_CHART_MODE, NID_BTN_DEL_SHEET, NID_BTN_EXPORT_CSV,
            NID_BTN_EXPORT_PDF, NID_BTN_FORMAT, NID_BTN_NEW, NID_BTN_OPEN, NID_BTN_REDO,
            NID_BTN_SAVE_XLSX, NID_BTN_SORT_ASC, NID_BTN_SORT_DESC, NID_BTN_UNDO, NID_CHART_BAR,
            NID_CHART_LINE, NID_CHART_PIE, NID_DOCUMENT, NID_FILE_REFRESH, NID_FILE_ROW_BASE,
            NID_FILTER_INPUT, NID_FORMULA_INPUT, NID_HSCROLL, NID_PATH_INPUT, NID_SHEET_TAB_BASE,
            NID_SIDE_TAB_CHART, NID_SIDE_TAB_FILES, NID_VSCROLL,
        },
        state::{
            list_spreadsheet_files, AppEffect, GridState, StatusTone, FILTER_MAX_BYTES,
            FORMULA_MAX_BYTES, PATH_MAX_BYTES,
        },
        ui::{self, RenderState},
    };

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    const VK_F2: u16 = 0x71;
    const VK_B: u16 = 0x42;
    const VK_C: u16 = 0x43;
    const VK_F: u16 = 0x46;
    const VK_N: u16 = 0x4E;
    const VK_S: u16 = 0x53;
    const VK_V: u16 = 0x56;
    const VK_Y: u16 = 0x59;
    const VK_Z: u16 = 0x5A;
    const VK_OEM_PLUS: u16 = 0xBB;

    struct App {
        state: GridState,
        fs: NativeFs,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
        last_title: String,
    }

    impl App {
        fn new() -> Self {
            let ts = now_ms();
            let fs = NativeFs::new();
            let files = list_spreadsheet_files(&fs);
            let wb = Workbook::starter();
            let state = GridState::new_at(
                wb,
                files,
                format!(
                    "Ready — 3 starter sheets ({} Excel formulas, OOXML .xlsx, Live Charts)",
                    crate::formula::SUPPORTED_FUNCTIONS.len()
                ),
                ts,
            );
            let last_title = state.window_title();
            Self {
                state,
                fs,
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
                "gridstudio",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn log_human_hit(&mut self, hit: Hit, ts: u64) {
            let (nid, verb, target) = match hit {
                Hit::BtnNew => (NID_BTN_NEW, "click", "New Workbook"),
                Hit::BtnOpen => (NID_BTN_OPEN, "click", "Open /home"),
                Hit::BtnSaveXlsx => (NID_BTN_SAVE_XLSX, "click", "Save XLSX"),
                Hit::BtnExportCsv => (NID_BTN_EXPORT_CSV, "click", "Export CSV"),
                Hit::BtnExportPdf => (NID_BTN_EXPORT_PDF, "click", "Export PDF"),
                Hit::BtnAutoSum => (NID_BTN_AUTOSUM, "click", "AutoSum"),
                Hit::BtnBold => (NID_BTN_BOLD, "toggle", "Bold"),
                Hit::BtnFormat => (NID_BTN_FORMAT, "click", "Format"),
                Hit::BtnAlign => (NID_BTN_ALIGN, "click", "Align"),
                Hit::BtnSortAsc => (NID_BTN_SORT_ASC, "click", "Sort A-Z"),
                Hit::BtnSortDesc => (NID_BTN_SORT_DESC, "click", "Sort Z-A"),
                Hit::BtnAddRow => (NID_BTN_ADD_ROW, "click", "Add Row"),
                Hit::BtnAddCol => (NID_BTN_ADD_COL, "click", "Add Column"),
                Hit::BtnChartMode => (NID_BTN_CHART_MODE, "toggle", "Chart Mode"),
                Hit::BtnUndo => (NID_BTN_UNDO, "click", "Undo"),
                Hit::BtnRedo => (NID_BTN_REDO, "click", "Redo"),
                Hit::FormulaInput => (NID_FORMULA_INPUT, "focus", "Formula"),
                Hit::FilterInput => (NID_FILTER_INPUT, "focus", "Filter Search"),
                Hit::PathInput => (NID_PATH_INPUT, "focus", "Filename"),
                Hit::GridCell { .. } => {
                    let s = self.state.workbook.active_sheet();
                    let a1 = CellAddr {
                        col: s.cursor_col,
                        row: s.cursor_row,
                    }
                    .format_a1();
                    self.state.sem_log.log_human(ts, NID_DOCUMENT, "cell.select", &a1, "click");
                    return;
                }
                Hit::ColHeader(_) => (NID_DOCUMENT, "col.select", "Grid Column"),
                Hit::VScrollTrack => (NID_VSCROLL, "scroll", "Vertical Scroll"),
                Hit::HScrollTrack => (NID_HSCROLL, "scroll", "Horizontal Scroll"),
                Hit::SideTabChart => (NID_SIDE_TAB_CHART, "select", "Chart Panel"),
                Hit::SideTabFiles => (NID_SIDE_TAB_FILES, "select", "Files Panel"),
                Hit::ChartTypeBar => (NID_CHART_BAR, "select", "Bar Chart"),
                Hit::ChartTypeLine => (NID_CHART_LINE, "select", "Line Chart"),
                Hit::ChartTypePie => (NID_CHART_PIE, "select", "Pie Chart"),
                Hit::FileRefresh => (NID_FILE_REFRESH, "click", "Refresh Files"),
                Hit::FileRow(i) => (NID_FILE_ROW_BASE + i as u32, "open", "File Row"),
                Hit::SheetTab(i) => (NID_SHEET_TAB_BASE + i as u32, "select", "Sheet Tab"),
                Hit::BtnAddSheet => (NID_BTN_ADD_SHEET, "click", "Add Sheet"),
                Hit::BtnDelSheet => (NID_BTN_DEL_SHEET, "click", "Delete Sheet"),
            };
            self.state
                .sem_log
                .log_human(ts, nid, verb, target, &self.state.status_msg.clone());
        }

        fn flush_effects(&mut self) {
            self.state.set_clock_ms(now_ms());
            self.state.execute_effect(&mut self.fs);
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

        fn handle_scrollbar(&mut self, hit: Hit, px: i32, py: i32) {
            let ts = now_ms();
            let vc = self.state.layout.visible_cols;
            match hit {
                Hit::VScrollTrack => {
                    let tr = self.state.layout.vscroll_track;
                    let s = self.state.workbook.active_sheet_mut();
                    let max_s = s.rows.saturating_sub(VISIBLE_ROWS);
                    if max_s > 0 && tr.height() > 1 {
                        let rel = (py - tr.top).clamp(0, tr.height() - 1) as usize;
                        s.scroll_row = (rel * max_s) / (tr.height() as usize - 1);
                        let row = s.scroll_row + 1;
                        self.state.sem_log.log_human(
                            ts,
                            NID_VSCROLL,
                            "scroll.v",
                            "Vertical Scroll",
                            &format!("row={row}"),
                        );
                    }
                }
                Hit::HScrollTrack => {
                    let tr = self.state.layout.hscroll_track;
                    let s = self.state.workbook.active_sheet_mut();
                    let max_s = s.cols.saturating_sub(vc);
                    if max_s > 0 && tr.width() > 1 {
                        let rel = (px - tr.left).clamp(0, tr.width() - 1) as usize;
                        s.scroll_col = (rel * max_s) / (tr.width() as usize - 1);
                        let col = s.scroll_col;
                        self.state.sem_log.log_human(
                            ts,
                            NID_HSCROLL,
                            "scroll.h",
                            "Horizontal Scroll",
                            &format!("col={col}"),
                        );
                    }
                }
                _ => {}
            }
        }

        fn keyboard(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ts = now_ms();
            self.state.set_clock_ms(ts);
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            // Alt+= triggers AutoSum
            if alt && vk == VK_OEM_PLUS {
                self.state.handle_hit(Hit::BtnAutoSum);
                self.state
                    .sem_log
                    .log_human(ts, NID_BTN_AUTOSUM, "shortcut", "Alt+=", "AutoSum");
                return true;
            }
            // Alt+1..6 switches sheets
            if alt && (0x31..=0x36).contains(&vk) {
                let idx = (vk - 0x31) as usize;
                let ok = self.state.select_sheet(idx);
                if ok {
                    self.state.sem_log.log_human(
                        ts,
                        NID_SHEET_TAB_BASE + idx as u32,
                        "shortcut",
                        "Alt+N",
                        &format!("sheet={idx}"),
                    );
                }
                return ok;
            }

            if ctrl {
                match vk {
                    VK_S => {
                        self.state.queue_effect_as(AppEffect::SaveXlsx, LogActor::Human);
                        self.state
                            .sem_log
                            .log_human(ts, NID_BTN_SAVE_XLSX, "shortcut", "Ctrl+S", "Save XLSX");
                        return true;
                    }
                    VK_Z => {
                        if shift {
                            self.state.handle_hit(Hit::BtnRedo);
                            self.state.sem_log.log_human(
                                ts,
                                NID_BTN_REDO,
                                "shortcut",
                                "Ctrl+Shift+Z",
                                "Redo",
                            );
                        } else {
                            self.state.handle_hit(Hit::BtnUndo);
                            self.state
                                .sem_log
                                .log_human(ts, NID_BTN_UNDO, "shortcut", "Ctrl+Z", "Undo");
                        }
                        return true;
                    }
                    VK_Y => {
                        self.state.handle_hit(Hit::BtnRedo);
                        self.state
                            .sem_log
                            .log_human(ts, NID_BTN_REDO, "shortcut", "Ctrl+Y", "Redo");
                        return true;
                    }
                    VK_B => {
                        self.state.handle_hit(Hit::BtnBold);
                        self.state
                            .sem_log
                            .log_human(ts, NID_BTN_BOLD, "shortcut", "Ctrl+B", "Bold");
                        return true;
                    }
                    VK_F => {
                        self.state.handle_hit(Hit::FilterInput);
                        self.state.sem_log.log_human(
                            ts,
                            NID_FILTER_INPUT,
                            "shortcut",
                            "Ctrl+F",
                            "Filter",
                        );
                        return true;
                    }
                    VK_N => {
                        self.state.handle_hit(Hit::BtnAddSheet);
                        self.state.sem_log.log_human(
                            ts,
                            NID_BTN_ADD_SHEET,
                            "shortcut",
                            "Ctrl+N",
                            "Add Sheet",
                        );
                        return true;
                    }
                    VK_C => {
                        let text = match self.state.focus {
                            FocusTarget::FormulaBar => self.state.formula_buf.clone(),
                            FocusTarget::FilterBar => self.state.filter_query.clone(),
                            FocusTarget::FilePathBar => self.state.path_buf.clone(),
                            FocusTarget::Grid => {
                                let s = self.state.workbook.active_sheet();
                                let raw = s.raw_at(s.cursor_col, s.cursor_row);
                                if raw.is_empty() {
                                    s.display_at(s.cursor_col, s.cursor_row)
                                } else {
                                    String::from(raw)
                                }
                            }
                        };
                        let _ = clipboard::fs_set_text(&text);
                        self.state.set_status(StatusTone::Info, "Copied to clipboard.");
                        return true;
                    }
                    VK_V => {
                        if let Some(clip) = clipboard::fs_get_text() {
                            let line = clip.lines().next().unwrap_or("").trim_end_matches('\r');
                            match self.state.focus {
                                FocusTarget::FormulaBar => {
                                    insert_str_at(
                                        &mut self.state.formula_buf,
                                        &mut self.state.formula_caret,
                                        line,
                                        FORMULA_MAX_BYTES,
                                    );
                                }
                                FocusTarget::FilterBar => {
                                    let mut q = self.state.filter_query.clone();
                                    insert_str_at(&mut q, &mut self.state.filter_caret, line, FILTER_MAX_BYTES);
                                    self.state.set_filter(q);
                                }
                                FocusTarget::FilePathBar => {
                                    insert_str_at(
                                        &mut self.state.path_buf,
                                        &mut self.state.path_caret,
                                        line,
                                        PATH_MAX_BYTES,
                                    );
                                }
                                FocusTarget::Grid => {
                                    let (c, r) = {
                                        let s = self.state.workbook.active_sheet();
                                        (s.cursor_col, s.cursor_row)
                                    };
                                    self.state.set_cell_direct(c, r, line);
                                }
                            }
                            return true;
                        }
                        return false;
                    }
                    _ => return false,
                }
            }

            match self.state.focus {
                FocusTarget::FormulaBar => self.key_formula(vk, mods, input, shift),
                FocusTarget::FilterBar => self.key_filter(vk, mods, input),
                FocusTarget::FilePathBar => self.key_path(vk, mods, input),
                FocusTarget::Grid => self.key_grid(vk, mods, input, shift),
            }
        }

        fn key_formula(&mut self, vk: u16, mods: u32, input: u32, shift: bool) -> bool {
            let vc = self.state.layout.visible_cols;
            let ts = now_ms();
            match vk {
                VK_RETURN => {
                    let edited = self.state.formula_buf.clone();
                    self.state.commit_formula_edit();
                    self.state
                        .sem_log
                        .log_human(ts, NID_FORMULA_INPUT, "formula.commit", "Formula", &edited);
                    self.state.workbook.active_sheet_mut().move_cursor(0, 1, vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_TAB => {
                    let edited = self.state.formula_buf.clone();
                    self.state.commit_formula_edit();
                    self.state
                        .sem_log
                        .log_human(ts, NID_FORMULA_INPUT, "formula.commit", "Formula", &edited);
                    self.state.workbook.active_sheet_mut().move_cursor(
                        if shift { -1 } else { 1 },
                        0,
                        vc,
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
                    self.state.formula_caret = prev_boundary(&self.state.formula_buf, self.state.formula_caret);
                    true
                }
                VK_RIGHT => {
                    self.state.formula_caret = next_boundary(&self.state.formula_buf, self.state.formula_caret);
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
                    del_prev(&mut self.state.formula_buf, &mut self.state.formula_caret);
                    true
                }
                VK_DELETE => {
                    del_next(&mut self.state.formula_buf, self.state.formula_caret);
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        if self.state.formula_buf.len() + ch.len_utf8() <= FORMULA_MAX_BYTES {
                            insert_char(&mut self.state.formula_buf, &mut self.state.formula_caret, ch);
                            return true;
                        }
                    }
                    false
                }
            }
        }

        fn key_filter(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            match vk {
                VK_RETURN => {
                    self.state.focus = FocusTarget::Grid;
                    true
                }
                VK_ESCAPE => {
                    self.state.set_filter(String::new());
                    self.state.focus = FocusTarget::Grid;
                    true
                }
                VK_LEFT => {
                    self.state.filter_caret = prev_boundary(&self.state.filter_query, self.state.filter_caret);
                    true
                }
                VK_RIGHT => {
                    self.state.filter_caret = next_boundary(&self.state.filter_query, self.state.filter_caret);
                    true
                }
                VK_BACK => {
                    let mut q = self.state.filter_query.clone();
                    del_prev(&mut q, &mut self.state.filter_caret);
                    self.state.set_filter(q);
                    true
                }
                VK_DELETE => {
                    let mut q = self.state.filter_query.clone();
                    del_next(&mut q, self.state.filter_caret);
                    self.state.set_filter(q);
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        let mut q = self.state.filter_query.clone();
                        if q.len() + ch.len_utf8() <= FILTER_MAX_BYTES {
                            insert_char(&mut q, &mut self.state.filter_caret, ch);
                            self.state.set_filter(q);
                            return true;
                        }
                    }
                    false
                }
            }
        }

        fn key_path(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            match vk {
                VK_RETURN => {
                    self.state.focus = FocusTarget::Grid;
                    self.state.queue_effect(AppEffect::SaveXlsx);
                    true
                }
                VK_ESCAPE => {
                    self.state.focus = FocusTarget::Grid;
                    true
                }
                VK_LEFT => {
                    self.state.path_caret = prev_boundary(&self.state.path_buf, self.state.path_caret);
                    true
                }
                VK_RIGHT => {
                    self.state.path_caret = next_boundary(&self.state.path_buf, self.state.path_caret);
                    true
                }
                VK_BACK => {
                    del_prev(&mut self.state.path_buf, &mut self.state.path_caret);
                    true
                }
                VK_DELETE => {
                    del_next(&mut self.state.path_buf, self.state.path_caret);
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        if self.state.path_buf.len() + ch.len_utf8() <= PATH_MAX_BYTES {
                            insert_char(&mut self.state.path_buf, &mut self.state.path_caret, ch);
                            return true;
                        }
                    }
                    false
                }
            }
        }

        fn key_grid(&mut self, vk: u16, mods: u32, input: u32, shift: bool) -> bool {
            let vc = self.state.layout.visible_cols;
            match vk {
                VK_LEFT => {
                    self.state.workbook.active_sheet_mut().move_cursor(-1, 0, vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_RIGHT => {
                    self.state.workbook.active_sheet_mut().move_cursor(1, 0, vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_UP => {
                    self.state.workbook.active_sheet_mut().move_cursor(0, -1, vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_DOWN => {
                    self.state.workbook.active_sheet_mut().move_cursor(0, 1, vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_TAB => {
                    self.state.workbook.active_sheet_mut().move_cursor(
                        if shift { -1 } else { 1 },
                        0,
                        vc,
                        VISIBLE_ROWS,
                    );
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_PRIOR => {
                    self.state.workbook.active_sheet_mut().move_cursor(0, -10, vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_NEXT => {
                    self.state.workbook.active_sheet_mut().move_cursor(0, 10, vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_HOME => {
                    let s = self.state.workbook.active_sheet_mut();
                    s.cursor_col = 0;
                    s.ensure_cursor_visible(vc, VISIBLE_ROWS);
                    self.state.sync_formula_from_cursor();
                    true
                }
                VK_END => {
                    let s = self.state.workbook.active_sheet_mut();
                    let (_, uc) = s.used_bounds();
                    s.cursor_col = uc.saturating_sub(1);
                    s.ensure_cursor_visible(vc, VISIBLE_ROWS);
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
                    self.state.workbook.clear_active_cell();
                    self.state.sync_formula_from_cursor();
                    self.state.set_status(StatusTone::Info, "Cleared cell.");
                    true
                }
                VK_ESCAPE => {
                    if !self.state.filter_query.is_empty() {
                        self.state.set_filter(String::new());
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
            let rs = RenderState {
                state: &self.state,
                title: &title,
                active: win.active,
                hover: self.hover,
                pressed: self.pressed,
            };
            {
                let mut surf = client.surface_mut(win);
                ui::paint(&mut surf, font, &rs);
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

    fn prev_boundary(s: &str, idx: usize) -> usize {
        let pos = clamp_boundary(s, idx);
        if pos == 0 {
            0
        } else {
            s[..pos].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
        }
    }

    fn next_boundary(s: &str, idx: usize) -> usize {
        let pos = clamp_boundary(s, idx);
        if pos >= s.len() {
            s.len()
        } else {
            pos + s[pos..].chars().next().map(char::len_utf8).unwrap_or(0)
        }
    }

    fn insert_char(s: &mut String, caret: &mut usize, ch: char) {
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
            insert_char(s, caret, ch);
        }
    }

    fn del_prev(s: &mut String, caret: &mut usize) {
        let pos = clamp_boundary(s, *caret);
        if pos == 0 {
            return;
        }
        let prev = prev_boundary(s, pos);
        s.replace_range(prev..pos, "");
        *caret = prev;
    }

    fn del_next(s: &mut String, caret: usize) {
        let pos = clamp_boundary(s, caret);
        if pos >= s.len() {
            return;
        }
        let next = next_boundary(s, pos);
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
            WIN_W as u32,
            WIN_H as u32,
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
        let mut last_pos = (win.x, win.y);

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
                        app.state.set_clock_ms(ts);
                        let pre_tree = build_semantic_tree(&app.state);
                        let act_id = act.act_id;
                        let mut dispatch_log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("gridstudio"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut dispatch_log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let out = handle_semantic_act(&mut app.state, nid, action);
                                app.flush_effects();
                                out
                            },
                        );
                        let inner_log = core::mem::replace(&mut app.state.sem_log, dispatch_log);
                        merge_semantic_log(&mut app.state.sem_log, &inner_log, act_id);
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if app.keyboard(k.vk, k.modifiers, k.input) {
                            app.flush_effects();
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => {
                        let sc = app.state.workbook.sheets.len();
                        let fc = app.state.files.len();
                        match p.kind {
                            POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                                if win.close_btn_rect().contains_point(p.x, p.y) {
                                    app.log_exit(&mut client, win.wid, "close_button");
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                let hit = app.state.layout.hit_test(p.x, p.y, app.state.side_tab, sc, fc);
                                app.hover = hit;
                                app.pressed = hit;
                                if let Some(h @ (Hit::VScrollTrack | Hit::HScrollTrack)) = hit {
                                    app.handle_scrollbar(h, p.x, p.y);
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
                                    let hit =
                                        app.state.layout.hit_test(p.x, p.y, app.state.side_tab, sc, fc);
                                    if app.hover != hit {
                                        app.hover = hit;
                                        redraw = true;
                                    }
                                }
                            }
                            POINTER_KIND_UP => {
                                if let Some(target) = app.pressed.take() {
                                    let now =
                                        app.state.layout.hit_test(p.x, p.y, app.state.side_tab, sc, fc);
                                    app.hover = now;
                                    if now == Some(target) {
                                        let ts = now_ms();
                                        app.state.set_clock_ms(ts);
                                        app.state.handle_hit(target);
                                        if let Some(eff) = app.state.take_effect() {
                                            app.state.queue_effect_as(eff, LogActor::Human);
                                        }
                                        app.log_human_hit(target, ts);
                                        app.flush_effects();
                                    }
                                    redraw = true;
                                }
                                app.drag = None;
                            }
                            POINTER_KIND_WHEEL => {
                                if app.state.layout.grid_panel.contains_point(p.x, p.y) {
                                    let ts = now_ms();
                                    let s = app.state.workbook.active_sheet_mut();
                                    let max_s = s.rows.saturating_sub(VISIBLE_ROWS);
                                    if p.wheel < 0 {
                                        s.scroll_row = (s.scroll_row + 3).min(max_s);
                                    } else if p.wheel > 0 {
                                        s.scroll_row = s.scroll_row.saturating_sub(3);
                                    }
                                    let row = s.scroll_row + 1;
                                    app.state.sem_log.log_human(
                                        ts,
                                        NID_DOCUMENT,
                                        "wheel.scroll",
                                        "Grid",
                                        &format!("row={row}"),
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
                last_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_pos {
                app.publish_semantic(&mut client, &win);
                last_pos = (win.x, win.y);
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
        let state = state::GridState::new(engine::Workbook::starter(), alloc::vec::Vec::new(), "Ready");
        println!("{}", semantic::schema_json(&state));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use crate::{
        engine::{ChartType, NumberFormat, Workbook},
        formula::{CellValue, FormulaError, SUPPORTED_FUNCTIONS},
        layout::{Hit, SideTab, WIN_H, WIN_W},
        semantic::{
            build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
            NID_APP_CTL, NID_BTN_AUTOSUM, NID_BTN_CHART_MODE, NID_BTN_SAVE_XLSX, NID_BTN_SORT_ASC,
            NID_CHART_CANVAS, NID_DOCUMENT, NID_FORMULA_INPUT, NID_GRID_CELL_BASE, NID_HSCROLL,
            NID_PATH_INPUT, NID_SHEET_TAB_BASE, NID_VSCROLL,
        },
        state::{FileEntry, GridState},
        xlsx::{export_delimited, export_pdf, parse_delimited, parse_xlsx, write_xlsx},
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_COMMAND, CAP_SET_VALUE, SCHEMA_JSON_MAX,
    };
    use libm::fabs;
    use studio_io::{FsBackend, MemoryFs};

    fn assert_num(val: CellValue, expected: f64, eps: f64) {
        match val {
            CellValue::Num(n) => assert!(
                fabs(n - expected) <= eps,
                "expected {expected} (±{eps}), got {n}"
            ),
            other => panic!("expected Num({expected}), got {other:?}"),
        }
    }

    fn eval_one(wb: &mut Workbook, formula: &str) -> CellValue {
        wb.sheets[0].set_raw(15, 20, formula);
        wb.recalc_all();
        wb.sheets[0].value_at(15, 20)
    }

    #[test]
    fn formula_engine_supports_over_50_excel_functions_math_and_trig() {
        assert!(SUPPORTED_FUNCTIONS.len() >= 65);
        let mut wb = Workbook::empty();
        assert_num(eval_one(&mut wb, "=2+3*4^2-10/2"), 45.0, 1e-9);
        assert_num(eval_one(&mut wb, "=(2+3)*4"), 20.0, 1e-9);
        assert_num(eval_one(&mut wb, "=-5+3"), -2.0, 1e-9);
        assert_num(eval_one(&mut wb, "=50%"), 0.5, 1e-9);
        assert_num(eval_one(&mut wb, "=SUM(10, 20, 30)"), 60.0, 1e-9);
        assert_num(eval_one(&mut wb, "=ABS(-42.5)"), 42.5, 1e-9);
        assert_num(eval_one(&mut wb, "=ROUND(3.14159, 2)"), 3.14, 1e-9);
        assert_num(eval_one(&mut wb, "=ROUNDUP(3.141, 2)"), 3.15, 1e-9);
        assert_num(eval_one(&mut wb, "=ROUNDDOWN(3.149, 2)"), 3.14, 1e-9);
        assert_num(eval_one(&mut wb, "=TRUNC(9.876, 1)"), 9.8, 1e-9);
        assert_num(eval_one(&mut wb, "=INT(-3.2)"), -4.0, 1e-9);
        assert_num(eval_one(&mut wb, "=MOD(17, 5)"), 2.0, 1e-9);
        assert_num(eval_one(&mut wb, "=MOD(-3, 2)"), 1.0, 1e-9);
        assert_num(eval_one(&mut wb, "=POWER(2, 10)"), 1024.0, 1e-9);
        assert_num(eval_one(&mut wb, "=SQRT(144)"), 12.0, 1e-9);
        assert_num(eval_one(&mut wb, "=PRODUCT(2, 3, 4)"), 24.0, 1e-9);
        assert_num(eval_one(&mut wb, "=FLOOR(17, 5)"), 15.0, 1e-9);
        assert_num(eval_one(&mut wb, "=CEILING(17, 5)"), 20.0, 1e-9);
        assert_num(eval_one(&mut wb, "=EXP(0)"), 1.0, 1e-9);
        assert_num(eval_one(&mut wb, "=LN(EXP(3))"), 3.0, 1e-9);
        assert_num(eval_one(&mut wb, "=LOG(8, 2)"), 3.0, 1e-9);
        assert_num(eval_one(&mut wb, "=LOG10(1000)"), 3.0, 1e-9);
        assert_num(eval_one(&mut wb, "=PI()"), core::f64::consts::PI, 1e-9);
        assert_num(eval_one(&mut wb, "=SIN(PI()/2)"), 1.0, 1e-9);
        assert_num(eval_one(&mut wb, "=COS(0)"), 1.0, 1e-9);
        assert_num(eval_one(&mut wb, "=TAN(PI()/4)"), 1.0, 1e-9);
        assert_num(eval_one(&mut wb, "=SIGN(-99)"), -1.0, 1e-9);
        assert_num(eval_one(&mut wb, "=SIGN(0)"), 0.0, 1e-9);
    }

    #[test]
    fn formula_engine_statistical_conditional_logical_and_info() {
        let mut wb = Workbook::empty();
        // A1:A6 = [10, 20, 30, 40, "Text", blank]
        wb.sheets[0].set_raw(0, 0, "10");
        wb.sheets[0].set_raw(0, 1, "20");
        wb.sheets[0].set_raw(0, 2, "30");
        wb.sheets[0].set_raw(0, 3, "40");
        wb.sheets[0].set_raw(0, 4, "Text");
        // B1:B4 = [1, 2, 3, 4]
        wb.sheets[0].set_raw(1, 0, "1");
        wb.sheets[0].set_raw(1, 1, "2");
        wb.sheets[0].set_raw(1, 2, "3");
        wb.sheets[0].set_raw(1, 3, "4");

        assert_num(eval_one(&mut wb, "=AVERAGE(A1:A4)"), 25.0, 1e-9);
        assert_num(eval_one(&mut wb, "=MIN(A1:A4)"), 10.0, 1e-9);
        assert_num(eval_one(&mut wb, "=MAX(A1:A4)"), 40.0, 1e-9);
        assert_num(eval_one(&mut wb, "=COUNT(A1:A6)"), 4.0, 1e-9);
        assert_num(eval_one(&mut wb, "=COUNTA(A1:A6)"), 5.0, 1e-9);
        assert_num(eval_one(&mut wb, "=COUNTBLANK(A1:A6)"), 1.0, 1e-9);
        assert_num(eval_one(&mut wb, "=MEDIAN(A1:A4)"), 25.0, 1e-9);
        assert_num(eval_one(&mut wb, "=VAR(A1:A4)"), 166.6666666667, 1e-6);
        assert_num(eval_one(&mut wb, "=STDEV(A1:A4)"), 12.9099444874, 1e-6);
        assert_num(eval_one(&mut wb, "=SUMPRODUCT(A1:A4, B1:B4)"), 300.0, 1e-9);

        assert_num(eval_one(&mut wb, "=SUMIF(A1:A4, \">20\")"), 70.0, 1e-9);
        assert_num(eval_one(&mut wb, "=SUMIF(A1:A4, \">=20\", B1:B4)"), 9.0, 1e-9);
        assert_num(eval_one(&mut wb, "=COUNTIF(A1:A4, \"<=20\")"), 2.0, 1e-9);
        assert_num(eval_one(&mut wb, "=AVERAGEIF(A1:A4, \">10\")"), 30.0, 1e-9);

        assert_eq!(eval_one(&mut wb, "=IF(A1<A2, \"Yes\", \"No\")"), CellValue::Text("Yes".into()));
        assert_eq!(eval_one(&mut wb, "=IF(0=0, 42, 1/0)"), CellValue::Num(42.0));
        assert_eq!(eval_one(&mut wb, "=IFS(A1>50, \"Hi\", A2=20, \"Mid\", TRUE, \"Lo\")"), CellValue::Text("Mid".into()));
        assert_num(eval_one(&mut wb, "=IFERROR(1/0, 99)"), 99.0, 1e-9);
        assert_eq!(eval_one(&mut wb, "=IFNA(VLOOKUP(\"Nope\",A1:B4,2,FALSE), \"Missing\")"), CellValue::Text("Missing".into()));

        assert_eq!(eval_one(&mut wb, "=AND(TRUE, 1, A1=10)"), CellValue::Bool(true));
        assert_eq!(eval_one(&mut wb, "=OR(FALSE, A1=99, A2=20)"), CellValue::Bool(true));
        assert_eq!(eval_one(&mut wb, "=NOT(FALSE)"), CellValue::Bool(true));
        assert_eq!(eval_one(&mut wb, "=XOR(TRUE, FALSE, FALSE)"), CellValue::Bool(true));
        assert_eq!(eval_one(&mut wb, "=ISBLANK(A6)"), CellValue::Bool(true));
        assert_eq!(eval_one(&mut wb, "=ISNUMBER(A1)"), CellValue::Bool(true));
        assert_eq!(eval_one(&mut wb, "=ISTEXT(A5)"), CellValue::Bool(true));
        assert_eq!(eval_one(&mut wb, "=ISERROR(1/0)"), CellValue::Bool(true));
    }

    #[test]
    fn formula_engine_lookup_text_financial_and_errors() {
        let mut wb = Workbook::empty();
        // Table in A1:C3
        wb.sheets[0].set_raw(0, 0, "Alpha");
        wb.sheets[0].set_raw(1, 0, "100");
        wb.sheets[0].set_raw(2, 0, "Gold");
        wb.sheets[0].set_raw(0, 1, "Beta");
        wb.sheets[0].set_raw(1, 1, "250");
        wb.sheets[0].set_raw(2, 1, "Silver");
        wb.sheets[0].set_raw(0, 2, "Gamma");
        wb.sheets[0].set_raw(1, 2, "400");
        wb.sheets[0].set_raw(2, 2, "Bronze");

        assert_num(eval_one(&mut wb, "=VLOOKUP(\"Beta\", A1:C3, 2, FALSE)"), 250.0, 1e-9);
        assert_eq!(eval_one(&mut wb, "=HLOOKUP(100, A1:C3, 2, FALSE)"), CellValue::Num(250.0));
        assert_eq!(eval_one(&mut wb, "=INDEX(A1:C3, 3, 3)"), CellValue::Text("Bronze".into()));
        assert_eq!(eval_one(&mut wb, "=INDEX(A1:C1, 3)"), CellValue::Text("Gold".into()));
        assert_num(eval_one(&mut wb, "=MATCH(\"Gamma\", A1:A3, 0)"), 3.0, 1e-9);
        assert_eq!(eval_one(&mut wb, "=CHOOSE(2, \"First\", \"Second\", \"Third\")"), CellValue::Text("Second".into()));

        // Text functions
        assert_eq!(eval_one(&mut wb, "=\"Grid\" & \"Studio\""), CellValue::Text("GridStudio".into()));
        assert_eq!(eval_one(&mut wb, "=CONCAT(\"Free\", \"Mod\", \"OS\")"), CellValue::Text("FreeModOS".into()));
        assert_eq!(eval_one(&mut wb, "=CONCATENATE(A1, \"-\", C1)"), CellValue::Text("Alpha-Gold".into()));
        assert_num(eval_one(&mut wb, "=LEN(\"한글ABC\")"), 5.0, 1e-9);
        assert_eq!(eval_one(&mut wb, "=LEFT(\"GridStudio\", 4)"), CellValue::Text("Grid".into()));
        assert_eq!(eval_one(&mut wb, "=RIGHT(\"GridStudio\", 6)"), CellValue::Text("Studio".into()));
        assert_eq!(eval_one(&mut wb, "=MID(\"GridStudio\", 5, 6)"), CellValue::Text("Studio".into()));
        assert_eq!(eval_one(&mut wb, "=UPPER(\"grid\")"), CellValue::Text("GRID".into()));
        assert_eq!(eval_one(&mut wb, "=LOWER(\"PRO\")"), CellValue::Text("pro".into()));
        assert_eq!(eval_one(&mut wb, "=TRIM(\"  hello   world  \")"), CellValue::Text("hello world".into()));
        assert_num(eval_one(&mut wb, "=FIND(\"Studio\", \"GridStudio\")"), 5.0, 1e-9);
        assert_num(eval_one(&mut wb, "=SEARCH(\"studio\", \"GridStudio\")"), 5.0, 1e-9);
        assert_num(eval_one(&mut wb, "=SEARCH(\"st*o\", \"GridStudio\")"), 5.0, 1e-9);
        assert_eq!(eval_one(&mut wb, "=SUBSTITUTE(\"a-b-c\", \"-\", \":\")"), CellValue::Text("a:b:c".into()));
        assert_eq!(eval_one(&mut wb, "=SUBSTITUTE(\"a-b-c\", \"-\", \":\", 2)"), CellValue::Text("a-b:c".into()));
        assert_eq!(eval_one(&mut wb, "=TEXT(1234.5, \"$#,##0.00\")"), CellValue::Text("$1,234.50".into()));
        assert_eq!(eval_one(&mut wb, "=TEXT(0.256, \"0.0%\")"), CellValue::Text("25.6%".into()));
        assert_num(eval_one(&mut wb, "=VALUE(\"$1,234.50\")"), 1234.5, 1e-9);

        // Financial functions
        assert_num(eval_one(&mut wb, "=PMT(0.06/12, 360, 250000)"), -1498.87631291, 1e-4);
        assert_num(eval_one(&mut wb, "=FV(0.06/12, 120, -500, -10000)"), 100133.6406, 1e-2);
        assert_num(eval_one(&mut wb, "=PV(0.06/12, 360, -1498.87631291)"), 250000.0, 1e-2);
        assert_num(eval_one(&mut wb, "=NPV(0.08, 45000, 55000, 68000) - 120000"), 22800.89417264, 1e-4);

        // Errors, recursion depth bound, & cycle detection
        assert_eq!(eval_one(&mut wb, "=1/0"), CellValue::Err(FormulaError::Div0));
        assert_eq!(eval_one(&mut wb, "=NOSUCHFUNC(1)"), CellValue::Err(FormulaError::Name));
        assert_eq!(eval_one(&mut wb, "=NoSheet!A1"), CellValue::Err(FormulaError::Ref));
        let deep = format!("={}1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(eval_one(&mut wb, &deep), CellValue::Err(FormulaError::Value));
        wb.sheets[0].set_raw(10, 10, "=L11+1");
        wb.sheets[0].set_raw(11, 10, "=K11+1");
        wb.recalc_all();
        assert_eq!(wb.sheets[0].value_at(10, 10), CellValue::Err(FormulaError::Circ));
    }

    #[test]
    fn starter_workbook_cross_sheet_formulas_and_xlsx_roundtrip_with_korean() {
        let mut wb = Workbook::starter();
        assert_eq!(wb.sheets.len(), 3);
        // Verify Q1 Budget calculations
        assert_num(wb.sheets[0].value_at(4, 1), 64500.0, 1e-6);
        assert_num(wb.sheets[0].value_at(4, 5), 160200.0, 1e-6);
        assert_eq!(wb.sheets[0].value_at(2, 8), CellValue::Text("Cloud SaaS".into()));
        // Verify chart series extraction across all 3 starter sheets
        for s in &wb.sheets {
            let (title, pts) = s.extract_chart_series();
            assert!(!title.is_empty());
            assert!(pts.len() >= 4, "sheet {} should yield >= 4 chart points", s.name);
        }
        // Verify KPI Tracker cross-sheet references
        assert_num(wb.sheets[1].value_at(1, 1), 160200.0, 1e-6); // ='Q1 Budget'!E6
        assert_num(wb.sheets[1].value_at(1, 2), 64500.0, 1e-6); // VLOOKUP across sheet
        assert_num(wb.sheets[1].value_at(1, 3), 111900.0, 1e-6); // SUMIF > 40000 (64500+47400)
        assert_num(wb.sheets[1].value_at(1, 4), 1.0, 1e-6); // COUNTIF Exceed
        assert_eq!(wb.sheets[1].value_at(4, 6), CellValue::Text("All Green".into()));
        // Verify Loan Calc financial formulas
        assert_num(wb.sheets[2].value_at(1, 4), -1498.8763, 1e-3);
        assert_num(wb.sheets[2].value_at(1, 7), 100133.64, 1e-2);
        assert_num(wb.sheets[2].value_at(1, 11), 22800.8942, 1e-3);

        // Add UTF-8 Korean test cell and verify full OOXML roundtrip
        wb.sheets[0].set_raw(0, 12, "한글 매출 보고서");
        wb.recalc_all();
        let bytes = write_xlsx(&wb);
        let parsed = parse_xlsx(&bytes).expect("parse_xlsx must succeed");
        assert_eq!(parsed.sheets.len(), 3);
        assert_eq!(parsed.sheets[0].name, "Q1 Budget");
        assert_eq!(parsed.sheets[1].name, "KPI Tracker");
        assert_eq!(parsed.sheets[2].name, "Loan Calc");
        assert_eq!(parsed.sheets[0].raw_at(4, 5), "=SUM(E2:E5)");
        assert_num(parsed.sheets[0].value_at(4, 5), 160200.0, 1e-6);
        assert_eq!(parsed.sheets[0].cell(4, 5).unwrap().fmt, NumberFormat::Currency);
        assert!(parsed.sheets[0].cell(4, 5).unwrap().bold);
        assert_eq!(parsed.sheets[0].display_at(0, 12), "한글 매출 보고서");
        assert_num(parsed.sheets[1].value_at(1, 1), 160200.0, 1e-6);
        assert_num(parsed.sheets[2].value_at(1, 4), -1498.8763, 1e-3);
    }

    #[test]
    fn csv_roundtrip_pdf_export_sort_autosum_and_undo_redo() {
        let mut wb = Workbook::starter();

        // CSV roundtrip with commas & quotes
        wb.sheets[0].set_raw(0, 13, "Alpha, \"Quoted\" Inc.");
        let csv = export_delimited(&wb.sheets[0], ',');
        let back = parse_delimited("Imported", &csv, ',');
        assert_eq!(back.display_at(0, 0), "Category");
        assert_eq!(back.display_at(0, 13), "Alpha, \"Quoted\" Inc.");
        assert_eq!(back.display_at(4, 5), "160200");

        // PDF 1.4 export
        let pdf = export_pdf(&wb);
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));

        // Sorting preserves header row 0 and summary row 5, and adjusts row formulas!
        wb.sheets[0].cursor_col = 0; // Category
        let moved = wb.sort_active_column(true);
        assert_eq!(moved, 4);
        assert_eq!(wb.sheets[0].display_at(0, 1), "Cloud SaaS");
        assert_eq!(wb.sheets[0].display_at(0, 2), "Consulting");
        assert_eq!(wb.sheets[0].display_at(0, 3), "Enterprise");
        assert_eq!(wb.sheets[0].display_at(0, 4), "Licensing");
        // Consulting moved from row 4 to row 3 (index 2): its Q1 Total must still be 29200!
        assert_num(wb.sheets[0].value_at(4, 2), 29200.0, 1e-6);
        assert_num(wb.sheets[0].value_at(4, 5), 160200.0, 1e-6);

        // Undo / Redo
        assert!(wb.undo());
        assert_eq!(wb.sheets[0].display_at(0, 2), "Enterprise");
        assert!(wb.redo());
        assert_eq!(wb.sheets[0].display_at(0, 2), "Consulting");

        // AutoSum
        let mut wb2 = Workbook::empty();
        wb2.sheets[0].set_raw(1, 1, "12");
        wb2.sheets[0].set_raw(1, 2, "18");
        wb2.sheets[0].set_raw(1, 3, "30");
        wb2.recalc_all();
        wb2.sheets[0].cursor_col = 1;
        wb2.sheets[0].cursor_row = 4;
        let f = wb2.apply_autosum().expect("AutoSum should generate formula");
        assert_eq!(f, "=SUM(B2:B4)");
        assert_num(wb2.sheets[0].value_at(1, 4), 60.0, 1e-9);
    }

    #[test]
    fn semantic_tree_invariants_and_actions_with_memory_fs() {
        let mut fs = MemoryFs::new();
        let mut state = GridState::new(Workbook::starter(), Vec::new(), "Ready");

        let tree = build_semantic_tree(&state);
        tree.assert_valid(WIN_W, WIN_H);
        assert!(tree.len() <= app_semantic::MAX_NODES);

        // Switch to sheet 2 ("KPI Tracker") via semantic tab
        assert_eq!(
            handle_semantic_act(&mut state, NID_SHEET_TAB_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet, 1);

        // Switch back to sheet 0 and select a grid cell + write a formula via Formula textbox
        assert_eq!(
            handle_semantic_act(&mut state, NID_SHEET_TAB_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_GRID_CELL_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_FORMULA_INPUT, SemanticAction::SetValue("=100+250")),
            SemanticOutcome::Ok
        );
        let (c, r) = (
            state.workbook.active_sheet().cursor_col,
            state.workbook.active_sheet().cursor_row,
        );
        assert_num(state.workbook.active_sheet().value_at(c, r), 350.0, 1e-9);

        // Cycle Chart Mode, trigger Sort, trigger Save XLSX to MemoryFs
        assert_eq!(
            handle_semantic_act(&mut state, NID_BTN_CHART_MODE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.chart_mode, ChartType::Line);
        assert_eq!(
            handle_semantic_act(&mut state, NID_BTN_SORT_ASC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/q1_report.xlsx")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_BTN_SAVE_XLSX, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        state.execute_effect(&mut fs);
        let saved = fs.read_file("/home/q1_report.xlsx", 1024 * 1024).unwrap();
        let reloaded = parse_xlsx(&saved).unwrap();
        assert_eq!(reloaded.sheets.len(), 3);

        // Verify semantic tree remains valid in Files tab and Chart-Off full-width layout too
        state.handle_hit(Hit::SideTabFiles);
        build_semantic_tree(&state).assert_valid(WIN_W, WIN_H);
        assert_eq!(state.side_tab, SideTab::Files);
        state.set_chart_mode(ChartType::Off);
        state.side_tab = SideTab::Chart;
        state.recompute_layout();
        build_semantic_tree(&state).assert_valid(WIN_W, WIN_H);

        // Test AutoSum semantic button
        state.workbook = Workbook::empty();
        state.workbook.sheets[0].set_raw(0, 0, "5");
        state.workbook.sheets[0].set_raw(0, 1, "7");
        state.workbook.recalc_all();
        state.workbook.sheets[0].cursor_col = 0;
        state.workbook.sheets[0].cursor_row = 2;
        assert_eq!(
            handle_semantic_act(&mut state, NID_BTN_AUTOSUM, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_num(state.workbook.sheets[0].value_at(0, 2), 12.0, 1e-9);
    }

    #[test]
    fn interop_dump_and_external_python_xlsx_readback() {
        let dir = std::path::Path::new("/tmp/fmos_interop_gridstudio");
        if std::env::var("FMOS_DUMP_INTEROP").as_deref() == Ok("1") {
            std::fs::create_dir_all(dir).expect("create interop dir");
            let wb = Workbook::starter();
            std::fs::write(dir.join("sample.xlsx"), write_xlsx(&wb)).expect("write sample.xlsx");
            std::fs::write(
                dir.join("sample.csv"),
                export_delimited(&wb.sheets[0], ','),
            )
            .expect("write sample.csv");
            std::fs::write(dir.join("sample.pdf"), export_pdf(&wb)).expect("write sample.pdf");
        }

        let ext_path = dir.join("external_from_python.xlsx");
        if ext_path.is_file() {
            let bytes = std::fs::read(&ext_path).expect("read external_from_python.xlsx");
            let wb = parse_xlsx(&bytes).expect("parse external_from_python.xlsx");
            assert!(wb.sheets.len() >= 2, "expected >= 2 sheets from openpyxl");
            // Verify Sheet 1 Korean + English + SUM + IF formulas
            assert_eq!(wb.sheets[0].display_at(0, 0), "항목 (Item)");
            assert_eq!(wb.sheets[0].display_at(0, 1), "클라우드 서버");
            assert_num(wb.sheets[0].value_at(1, 3), 3750.0, 1e-6); // =SUM(B2:B3) = 1500+2250
            assert_eq!(wb.sheets[0].display_at(2, 3), "목표달성"); // =IF(B4>=3000,"목표달성","미달")
            // Verify Sheet 2 cross-sheet formula
            assert_num(wb.sheets[1].value_at(1, 1), 3750.0, 1e-6);
            assert_num(wb.sheets[1].value_at(1, 2), 4125.0, 1e-6); // =B2*1.1
        }
    }

    #[test]
    fn xlsx_reader_handles_inline_str_booleans_and_tsv_filter_sheet_ops() {
        // Synthetic minimal XLSX without sharedStrings.xml (inlineStr + bool + formula + num)
        let ct = br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#;
        let wb_xml = br#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="InlineTest" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
        let rels = br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="/xl/worksheets/sheet1.xml"/></Relationships>"#;
        let ws = r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>한글 Inline</t></is></c><c r="B1" t="b"><v>1</v></c><c r="C1"><v>42</v></c><c r="D1"><f>IF(B1,C1*2,0)</f></c></row></sheetData></worksheet>"#.as_bytes();
        let zip = studio_io::write_zip(&[
            ("[Content_Types].xml", ct, studio_io::ZipMethod::Store),
            ("xl/workbook.xml", wb_xml, studio_io::ZipMethod::Deflate),
            ("xl/_rels/workbook.xml.rels", rels, studio_io::ZipMethod::Deflate),
            ("xl/worksheets/sheet1.xml", ws, studio_io::ZipMethod::Deflate),
        ]);
        let wb = parse_xlsx(&zip).expect("parse synthetic inlineStr xlsx");
        assert_eq!(wb.sheets.len(), 1);
        assert_eq!(wb.sheets[0].name, "InlineTest");
        assert_eq!(wb.sheets[0].display_at(0, 0), "한글 Inline");
        assert_eq!(wb.sheets[0].value_at(1, 0), CellValue::Bool(true));
        assert_num(wb.sheets[0].value_at(3, 0), 84.0, 1e-9);

        // TSV roundtrip
        let tsv = export_delimited(&wb.sheets[0], '\t');
        let from_tsv = parse_delimited("TsvSheet", &tsv, '\t');
        assert_eq!(from_tsv.display_at(0, 0), "한글 Inline");
        assert_eq!(from_tsv.display_at(3, 0), "84");

        // Filter search + sheet add/rename/delete
        let mut st = GridState::new(Workbook::starter(), Vec::new(), "Ready");
        st.set_filter(String::from("Consulting"));
        assert_eq!(st.workbook.active_sheet().cursor_row, 3);
        let added = st.workbook.add_sheet().expect("add sheet");
        assert_eq!(added, 3);
        assert!(st.workbook.rename_active_sheet("Custom Tab"));
        assert_eq!(st.workbook.active_sheet().name, "Custom Tab");
        assert!(st.workbook.delete_active_sheet());
        assert_eq!(st.workbook.sheets.len(), 3);
    }

    #[test]
    fn semantic_v3_tree_commands_set_value_fallback_scroll_adjust() {
        let mut fs = MemoryFs::new();
        let files = vec![FileEntry {
            name: String::from("workbook.xlsx"),
            path: String::from("/home/workbook.xlsx"),
            size: 1234,
        }];
        let mut state = GridState::new(Workbook::starter(), files, "Ready");

        // 1. Validate Semantic Control v3 invariants across all layouts (Chart, Files, Chart-Off)
        let tree = build_semantic_tree(&state);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(tree.find(NID_CHART_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_VSCROLL).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_HSCROLL).unwrap().role, Role::Slider);

        // Files sidebar layout
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("sidebar files")),
            SemanticOutcome::Ok
        );
        build_semantic_tree(&state).assert_valid_v3(WIN_W, WIN_H);
        // Back to Chart layout
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("sidebar chart")),
            SemanticOutcome::Ok
        );
        build_semantic_tree(&state).assert_valid_v3(WIN_W, WIN_H);

        // 2. Commands via NID_APP_CTL (cells, formulas, formatting, align, sort, sheets, charts, I/O)
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("cell.select B2")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            (
                state.workbook.active_sheet().cursor_col,
                state.workbook.active_sheet().cursor_row
            ),
            (1, 1)
        );
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("cell.set D10 =SUM(B2:D2)")
            ),
            SemanticOutcome::Ok
        );
        assert_num(state.workbook.active_sheet().value_at(3, 9), 64500.0, 1e-6);

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::SetValue("cell.set D11 =10*5")
            ),
            SemanticOutcome::Ok
        );
        assert_num(state.workbook.active_sheet().value_at(3, 10), 50.0, 1e-9);

        // Formatting, bold, align, clear, undo, redo
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("cell.bold on")),
            SemanticOutcome::Ok
        );
        assert!(state.workbook.active_sheet().cell(3, 10).unwrap().bold);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("cell.format currency")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            state.workbook.active_sheet().cell(3, 10).unwrap().fmt,
            NumberFormat::Currency
        );
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("cell.align center")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("cell.clear D11")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().raw_at(3, 10), "");
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().raw_at(3, 10), "=10*5");
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );

        // Sheet add / rename / select / delete
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("sheet.add Forecast")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().name, "Forecast");
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("sheet.rename Q2Plan")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().name, "Q2Plan");
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("sheet.delete")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.sheets.len(), 3);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("sheet.select 0")
            ),
            SemanticOutcome::Ok
        );

        // Scroll & Adjust across NID_DOCUMENT, NID_VSCROLL, NID_HSCROLL, NID_CHART_CANVAS
        assert_eq!(
            handle_semantic_act(&mut state, NID_DOCUMENT, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 3);
        assert_eq!(
            handle_semantic_act(&mut state, NID_VSCROLL, SemanticAction::Adjust("+5")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 8);
        assert_eq!(
            handle_semantic_act(&mut state, NID_HSCROLL, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_col, 2);
        assert_eq!(
            handle_semantic_act(&mut state, NID_DOCUMENT, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.workbook.active_sheet().scroll_row, 0);
        assert_eq!(state.workbook.active_sheet().scroll_col, 0);
        assert_eq!(
            handle_semantic_act(&mut state, NID_CHART_CANVAS, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.chart_mode, ChartType::Line);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("chart off")),
            SemanticOutcome::Ok
        );
        build_semantic_tree(&state).assert_valid_v3(WIN_W, WIN_H);

        // Save XLSX + Export CSV + Export PDF + Open via NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("save /home/v3_test.xlsx")
            ),
            SemanticOutcome::Ok
        );
        state.execute_effect(&mut fs);
        assert!(fs.read_file("/home/v3_test.xlsx", 1024 * 1024).is_ok());

        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("export.csv /home/v3_test.csv")
            ),
            SemanticOutcome::Ok
        );
        state.execute_effect(&mut fs);
        assert!(fs.read_file("/home/v3_test.csv", 1024 * 1024).is_ok());

        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("export.pdf /home/v3_test.pdf")
            ),
            SemanticOutcome::Ok
        );
        state.execute_effect(&mut fs);
        assert!(fs.read_file("/home/v3_test.pdf", 1024 * 1024).is_ok());

        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_APP_CTL,
                SemanticAction::Command("open /home/v3_test.xlsx")
            ),
            SemanticOutcome::Ok
        );
        state.execute_effect(&mut fs);

        // help, schema, status & malformed commands
        for verb in ["help", "schema", "status"] {
            assert_eq!(
                handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command(verb)),
                SemanticOutcome::Ok
            );
        }
        for bad in ["", "unknown_verb", "cell.select NOTACELL", "chart radar", "sort sideways"] {
            assert_eq!(
                handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut state = GridState::new(Workbook::starter(), Vec::new(), "Ready");
        assert!(
            state.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle log must be recorded on startup"
        );
        let tree = build_semantic_tree(&state);
        let mut dispatch_log =
            core::mem::replace(&mut state.sem_log, SemanticLogger::new("gridstudio"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("cell.set C12 =42+8")),
            &mut dispatch_log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut state, nid, act),
        );
        let inner = core::mem::replace(&mut state.sem_log, dispatch_log);
        merge_semantic_log(&mut state.sem_log, &inner, 7);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_num(state.workbook.active_sheet().value_at(2, 11), 50.0, 1e-9);
        assert!(state.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));

        assert_logger_bounded_and_redacted(&mut state.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let state = GridState::new(Workbook::starter(), Vec::new(), "Ready");
        let json = schema_json(&state);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"gridstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state)"
        );
    }
}
