//! TableDB SQL Studio — 100% original MIT-licensed native FreeModOS `uitk` SQL & Database Studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod sql;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod sqlite_fmt;

#[cfg(target_os = "none")]
mod fs_os;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use crate::{
        engine::{
            AppEffect, DiscoveredKind, StatusTone, TableDbState, EXPORT_CSV_PATH, SQL_MAX_BYTES,
        },
        fs_os,
        layout::{FocusTarget, Hit, ViewMode, WIN_H, WIN_W, WIN_X, WIN_Y},
        semantic::{build_semantic_tree, handle_semantic_act},
        sql::format_bytes,
        ui::{self, RenderOverlay},
    };
    use alloc::{format, string::String};
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    const VK_F2: u16 = 0x71;
    const VK_C: u16 = 0x43;
    const VK_E: u16 = 0x45;
    const VK_L: u16 = 0x4C;
    const VK_O: u16 = 0x4F;
    const VK_V: u16 = 0x56;

    struct App {
        state: TableDbState,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
    }

    impl App {
        fn new() -> Self {
            fs_os::seed_sample_db();
            let discovered = fs_os::scan_home_db_files();
            let state = TableDbState::new(discovered);
            Self {
                state,
                hover: None,
                pressed: None,
                drag: None,
                semantic_hash: 0,
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn run_sql_timed(&mut self) {
            let t0 = syscall::clock_ns();
            let _ = self.state.run_sql_with_elapsed(0);
            let elapsed_us = syscall::clock_ns().saturating_sub(t0) / 1000;
            self.state.result.elapsed_us = elapsed_us;
            if self.state.status_tone != StatusTone::Error {
                self.state.exec_status = self.state.result.format_timing();
            }
        }

        fn flush_effect(&mut self) {
            let Some(eff) = self.state.take_effect() else {
                return;
            };
            match eff {
                AppEffect::ExportCsv => {
                    let csv = self.state.build_export_csv_text();
                    match fs_os::export_csv(&csv) {
                        Ok(bytes) => {
                            self.state.discovered_files = fs_os::scan_home_db_files();
                            self.state.exec_status = format!("Exported {}", format_bytes(bytes as u64));
                            self.state.set_status(
                                StatusTone::Ok,
                                format!(
                                    "Exported {} rows ({}) to {EXPORT_CSV_PATH}",
                                    self.state.result.rows.len(),
                                    format_bytes(bytes as u64)
                                ),
                            );
                        }
                        Err(e) => {
                            self.state.set_status(
                                StatusTone::Error,
                                format!("Export CSV failed: {e}"),
                            );
                        }
                    }
                }
                AppEffect::ScanHomeFiles => {
                    fs_os::seed_sample_db();
                    self.state.discovered_files = fs_os::scan_home_db_files();
                    self.state.set_status(
                        StatusTone::Info,
                        format!(
                            "Found {} database/CSV file(s) in /home.",
                            self.state.discovered_files.len()
                        ),
                    );
                }
                AppEffect::OpenDiscoveredFile(idx) => {
                    let Some(entry) = self.state.discovered_files.get(idx).cloned() else {
                        return;
                    };
                    let Some(bytes) = fs_os::read_file_bytes(&entry.path) else {
                        self.state.set_status(
                            StatusTone::Error,
                            format!("Could not read {}.", entry.path),
                        );
                        return;
                    };
                    match entry.kind {
                        DiscoveredKind::Sqlite3 => {
                            let _ = self.state.load_sqlite_file_bytes(&entry.name, &bytes);
                        }
                        DiscoveredKind::Csv | DiscoveredKind::Tsv => {
                            let text = String::from_utf8_lossy(&bytes).into_owned();
                            let _ = self.state.load_delimited_file_text(&entry.name, &text);
                        }
                    }
                }
            }
        }

        fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
            let table_count = self
                .state
                .db
                .tables
                .len()
                .saturating_sub(self.state.table_scroll);
            let vis_rows = self.state.visible_grid_row_count();
            let vis_schema = self
                .state
                .active_table()
                .map(|t| t.columns.len())
                .unwrap_or(0);
            let vis_files = self.state.discovered_files.len();
            self.state.layout.hit_test(
                x,
                y,
                self.state.mode,
                self.state.file_picker_open,
                table_count,
                vis_rows,
                vis_schema,
                vis_files,
                self.state.can_delete_selected_row(),
            )
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;

            // Alt+1 / Alt+2 / Alt+3 switches top mode tabs
            if alt && (0x31..=0x33).contains(&vk) {
                let idx = (vk - 0x31) as usize;
                self.state.set_mode(ViewMode::ALL[idx]);
                return true;
            }

            // Ctrl+Enter executes SQL immediately from anywhere
            if ctrl && vk == VK_RETURN {
                self.run_sql_timed();
                return true;
            }

            if ctrl {
                match vk {
                    VK_L => {
                        self.state.clear_sql_query();
                        return true;
                    }
                    VK_E => {
                        let _ = self.state.handle_hit(Hit::BtnExportCsv, 0);
                        return true;
                    }
                    VK_O => {
                        let _ = self.state.handle_hit(Hit::BtnOpenDb, 0);
                        return true;
                    }
                    VK_C => {
                        let payload = if self.state.focus == FocusTarget::SqlEditor {
                            self.state.sql_query.clone()
                        } else {
                            self.state.format_row_summary(self.state.selected_row)
                        };
                        let _ = clipboard::fs_set_text(&payload);
                        self.state
                            .set_status(StatusTone::Info, "Copied to clipboard.");
                        return true;
                    }
                    VK_V => {
                        if let Some(clip) = clipboard::fs_get_text() {
                            if self.state.mode == ViewMode::TableSchema {
                                self.state.set_mode(ViewMode::ExecuteSql);
                            }
                            self.state.focus = FocusTarget::SqlEditor;
                            insert_str_at(
                                &mut self.state.sql_query,
                                &mut self.state.sql_caret,
                                &clip,
                                SQL_MAX_BYTES,
                            );
                            return true;
                        }
                        return false;
                    }
                    _ => return false,
                }
            }

            if vk == VK_F2 {
                self.state.file_picker_open = false;
                if self.state.mode == ViewMode::TableSchema {
                    self.state.mode = ViewMode::ExecuteSql;
                }
                self.state.focus = FocusTarget::SqlEditor;
                self.state.sql_caret = self.state.sql_query.len();
                self.state
                    .set_status(StatusTone::Info, "SQL Editor focused (Ctrl+Enter to run).");
                return true;
            }

            if vk == VK_ESCAPE {
                if self.state.file_picker_open {
                    self.state.file_picker_open = false;
                    self.state
                        .set_status(StatusTone::Info, "Returned to workspace.");
                    return true;
                }
                if self.state.focus == FocusTarget::SqlEditor {
                    self.state.focus = FocusTarget::Grid;
                    self.state.set_status(StatusTone::Info, "Focus: Data Grid.");
                    return true;
                }
                return false;
            }

            match self.state.focus {
                FocusTarget::SqlEditor => self.key_sql_editor(vk, mods, input),
                FocusTarget::Grid => self.key_grid(vk),
            }
        }

        fn key_sql_editor(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            match vk {
                VK_RETURN => {
                    if self.state.mode == ViewMode::BrowseData {
                        self.run_sql_timed();
                    } else if self.state.sql_query.len() < SQL_MAX_BYTES {
                        insert_char_at(&mut self.state.sql_query, &mut self.state.sql_caret, '\n');
                    }
                    true
                }
                VK_LEFT => {
                    self.state.sql_caret =
                        prev_char_boundary(&self.state.sql_query, self.state.sql_caret);
                    true
                }
                VK_RIGHT => {
                    self.state.sql_caret =
                        next_char_boundary(&self.state.sql_query, self.state.sql_caret);
                    true
                }
                VK_HOME => {
                    self.state.sql_caret = 0;
                    true
                }
                VK_END => {
                    self.state.sql_caret = self.state.sql_query.len();
                    true
                }
                VK_BACK => {
                    delete_prev_char(&mut self.state.sql_query, &mut self.state.sql_caret);
                    true
                }
                VK_DELETE => {
                    delete_next_char(&mut self.state.sql_query, self.state.sql_caret);
                    true
                }
                VK_TAB => {
                    self.state.focus = FocusTarget::Grid;
                    true
                }
                _ => {
                    if let Some(ch) = typed_char(vk, mods, input) {
                        if self.state.sql_query.len() + ch.len_utf8() <= SQL_MAX_BYTES {
                            insert_char_at(
                                &mut self.state.sql_query,
                                &mut self.state.sql_caret,
                                ch,
                            );
                            return true;
                        }
                    }
                    false
                }
            }
        }

        fn key_grid(&mut self, vk: u16) -> bool {
            match vk {
                VK_UP => {
                    self.state.move_selected_row(-1);
                    true
                }
                VK_DOWN => {
                    self.state.move_selected_row(1);
                    true
                }
                VK_PRIOR => {
                    self.state.move_selected_row(-6);
                    true
                }
                VK_NEXT => {
                    self.state.move_selected_row(6);
                    true
                }
                VK_HOME => {
                    self.state.selected_row = 0;
                    self.state.scroll_row = 0;
                    true
                }
                VK_END => {
                    if !self.state.result.rows.is_empty() {
                        self.state.selected_row = self.state.result.rows.len() - 1;
                        self.state.ensure_selected_row_visible();
                    }
                    true
                }
                VK_TAB => {
                    let next = match self.state.mode {
                        ViewMode::BrowseData => ViewMode::ExecuteSql,
                        ViewMode::ExecuteSql => ViewMode::TableSchema,
                        ViewMode::TableSchema => ViewMode::BrowseData,
                    };
                    self.state.set_mode(next);
                    true
                }
                VK_RETURN => {
                    self.run_sql_timed();
                    true
                }
                _ => false,
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let ov = RenderOverlay {
                window_active: win.active,
                hover: self.hover,
                pressed: self.pressed,
            };
            {
                let mut surf = client.surface_mut(win);
                ui::paint(&mut surf, font, &self.state, &ov);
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
        s[idx..]
            .chars()
            .next()
            .map(|ch| idx + ch.len_utf8())
            .unwrap_or(s.len())
    }

    fn insert_char_at(s: &mut String, caret: &mut usize, ch: char) {
        let pos = clamp_boundary(s, *caret);
        s.insert(pos, ch);
        *caret = pos + ch.len_utf8();
    }

    fn insert_str_at(s: &mut String, caret: &mut usize, add: &str, max_bytes: usize) {
        for ch in add.chars() {
            if ch == '\r' || (ch.is_control() && ch != '\n') {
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
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "TableDB SQL Studio",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win);
        let mut last_win_pos = (win.x, win.y);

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
                    UiEvent::SemanticAct(act) => {
                        let mutated = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, action| {
                                let outcome = handle_semantic_act(&mut app.state, nid, action);
                                app.flush_effect();
                                outcome
                            },
                        );
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if app.handle_key(k.vk, k.modifiers, k.input) {
                            app.flush_effect();
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = app.hit_at(p.x, p.y);
                            app.hover = hit;
                            app.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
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
                                let hit = app.hit_at(p.x, p.y);
                                if app.hover != hit {
                                    app.hover = hit;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.pressed.take() {
                                let now = app.hit_at(p.x, p.y);
                                app.hover = now;
                                if now == Some(target) {
                                    if matches!(target, Hit::BtnRunSql | Hit::PresetBtn(_)) {
                                        let t0 = syscall::clock_ns();
                                        let _ = app.state.handle_hit(target, 0);
                                        let us = syscall::clock_ns().saturating_sub(t0) / 1000;
                                        app.state.result.elapsed_us = us;
                                        if app.state.status_tone != StatusTone::Error {
                                            app.state.exec_status = app.state.result.format_timing();
                                        }
                                    } else {
                                        let _ = app.state.handle_hit(target, 0);
                                    }
                                    app.flush_effect();
                                }
                                redraw = true;
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if app.state.layout.main_pane.contains_point(p.x, p.y)
                                && !app.state.file_picker_open
                                && app.state.mode != ViewMode::TableSchema
                            {
                                if p.wheel < 0 {
                                    app.state.scroll_grid(3);
                                } else if p.wheel > 0 {
                                    app.state.scroll_grid(-3);
                                }
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
                app.publish_semantic(&mut client, &win);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                app.publish_semantic(&mut client, &win);
                last_win_pos = (win.x, win.y);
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
