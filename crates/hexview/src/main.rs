//! HexView — Native FreeModOS `uitk` Rust hex editor and live binary data inspector.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod formats;
mod ieee754;
mod semantic;
#[cfg(target_os = "none")]
mod fs_os;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        join_path, parent_home_dir, EditPane, HexViewState, HitTarget, Layout, SearchMode,
        SidebarTab, StatusTone, APPDATA_DIR, COLS, FILE_VISIBLE_ROWS, SAMPLES_DIR,
        STRUCT_VISIBLE_ROWS, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::fs_os;
    use crate::semantic::{
        self, merge_semantic_log, SemanticEffect, NID_APP_CTL, NODE_APPEND_ROW_BTN, NODE_BIT_BASE,
        NODE_BMK_ADD_BTN, NODE_BMK_BTN, NODE_BMK_DEL_BTN, NODE_BMK_ROW_BASE, NODE_COPY_BTN,
        NODE_ENDIAN_BTN, NODE_FILES_HOME_BTN, NODE_FILES_NEW_BTN, NODE_FILES_REFRESH_BTN,
        NODE_FILES_SAMPLES_BTN, NODE_FILES_SAVEAS_BTN, NODE_FILES_SCROLL, NODE_FILES_UP_BTN,
        NODE_FILE_ROW_BASE, NODE_FIND_BTN, NODE_HEX_DOCUMENT, NODE_HEX_SCROLLBAR,
        NODE_INSP_ENDIAN_BTN, NODE_INSP_ROW_BASE, NODE_NEXT_BTN, NODE_PRESET_DATA,
        NODE_PRESET_ELF64, NODE_PRESET_PE64, NODE_PRESET_PNG, NODE_QUICK_JUMP_0, NODE_QUICK_JUMP_1,
        NODE_REDO_BTN, NODE_SAVE_BTN, NODE_SEARCH_INPUT, NODE_SEARCH_MODE_BTN, NODE_STRUCT_ROW_BASE,
        NODE_STRUCT_SCROLL, NODE_TAB_FILES, NODE_TAB_INSPECT, NODE_TAB_STRUCT, NODE_UNDO_BTN,
        NODE_ZERO_SEL_BTN,
    };
    use crate::ui::{self, PointerUi};

    const VK_F3: u16 = 0x72;
    const VK_F5: u16 = 0x74;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    struct App {
        state: HexViewState,
        pointer: PointerUi,
        drag_win: Option<(i32, i32)>,
        drag_select: Option<EditPane>,
        drag_scroll: bool,
        semantic_hash: u64,
    }

    fn key_ascii(vk: u16, mods: u32) -> Option<u8> {
        match vk {
            0x60..=0x69 => Some(b'0' + (vk - 0x60) as u8),
            _ => vk_to_ascii(vk, mods),
        }
    }

    fn hex_nibble_from_ascii(ch: u8) -> Option<u8> {
        match ch {
            b'0'..=b'9' => Some(ch - b'0'),
            b'a'..=b'f' => Some(ch - b'a' + 10),
            b'A'..=b'F' => Some(ch - b'A' + 10),
            _ => None,
        }
    }

    fn copy_text(client: &mut GuiClient, text: &str) {
        if client.clipboard_set_text(text).is_err() {
            let _ = uitk::clipboard::fs_set_text(text);
        }
    }

    impl App {
        fn new() -> Self {
            let ts = now_ms();
            let _ = fs_os::seed_samples();
            let mut state = HexViewState::new_default_at(ts);
            if let Some(saved) = fs_os::load_state_text() {
                state.apply_serialized_state(&saved);
                state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "state.load",
                    crate::engine::STATE_PATH,
                    &format!("endian={}", state.endian.short()),
                );
            }
            let mut app = Self {
                state,
                pointer: PointerUi::default(),
                drag_win: None,
                drag_select: None,
                drag_scroll: false,
                semantic_hash: 0,
            };
            app.refresh_file_list(false, LogActor::App);
            app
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
                "hexview",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn apply_semantic_effect(&mut self, client: &mut GuiClient, eff: SemanticEffect) {
            match eff {
                SemanticEffect::PersistState => {
                    self.persist_state(LogActor::Agent);
                }
                SemanticEffect::SaveBuffer { force_appdata } => {
                    self.save_current_buffer(force_appdata, LogActor::Agent);
                }
                SemanticEffect::CopySelection => {
                    let hex = self.state.selected_hex_string();
                    if !hex.is_empty() {
                        copy_text(client, &hex);
                    }
                }
                SemanticEffect::CopyInspectorRow(row) => {
                    let insp = self.state.inspect_cursor();
                    let (_lbl, val, _span) = insp.row_entry(row);
                    if val != "--" {
                        copy_text(client, val);
                    }
                }
                SemanticEffect::RefreshFileList { notify } => {
                    self.refresh_file_list(notify, LogActor::Agent);
                    if self.state.dirty_state_persist {
                        self.persist_state(LogActor::Agent);
                    }
                }
                SemanticEffect::NavigateSamplesDir => {
                    let _ = fs_os::seed_samples();
                    self.refresh_file_list(true, LogActor::Agent);
                    self.persist_state(LogActor::Agent);
                }
                SemanticEffect::OpenFileEntry(idx) => {
                    self.open_file_entry(idx, LogActor::Agent);
                }
            }
        }

        fn persist_state(&mut self, actor: LogActor) {
            let ts = now_ms();
            let text = self.state.serialize_state();
            fs_os::save_state_text(&text);
            self.state.dirty_state_persist = false;
            self.state.sem_log.log_file(
                ts,
                actor,
                "state.save",
                crate::engine::STATE_PATH,
                &format!("{}B", text.len()),
            );
        }

        fn refresh_file_list(&mut self, notify: bool, actor: LogActor) {
            let ts = now_ms();
            match fs_os::list_directory(&self.state.browse_dir) {
                Ok(entries) => {
                    self.state.file_entries = entries;
                    let max_s = self.state.file_entries.len().saturating_sub(FILE_VISIBLE_ROWS);
                    self.state.file_scroll = self.state.file_scroll.min(max_s);
                    let cnt = self.state.file_entries.len();
                    let dir = self.state.browse_dir.clone();
                    self.state
                        .sem_log
                        .log_file(ts, actor, "dir.list", &dir, &format!("{cnt} items"));
                    if notify {
                        self.state
                            .set_status(StatusTone::Info, format!("Listed {cnt} items in {dir}"));
                    }
                }
                Err(_) => {
                    let prev_dir = self.state.browse_dir.clone();
                    self.state
                        .sem_log
                        .log_error(ts, NODE_FILES_REFRESH_BTN, "dir.list", &prev_dir, "read failed");
                    if self.state.browse_dir != "/home" {
                        self.state.browse_dir = String::from("/home");
                        if let Ok(entries) = fs_os::list_directory("/home") {
                            self.state.file_entries = entries;
                            self.state.file_scroll = 0;
                            return;
                        }
                    }
                    self.state.file_entries.clear();
                }
            }
        }

        fn save_current_buffer(&mut self, force_appdata: bool, actor: LogActor) {
            let ts = now_ms();
            let _ = fs_os::ensure_appdata_dirs();
            let target = if !force_appdata {
                self.state
                    .disk_path
                    .clone()
                    .unwrap_or_else(|| join_path(APPDATA_DIR, &self.state.file_name))
            } else {
                let base = if self.state.file_name.is_empty() {
                    "hexview_out.bin"
                } else {
                    self.state.file_name.as_str()
                };
                join_path(APPDATA_DIR, base)
            };
            match fs_os::write_file_bytes(&target, &self.state.data) {
                Ok(()) => {
                    let len = self.state.data.len();
                    self.state.mark_saved(Some(target.clone()));
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "file.save",
                        &target,
                        &format!("{len}B"),
                    );
                    self.state
                        .set_status(StatusTone::Ok, format!("Saved {len} bytes to {target}"));
                    self.refresh_file_list(false, actor);
                    self.persist_state(actor);
                }
                Err(e) => {
                    let msg = format!("Save failed ({target}): {e}");
                    self.state
                        .sem_log
                        .log_error(ts, NODE_SAVE_BTN, "file.save", &target, &msg);
                    self.state.set_status(StatusTone::Error, msg);
                }
            }
        }

        fn open_file_entry(&mut self, idx: usize, actor: LogActor) {
            let ts = now_ms();
            let Some(ent) = self.state.file_entries.get(idx).cloned() else {
                return;
            };
            let full = join_path(&self.state.browse_dir, &ent.name);
            if ent.is_dir {
                self.state.browse_dir = full;
                self.state.file_scroll = 0;
                self.refresh_file_list(true, actor);
                self.persist_state(actor);
                return;
            }
            match fs_os::load_binary_file(&full) {
                Ok((bytes, truncated)) => {
                    let len = bytes.len();
                    self.state.load_buffer(ent.name.clone(), Some(full.clone()), None, bytes);
                    let note = if truncated { " (capped 256 KiB)" } else { "" };
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "file.open",
                        &full,
                        &format!("{len}B {}", self.state.analysis.badge),
                    );
                    self.state.set_status(
                        StatusTone::Ok,
                        format!(
                            "Opened {} ({len} B{note}) — {}",
                            ent.name, self.state.analysis.badge
                        ),
                    );
                }
                Err(e) => {
                    self.state
                        .sem_log
                        .log_error(ts, NODE_FILE_ROW_BASE, "file.open", &full, &e);
                    self.state.set_status(StatusTone::Error, e);
                }
            }
        }

        fn update_scroll_from_y(&mut self, y: i32) {
            let sb = Layout::HEX_SCROLLBAR;
            let max_s = self.state.max_scroll_row();
            if max_s == 0 {
                self.state.scroll_row = 0;
                return;
            }
            let rel = (y - sb.top).clamp(0, sb.height().max(1));
            let row = (rel as usize * max_s) / (sb.height().max(1) as usize);
            self.state.scroll_row = row.min(max_s);
            let sr = self.state.scroll_row;
            self.state.sem_log.log_human(
                now_ms(),
                NODE_HEX_SCROLLBAR,
                "scroll.drag",
                "Hex Scrollbar",
                &format!("row={sr}"),
            );
        }

        fn log_human_hit(&mut self, hit: HitTarget, ts: u64) {
            use crate::formats::PresetKind;
            let (nid, verb, target) = match hit {
                HitTarget::Preset(PresetKind::Elf64) => (NODE_PRESET_ELF64, "click", "ELF64"),
                HitTarget::Preset(PresetKind::Pe64) => (NODE_PRESET_PE64, "click", "PE32+"),
                HitTarget::Preset(PresetKind::Png) => (NODE_PRESET_PNG, "click", "PNG"),
                HitTarget::Preset(PresetKind::Vectors) => (NODE_PRESET_DATA, "click", "DATA"),
                HitTarget::SearchModeBtn => (NODE_SEARCH_MODE_BTN, "toggle", "Search Mode"),
                HitTarget::SearchInput => (NODE_SEARCH_INPUT, "focus", "Search Input"),
                HitTarget::FindBtn => (NODE_FIND_BTN, "click", "Find"),
                HitTarget::NextBtn => (NODE_NEXT_BTN, "click", "Next Match"),
                HitTarget::EndianBtn => (NODE_ENDIAN_BTN, "toggle", "Endianness"),
                HitTarget::InspectorEndianBadge => (NODE_INSP_ENDIAN_BTN, "toggle", "Endianness"),
                HitTarget::UndoBtn => (NODE_UNDO_BTN, "click", "Undo"),
                HitTarget::RedoBtn => (NODE_REDO_BTN, "click", "Redo"),
                HitTarget::SaveBtn => (NODE_SAVE_BTN, "click", "Save File"),
                HitTarget::CopyBtn => (NODE_COPY_BTN, "click", "Copy Hex"),
                HitTarget::BookmarkBtn => (NODE_BMK_BTN, "toggle", "Bookmark"),
                HitTarget::BookmarkAddBtn => (NODE_BMK_ADD_BTN, "click", "Add Bookmark"),
                HitTarget::BookmarkDelBtn => (NODE_BMK_DEL_BTN, "click", "Delete Bookmark"),
                HitTarget::HexCell(_) => (NODE_HEX_DOCUMENT, "click", "Hex Cell"),
                HitTarget::AsciiCell(_) => (NODE_HEX_DOCUMENT, "click", "ASCII Cell"),
                HitTarget::Scrollbar => (NODE_HEX_SCROLLBAR, "scroll", "Hex Scrollbar"),
                HitTarget::SidebarTab(SidebarTab::Inspect) => (NODE_TAB_INSPECT, "select", "Inspect"),
                HitTarget::SidebarTab(SidebarTab::Struct) => (NODE_TAB_STRUCT, "select", "Struct"),
                HitTarget::SidebarTab(SidebarTab::Files) => (NODE_TAB_FILES, "select", "Files"),
                HitTarget::InspectorBit(b) => {
                    (NODE_BIT_BASE + (7 - b) as u32, "toggle", "Inspector Bit")
                }
                HitTarget::InspectorRow(r) => (NODE_INSP_ROW_BASE + r as u32, "select", "Inspector"),
                HitTarget::QuickJump(0) => (NODE_QUICK_JUMP_0, "click", "Quick Jump 1"),
                HitTarget::QuickJump(_) => (NODE_QUICK_JUMP_1, "click", "Quick Jump 2"),
                HitTarget::AppendRowBtn => (NODE_APPEND_ROW_BTN, "click", "Append +16B"),
                HitTarget::ZeroSelBtn => (NODE_ZERO_SEL_BTN, "click", "Zero Selection"),
                HitTarget::StructRow(_) => (NODE_STRUCT_ROW_BASE, "select", "Struct Field"),
                HitTarget::BookmarkRow(i) => (NODE_BMK_ROW_BASE + i as u32, "select", "Bookmark"),
                HitTarget::FilesUpBtn => (NODE_FILES_UP_BTN, "click", "Dir Up"),
                HitTarget::FilesHomeBtn => (NODE_FILES_HOME_BTN, "click", "Dir /home"),
                HitTarget::FilesSamplesBtn => (NODE_FILES_SAMPLES_BTN, "click", "Dir Samples"),
                HitTarget::FilesNewBtn => (NODE_FILES_NEW_BTN, "click", "New Buffer"),
                HitTarget::FileRow(_) => (NODE_FILE_ROW_BASE, "open", "File Entry"),
                HitTarget::FilesSaveAsBtn => (NODE_FILES_SAVEAS_BTN, "click", "Save to /home"),
                HitTarget::FilesRefreshBtn => (NODE_FILES_REFRESH_BTN, "click", "Refresh Files"),
            };
            self.state
                .sem_log
                .log_human(ts, nid, verb, target, &self.state.status_msg.clone());
        }

        fn handle_click(&mut self, client: &mut GuiClient, hit: HitTarget, shift: bool) {
            let ts = now_ms();
            self.state.set_clock_ms(ts);
            if hit != HitTarget::SearchInput {
                self.state.search_focused = false;
            }
            match hit {
                HitTarget::Preset(kind) => {
                    self.state.load_preset(kind, None);
                    self.persist_state(LogActor::Human);
                }
                HitTarget::SearchModeBtn => {
                    self.state.search_mode = self.state.search_mode.next();
                    self.state.search_matches.clear();
                    self.state.active_match = None;
                    if !self.state.search_query.is_empty() && self.state.search_mode != SearchMode::Goto {
                        self.state.run_search(true);
                    } else {
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Search mode: {}", self.state.search_mode.label()),
                        );
                    }
                }
                HitTarget::SearchInput => {
                    self.state.search_focused = true;
                    self.state.set_status(
                        StatusTone::Info,
                        format!("{} mode — type pattern and press Enter", self.state.search_mode.label()),
                    );
                }
                HitTarget::FindBtn => {
                    self.state.run_search(true);
                }
                HitTarget::NextBtn => {
                    self.state.next_match();
                }
                HitTarget::EndianBtn | HitTarget::InspectorEndianBadge => {
                    self.state.endian = self.state.endian.toggle();
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Byte order set to {}", self.state.endian.label()),
                    );
                    self.persist_state(LogActor::Human);
                }
                HitTarget::UndoBtn => {
                    let _ = self.state.undo();
                }
                HitTarget::RedoBtn => {
                    let _ = self.state.redo();
                }
                HitTarget::SaveBtn => {
                    self.save_current_buffer(false, LogActor::Human);
                }
                HitTarget::CopyBtn => {
                    let hex = self.state.selected_hex_string();
                    if !hex.is_empty() {
                        copy_text(client, &hex);
                        let (s, e) = self.state.selection_range();
                        self.state.set_status(
                            StatusTone::Ok,
                            format!("Copied {} hex byte(s) to clipboard", e - s + 1),
                        );
                    }
                }
                HitTarget::BookmarkBtn | HitTarget::BookmarkAddBtn => {
                    self.state.toggle_bookmark_at_cursor();
                    self.persist_state(LogActor::Human);
                }
                HitTarget::BookmarkDelBtn => {
                    self.state.delete_selected_bookmark();
                    self.persist_state(LogActor::Human);
                }
                HitTarget::HexCell(off) => {
                    self.state.edit_pane = EditPane::Hex;
                    self.state.set_cursor(off, shift);
                }
                HitTarget::AsciiCell(off) => {
                    self.state.edit_pane = EditPane::Ascii;
                    self.state.set_cursor(off, shift);
                }
                HitTarget::Scrollbar => {}
                HitTarget::SidebarTab(tab) => {
                    self.state.sidebar_tab = tab;
                    if tab == SidebarTab::Files {
                        self.refresh_file_list(false, LogActor::Human);
                    }
                }
                HitTarget::InspectorBit(bit) => {
                    let _ = self.state.toggle_bit(bit);
                }
                HitTarget::InspectorRow(idx) => {
                    let insp = self.state.inspect_cursor();
                    let (label, val, span) = insp.row_entry(idx);
                    if val != "--" {
                        let text = String::from(val);
                        let off = self.state.cursor;
                        self.state.select_span(off, span);
                        copy_text(client, &text);
                        self.state.set_status(
                            StatusTone::Ok,
                            format!("Selected {label} ({span} B) & copied: {text}"),
                        );
                    }
                }
                HitTarget::QuickJump(idx) => {
                    if let Some(r) = self.state.quick_jump_region(idx).cloned() {
                        self.state.select_span(r.offset, r.len);
                        self.state.set_status(
                            StatusTone::Ok,
                            format!("Jumped to {} @ 0x{:04X} ({} B)", r.name, r.offset, r.len),
                        );
                    }
                }
                HitTarget::AppendRowBtn => {
                    let _ = self.state.append_row();
                }
                HitTarget::ZeroSelBtn => {
                    let _ = self.state.zero_selection();
                }
                HitTarget::StructRow(idx) => {
                    if let Some(r) = self.state.analysis.regions.get(idx).cloned() {
                        self.state.select_span(r.offset, r.len);
                        self.state.set_status(
                            StatusTone::Ok,
                            format!("{} [0x{:04X}..+{}]: {}", r.name, r.offset, r.len, r.value),
                        );
                    }
                }
                HitTarget::BookmarkRow(idx) => {
                    if let Some(bm) = self.state.bookmarks.get(idx).cloned() {
                        self.state.selected_bookmark = Some(idx);
                        self.state.select_span(bm.offset, bm.len);
                        self.state.set_status(
                            StatusTone::Ok,
                            format!("Jumped to bookmark '{}' @ 0x{:04X}", bm.label, bm.offset),
                        );
                    }
                }
                HitTarget::FilesUpBtn => {
                    self.state.browse_dir = parent_home_dir(&self.state.browse_dir);
                    self.state.file_scroll = 0;
                    self.refresh_file_list(true, LogActor::Human);
                    self.persist_state(LogActor::Human);
                }
                HitTarget::FilesHomeBtn => {
                    self.state.browse_dir = String::from("/home");
                    self.state.file_scroll = 0;
                    self.refresh_file_list(true, LogActor::Human);
                    self.persist_state(LogActor::Human);
                }
                HitTarget::FilesSamplesBtn => {
                    let _ = fs_os::seed_samples();
                    self.state.browse_dir = String::from(SAMPLES_DIR);
                    self.state.file_scroll = 0;
                    self.refresh_file_list(true, LogActor::Human);
                    self.persist_state(LogActor::Human);
                }
                HitTarget::FilesNewBtn => {
                    self.state.new_empty_buffer(256);
                }
                HitTarget::FileRow(idx) => {
                    self.open_file_entry(idx, LogActor::Human);
                }
                HitTarget::FilesSaveAsBtn => {
                    self.save_current_buffer(true, LogActor::Human);
                }
                HitTarget::FilesRefreshBtn => {
                    self.refresh_file_list(true, LogActor::Human);
                }
            }
            self.log_human_hit(hit, ts);
        }

        fn handle_key(&mut self, client: &mut GuiClient, vk: u16, mods: u32) -> bool {
            let ts = now_ms();
            self.state.set_clock_ms(ts);
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let alt = (mods & MOD_ALT) != 0;

            if alt {
                match vk {
                    0x31 => {
                        self.state.sidebar_tab = SidebarTab::Inspect;
                        self.state.sem_log.log_human(ts, NODE_TAB_INSPECT, "shortcut", "Alt+1", "Inspect");
                        return true;
                    }
                    0x32 => {
                        self.state.sidebar_tab = SidebarTab::Struct;
                        self.state.sem_log.log_human(ts, NODE_TAB_STRUCT, "shortcut", "Alt+2", "Struct");
                        return true;
                    }
                    0x33 => {
                        self.state.sidebar_tab = SidebarTab::Files;
                        self.refresh_file_list(false, LogActor::Human);
                        self.state.sem_log.log_human(ts, NODE_TAB_FILES, "shortcut", "Alt+3", "Files");
                        return true;
                    }
                    _ => return false,
                }
            }

            if ctrl {
                match vk {
                    0x46 => {
                        if self.state.search_mode == SearchMode::Goto {
                            self.state.search_mode = SearchMode::Hex;
                        }
                        self.state.search_focused = true;
                        self.state.set_status(StatusTone::Info, "Search active — enter hex or switch to TXT");
                        self.state.sem_log.log_human(ts, NODE_SEARCH_INPUT, "shortcut", "Ctrl+F", "Search");
                        return true;
                    }
                    0x47 => {
                        self.state.search_mode = SearchMode::Goto;
                        self.state.search_focused = true;
                        self.state.set_status(StatusTone::Info, "Goto offset — enter 0xHEX or decimal + Enter");
                        self.state.sem_log.log_human(ts, NODE_SEARCH_INPUT, "shortcut", "Ctrl+G", "Goto");
                        return true;
                    }
                    0x41 => {
                        if !self.state.search_focused {
                            let _ = self.state.select_all();
                            self.state.sem_log.log_human(ts, NODE_HEX_DOCUMENT, "shortcut", "Ctrl+A", "Select All");
                            return true;
                        }
                        return false;
                    }
                    0x4D => {
                        self.state.search_mode = self.state.search_mode.next();
                        self.state.search_matches.clear();
                        self.state.active_match = None;
                        if !self.state.search_query.is_empty() && self.state.search_mode != SearchMode::Goto {
                            self.state.run_search(true);
                        } else {
                            self.state.set_status(
                                StatusTone::Info,
                                format!("Search mode: {}", self.state.search_mode.label()),
                            );
                        }
                        self.state.sem_log.log_human(ts, NODE_SEARCH_MODE_BTN, "shortcut", "Ctrl+M", self.state.search_mode.label());
                        return true;
                    }
                    0x4F => {
                        self.state.search_focused = false;
                        self.state.sidebar_tab = SidebarTab::Files;
                        self.refresh_file_list(true, LogActor::Human);
                        self.state.sem_log.log_human(ts, NODE_TAB_FILES, "shortcut", "Ctrl+O", "Files");
                        return true;
                    }
                    0x53 => {
                        self.save_current_buffer(false, LogActor::Human);
                        self.state.sem_log.log_human(ts, NODE_SAVE_BTN, "shortcut", "Ctrl+S", "Save");
                        return true;
                    }
                    0x5A => {
                        let _ = self.state.undo();
                        self.state.sem_log.log_human(ts, NODE_UNDO_BTN, "shortcut", "Ctrl+Z", "Undo");
                        return true;
                    }
                    0x59 => {
                        let _ = self.state.redo();
                        self.state.sem_log.log_human(ts, NODE_REDO_BTN, "shortcut", "Ctrl+Y", "Redo");
                        return true;
                    }
                    0x45 => {
                        self.state.endian = self.state.endian.toggle();
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Byte order: {}", self.state.endian.label()),
                        );
                        self.persist_state(LogActor::Human);
                        self.state.sem_log.log_human(ts, NODE_ENDIAN_BTN, "shortcut", "Ctrl+E", self.state.endian.short());
                        return true;
                    }
                    0x42 => {
                        self.state.toggle_bookmark_at_cursor();
                        self.persist_state(LogActor::Human);
                        self.state.sem_log.log_human(ts, NODE_BMK_BTN, "shortcut", "Ctrl+B", "Bookmark");
                        return true;
                    }
                    0x43 => {
                        let hex = self.state.selected_hex_string();
                        if !hex.is_empty() {
                            copy_text(client, &hex);
                            self.state.set_status(StatusTone::Ok, "Copied selected hex bytes.");
                            self.state.sem_log.log_human(ts, NODE_COPY_BTN, "shortcut", "Ctrl+C", "Copy");
                        }
                        return true;
                    }
                    VK_HOME => {
                        self.state.set_cursor(0, shift);
                        return true;
                    }
                    VK_END => {
                        let end = self.state.data.len().saturating_sub(1);
                        self.state.set_cursor(end, shift);
                        return true;
                    }
                    _ => return false,
                }
            }

            if vk == VK_F3 {
                self.state.next_match();
                self.state.sem_log.log_human(ts, NODE_NEXT_BTN, "shortcut", "F3", "Next Match");
                return true;
            }
            if vk == VK_F5 && self.state.sidebar_tab == SidebarTab::Files {
                self.refresh_file_list(true, LogActor::Human);
                self.state.sem_log.log_human(ts, NODE_FILES_REFRESH_BTN, "shortcut", "F5", "Refresh");
                return true;
            }

            // Focused Search/Goto text input handling
            if self.state.search_focused {
                match vk {
                    VK_ESCAPE => {
                        self.state.search_focused = false;
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Focus: {} editor", self.state.edit_pane.short()),
                        );
                        return true;
                    }
                    VK_RETURN => {
                        if self.state.search_mode == SearchMode::Goto {
                            self.state.run_search(true);
                            self.state.search_focused = false;
                        } else if !self.state.search_matches.is_empty() {
                            self.state.next_match();
                        } else {
                            self.state.run_search(true);
                        }
                        return true;
                    }
                    VK_DELETE => {
                        self.state.search_query.clear();
                        self.state.search_matches.clear();
                        self.state.active_match = None;
                        self.state.set_status(StatusTone::Info, "Cleared search query.");
                        return true;
                    }
                    VK_BACK => {
                        self.state.search_query.pop();
                        if self.state.search_query.is_empty() {
                            self.state.search_matches.clear();
                            self.state.active_match = None;
                        } else if self.state.search_mode != SearchMode::Goto {
                            self.state.run_search(true);
                        }
                        return true;
                    }
                    VK_TAB => {
                        if shift {
                            self.state.search_mode = self.state.search_mode.next();
                            if !self.state.search_query.is_empty() && self.state.search_mode != SearchMode::Goto {
                                self.state.run_search(true);
                            } else {
                                self.state.set_status(
                                    StatusTone::Info,
                                    format!("Search mode: {}", self.state.search_mode.label()),
                                );
                            }
                        } else {
                            self.state.search_focused = false;
                            self.state.set_status(
                                StatusTone::Info,
                                format!("Focus: {} editor (Tab toggles HEX/ASC)", self.state.edit_pane.short()),
                            );
                        }
                        return true;
                    }
                    _ => {
                        if let Some(ch) = key_ascii(vk, mods) {
                            if (0x20..=0x7E).contains(&ch) && self.state.search_query.len() < 48 {
                                self.state.search_query.push(ch as char);
                                if self.state.search_mode != SearchMode::Goto {
                                    self.state.run_search(true);
                                }
                                return true;
                            }
                        }
                        return false;
                    }
                }
            }

            // Main Hex/ASCII navigation & byte editing
            match vk {
                VK_ESCAPE => {
                    if self.state.sel_anchor.is_some() || self.state.low_nibble {
                        self.state.sel_anchor = None;
                        self.state.low_nibble = false;
                        self.state.set_status(StatusTone::Info, "Selection cleared.");
                    } else if !self.state.search_matches.is_empty() {
                        self.state.search_matches.clear();
                        self.state.active_match = None;
                        self.state.set_status(StatusTone::Info, "Cleared search highlights.");
                    }
                    return true;
                }
                VK_TAB => {
                    if shift {
                        self.state.sidebar_tab = match self.state.sidebar_tab {
                            SidebarTab::Inspect => SidebarTab::Struct,
                            SidebarTab::Struct => SidebarTab::Files,
                            SidebarTab::Files => SidebarTab::Inspect,
                        };
                        if self.state.sidebar_tab == SidebarTab::Files {
                            self.refresh_file_list(false, LogActor::Human);
                        }
                        let name = match self.state.sidebar_tab {
                            SidebarTab::Inspect => "Inspect",
                            SidebarTab::Struct => "Struct",
                            SidebarTab::Files => "Files",
                        };
                        self.state.set_status(StatusTone::Info, format!("Sidebar tab: {name}"));
                    } else {
                        self.state.edit_pane = self.state.edit_pane.toggle();
                        self.state.low_nibble = false;
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Active edit pane: {}", self.state.edit_pane.short()),
                        );
                    }
                    return true;
                }
                VK_LEFT => {
                    self.state.move_cursor_delta(-1, shift);
                    return true;
                }
                VK_RIGHT => {
                    self.state.move_cursor_delta(1, shift);
                    return true;
                }
                VK_UP => {
                    self.state.move_cursor_delta(-(COLS as isize), shift);
                    return true;
                }
                VK_DOWN => {
                    self.state.move_cursor_delta(COLS as isize, shift);
                    return true;
                }
                VK_PRIOR => {
                    self.state.move_cursor_delta(-((VISIBLE_ROWS * COLS) as isize), shift);
                    return true;
                }
                VK_NEXT => {
                    self.state.move_cursor_delta((VISIBLE_ROWS * COLS) as isize, shift);
                    return true;
                }
                VK_HOME => {
                    let row_start = (self.state.cursor / COLS) * COLS;
                    self.state.set_cursor(row_start, shift);
                    return true;
                }
                VK_END => {
                    let row_end = ((self.state.cursor / COLS) * COLS + COLS - 1)
                        .min(self.state.data.len().saturating_sub(1));
                    self.state.set_cursor(row_end, shift);
                    return true;
                }
                VK_DELETE => {
                    let _ = self.state.zero_selection();
                    return true;
                }
                VK_BACK => {
                    if self.state.low_nibble {
                        self.state.low_nibble = false;
                    } else {
                        self.state.move_cursor_delta(-1, false);
                    }
                    return true;
                }
                _ => {
                    let Some(ch) = key_ascii(vk, mods) else {
                        return false;
                    };
                    match self.state.edit_pane {
                        EditPane::Hex => {
                            if let Some(nib) = hex_nibble_from_ascii(ch) {
                                let ok = self.state.input_hex_nibble(nib);
                                if ok {
                                    self.state.sem_log.log_human(
                                        ts,
                                        NODE_HEX_DOCUMENT,
                                        "edit.hex",
                                        "Hex Buffer",
                                        &format!("@0x{:04X}", self.state.cursor),
                                    );
                                }
                                return ok;
                            }
                            false
                        }
                        EditPane::Ascii => {
                            if (0x20..=0x7E).contains(&ch) {
                                let ok = self.state.input_ascii_byte(ch);
                                if ok {
                                    self.state.sem_log.log_human(
                                        ts,
                                        NODE_HEX_DOCUMENT,
                                        "edit.ascii",
                                        "ASCII Buffer",
                                        &format!("@0x{:04X}", self.state.cursor),
                                    );
                                }
                                return ok;
                            }
                            false
                        }
                    }
                }
            }
        }

        fn handle_wheel(&mut self, x: i32, y: i32, wheel: i32) -> bool {
            let ts = now_ms();
            let dir: isize = if wheel > 0 { -3 } else if wheel < 0 { 3 } else { return false };
            if Layout::HEX_PANEL.contains_point(x, y) {
                self.state.scroll_by(dir);
                let sr = self.state.scroll_row;
                self.state.sem_log.log_human(
                    ts,
                    NODE_HEX_DOCUMENT,
                    "wheel.scroll",
                    "Hex/ASCII Buffer",
                    &format!("row={sr}"),
                );
                return true;
            }
            if Layout::SIDEBAR.contains_point(x, y) {
                match self.state.sidebar_tab {
                    SidebarTab::Struct => {
                        let max_s = self
                            .state
                            .analysis
                            .regions
                            .len()
                            .saturating_sub(STRUCT_VISIBLE_ROWS) as isize;
                        let next = (self.state.struct_scroll as isize + dir).clamp(0, max_s);
                        self.state.struct_scroll = next as usize;
                        self.state.sem_log.log_human(
                            ts,
                            NODE_STRUCT_SCROLL,
                            "wheel.scroll",
                            "Parsed Structure List",
                            &format!("offset={}", self.state.struct_scroll),
                        );
                        return true;
                    }
                    SidebarTab::Files => {
                        let max_s = self
                            .state
                            .file_entries
                            .len()
                            .saturating_sub(FILE_VISIBLE_ROWS) as isize;
                        let next = (self.state.file_scroll as isize + dir).clamp(0, max_s);
                        self.state.file_scroll = next as usize;
                        self.state.sem_log.log_human(
                            ts,
                            NODE_FILES_SCROLL,
                            "wheel.scroll",
                            "Files Directory List",
                            &format!("offset={}", self.state.file_scroll),
                        );
                        return true;
                    }
                    SidebarTab::Inspect => {}
                }
            }
            false
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, win.active, &self.state, self.pointer);
            drop(surf);
            let _ = client.commit_full(win);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "HexView",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = App::new();
        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
        let mut last_win_pos = (win.x, win.y);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        if app.state.dirty_state_persist {
                            app.persist_state(LogActor::App);
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if app.state.dirty_state_persist {
                            app.persist_state(LogActor::Human);
                        }
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.pointer = PointerUi::default();
                            app.drag_win = None;
                            app.drag_select = None;
                            app.drag_scroll = false;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        app.state.set_clock_ms(ts);
                        let pre_tree = semantic::build_semantic_tree(&app.state);
                        let act_id = act.act_id;
                        let mut pending_effect: Option<SemanticEffect> = None;
                        let mut dispatch_log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("hexview"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut dispatch_log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) = semantic::handle_semantic_act_with_effect(
                                    &mut app.state,
                                    nid,
                                    action,
                                );
                                if outcome == app_semantic::SemanticOutcome::Ok {
                                    pending_effect = eff;
                                }
                                outcome
                            },
                        );
                        let inner_log = core::mem::replace(&mut app.state.sem_log, dispatch_log);
                        merge_semantic_log(&mut app.state.sem_log, &inner_log, act_id);
                        if let Some(eff) = pending_effect {
                            app.apply_semantic_effect(&mut client, eff);
                        }
                        if mutated {
                            if app.state.dirty_state_persist {
                                app.persist_state(LogActor::Agent);
                            }
                            redraw = true;
                        }
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            if app.state.dirty_state_persist {
                                app.persist_state(LogActor::Human);
                            }
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(&mut client, k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if app.state.dirty_state_persist {
                                    app.persist_state(LogActor::Human);
                                }
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.drag_win = Some((p.x, p.y));
                                redraw = true;
                                continue;
                            }
                            let hit = Layout::hit_test(&app.state, p.x, p.y);
                            app.pointer.hover = hit;
                            app.pointer.pressed = hit;
                            let shift = (p.buttons & winproto::MK_SHIFT) != 0;
                            match hit {
                                Some(HitTarget::Scrollbar) => {
                                    app.drag_scroll = true;
                                    app.update_scroll_from_y(p.y);
                                    redraw = true;
                                }
                                Some(HitTarget::HexCell(off)) => {
                                    app.state.search_focused = false;
                                    app.state.edit_pane = EditPane::Hex;
                                    app.state.set_cursor(off, shift);
                                    app.drag_select = Some(EditPane::Hex);
                                    app.state.sem_log.log_human(
                                        now_ms(),
                                        NODE_HEX_DOCUMENT,
                                        "select.hex",
                                        "Hex/ASCII Buffer",
                                        &format!("0x{off:04X}"),
                                    );
                                    redraw = true;
                                }
                                Some(HitTarget::AsciiCell(off)) => {
                                    app.state.search_focused = false;
                                    app.state.edit_pane = EditPane::Ascii;
                                    app.state.set_cursor(off, shift);
                                    app.drag_select = Some(EditPane::Ascii);
                                    app.state.sem_log.log_human(
                                        now_ms(),
                                        NODE_HEX_DOCUMENT,
                                        "select.ascii",
                                        "Hex/ASCII Buffer",
                                        &format!("0x{off:04X}"),
                                    );
                                    redraw = true;
                                }
                                Some(other) => {
                                    app.handle_click(&mut client, other, shift);
                                    redraw = true;
                                }
                                None => {
                                    app.state.search_focused = false;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag_win {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else if app.drag_scroll {
                                app.update_scroll_from_y(p.y);
                                redraw = true;
                            } else if let Some(pane) = app.drag_select {
                                match Layout::hit_test(&app.state, p.x, p.y) {
                                    Some(HitTarget::HexCell(off)) if pane == EditPane::Hex => {
                                        app.state.set_cursor(off, true);
                                        redraw = true;
                                    }
                                    Some(HitTarget::AsciiCell(off)) if pane == EditPane::Ascii => {
                                        app.state.set_cursor(off, true);
                                        redraw = true;
                                    }
                                    _ => {}
                                }
                            } else {
                                let hover = Layout::hit_test(&app.state, p.x, p.y);
                                if app.pointer.hover != hover {
                                    app.pointer.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.drag_win = None;
                            app.drag_select = None;
                            app.drag_scroll = false;
                            if app.pointer.pressed.take().is_some() {
                                redraw = true;
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            redraw |= app.handle_wheel(p.x, p.y, p.wheel);
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            let pos_changed = (win.x, win.y) != last_win_pos;
            if pos_changed {
                last_win_pos = (win.x, win.y);
            }
            if redraw {
                app.draw(&mut client, &mut win, &font);
            }
            if redraw || pos_changed {
                app.publish_semantic(&mut client, &win);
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
        let st = engine::HexViewState::new_default();
        println!("{}", semantic::schema_json(&st));
    }
}
