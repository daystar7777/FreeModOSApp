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
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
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
    use crate::semantic::{self, SemanticEffect};
    use crate::ui::{self, PointerUi};

    const VK_F3: u16 = 0x72;
    const VK_F5: u16 = 0x74;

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
            let _ = fs_os::seed_samples();
            let mut state = HexViewState::new_default();
            if let Some(saved) = fs_os::load_state_text() {
                state.apply_serialized_state(&saved);
            }
            let mut app = Self {
                state,
                pointer: PointerUi::default(),
                drag_win: None,
                drag_select: None,
                drag_scroll: false,
                semantic_hash: 0,
            };
            app.refresh_file_list(false);
            app
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn apply_semantic_effect(&mut self, client: &mut GuiClient, eff: SemanticEffect) {
            match eff {
                SemanticEffect::PersistState => {
                    self.persist_state();
                }
                SemanticEffect::SaveBuffer { force_appdata } => {
                    self.save_current_buffer(force_appdata);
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
                    self.refresh_file_list(notify);
                    if self.state.dirty_state_persist {
                        self.persist_state();
                    }
                }
                SemanticEffect::NavigateSamplesDir => {
                    let _ = fs_os::seed_samples();
                    self.refresh_file_list(true);
                    self.persist_state();
                }
                SemanticEffect::OpenFileEntry(idx) => {
                    self.open_file_entry(idx);
                }
            }
        }

        fn persist_state(&mut self) {
            let text = self.state.serialize_state();
            fs_os::save_state_text(&text);
            self.state.dirty_state_persist = false;
        }

        fn refresh_file_list(&mut self, notify: bool) {
            match fs_os::list_directory(&self.state.browse_dir) {
                Ok(entries) => {
                    self.state.file_entries = entries;
                    let max_s = self.state.file_entries.len().saturating_sub(FILE_VISIBLE_ROWS);
                    self.state.file_scroll = self.state.file_scroll.min(max_s);
                    if notify {
                        self.state.set_status(
                            StatusTone::Info,
                            format!(
                                "Listed {} items in {}",
                                self.state.file_entries.len(),
                                self.state.browse_dir
                            ),
                        );
                    }
                }
                Err(_) => {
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

        fn save_current_buffer(&mut self, force_appdata: bool) {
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
                    self.state
                        .set_status(StatusTone::Ok, format!("Saved {len} bytes to {target}"));
                    self.refresh_file_list(false);
                    self.persist_state();
                }
                Err(e) => {
                    self.state
                        .set_status(StatusTone::Error, format!("Save failed ({target}): {e}"));
                }
            }
        }

        fn open_file_entry(&mut self, idx: usize) {
            let Some(ent) = self.state.file_entries.get(idx).cloned() else {
                return;
            };
            let full = join_path(&self.state.browse_dir, &ent.name);
            if ent.is_dir {
                self.state.browse_dir = full;
                self.state.file_scroll = 0;
                self.refresh_file_list(true);
                self.persist_state();
                return;
            }
            match fs_os::load_binary_file(&full) {
                Ok((bytes, truncated)) => {
                    let len = bytes.len();
                    self.state.load_buffer(ent.name.clone(), Some(full.clone()), None, bytes);
                    let note = if truncated { " (capped 256 KiB)" } else { "" };
                    self.state.set_status(
                        StatusTone::Ok,
                        format!(
                            "Opened {} ({len} B{note}) — {}",
                            ent.name, self.state.analysis.badge
                        ),
                    );
                }
                Err(e) => self.state.set_status(StatusTone::Error, e),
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
        }

        fn handle_click(&mut self, client: &mut GuiClient, hit: HitTarget, shift: bool) {
            if hit != HitTarget::SearchInput {
                self.state.search_focused = false;
            }
            match hit {
                HitTarget::Preset(kind) => {
                    self.state.load_preset(kind, None);
                    self.persist_state();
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
                    self.persist_state();
                }
                HitTarget::UndoBtn => {
                    let _ = self.state.undo();
                }
                HitTarget::RedoBtn => {
                    let _ = self.state.redo();
                }
                HitTarget::SaveBtn => {
                    self.save_current_buffer(false);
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
                    self.persist_state();
                }
                HitTarget::BookmarkDelBtn => {
                    self.state.delete_selected_bookmark();
                    self.persist_state();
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
                        self.refresh_file_list(false);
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
                    self.refresh_file_list(true);
                    self.persist_state();
                }
                HitTarget::FilesHomeBtn => {
                    self.state.browse_dir = String::from("/home");
                    self.state.file_scroll = 0;
                    self.refresh_file_list(true);
                    self.persist_state();
                }
                HitTarget::FilesSamplesBtn => {
                    let _ = fs_os::seed_samples();
                    self.state.browse_dir = String::from(SAMPLES_DIR);
                    self.state.file_scroll = 0;
                    self.refresh_file_list(true);
                    self.persist_state();
                }
                HitTarget::FilesNewBtn => {
                    self.state.new_empty_buffer(256);
                }
                HitTarget::FileRow(idx) => {
                    self.open_file_entry(idx);
                }
                HitTarget::FilesSaveAsBtn => {
                    self.save_current_buffer(true);
                }
                HitTarget::FilesRefreshBtn => {
                    self.refresh_file_list(true);
                }
            }
        }

        fn handle_key(&mut self, client: &mut GuiClient, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let alt = (mods & MOD_ALT) != 0;

            if alt {
                match vk {
                    0x31 => {
                        self.state.sidebar_tab = SidebarTab::Inspect;
                        return true;
                    }
                    0x32 => {
                        self.state.sidebar_tab = SidebarTab::Struct;
                        return true;
                    }
                    0x33 => {
                        self.state.sidebar_tab = SidebarTab::Files;
                        self.refresh_file_list(false);
                        return true;
                    }
                    _ => return false,
                }
            }

            if ctrl {
                match vk {
                    0x46 => {
                        // Ctrl+F: Search
                        if self.state.search_mode == SearchMode::Goto {
                            self.state.search_mode = SearchMode::Hex;
                        }
                        self.state.search_focused = true;
                        self.state.set_status(StatusTone::Info, "Search active — enter hex or switch to TXT");
                        return true;
                    }
                    0x47 => {
                        // Ctrl+G: Goto offset
                        self.state.search_mode = SearchMode::Goto;
                        self.state.search_focused = true;
                        self.state.set_status(StatusTone::Info, "Goto offset — enter 0xHEX or decimal + Enter");
                        return true;
                    }
                    0x41 => {
                        // Ctrl+A: Select all bytes (when not typing in search box)
                        if !self.state.search_focused {
                            let _ = self.state.select_all();
                            return true;
                        }
                        return false;
                    }
                    0x4D => {
                        // Ctrl+M: Cycle search mode (HEX / TXT / GOTO)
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
                        return true;
                    }
                    0x4F => {
                        // Ctrl+O: Open Files tab & refresh
                        self.state.search_focused = false;
                        self.state.sidebar_tab = SidebarTab::Files;
                        self.refresh_file_list(true);
                        return true;
                    }
                    0x53 => {
                        // Ctrl+S: Save
                        self.save_current_buffer(false);
                        return true;
                    }
                    0x5A => {
                        // Ctrl+Z: Undo
                        let _ = self.state.undo();
                        return true;
                    }
                    0x59 => {
                        // Ctrl+Y: Redo
                        let _ = self.state.redo();
                        return true;
                    }
                    0x45 => {
                        // Ctrl+E: Toggle endianness
                        self.state.endian = self.state.endian.toggle();
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Byte order: {}", self.state.endian.label()),
                        );
                        self.persist_state();
                        return true;
                    }
                    0x42 => {
                        // Ctrl+B: Bookmark
                        self.state.toggle_bookmark_at_cursor();
                        self.persist_state();
                        return true;
                    }
                    0x43 => {
                        // Ctrl+C: Copy selected hex
                        let hex = self.state.selected_hex_string();
                        if !hex.is_empty() {
                            copy_text(client, &hex);
                            self.state.set_status(StatusTone::Ok, "Copied selected hex bytes.");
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
                return true;
            }
            if vk == VK_F5 && self.state.sidebar_tab == SidebarTab::Files {
                self.refresh_file_list(true);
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
                            self.refresh_file_list(false);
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
                                return self.state.input_hex_nibble(nib);
                            }
                            false
                        }
                        EditPane::Ascii => {
                            if (0x20..=0x7E).contains(&ch) {
                                return self.state.input_ascii_byte(ch);
                            }
                            false
                        }
                    }
                }
            }
        }

        fn handle_wheel(&mut self, x: i32, y: i32, wheel: i32) -> bool {
            let dir: isize = if wheel > 0 { -3 } else if wheel < 0 { 3 } else { return false };
            if Layout::HEX_PANEL.contains_point(x, y) {
                self.state.scroll_by(dir);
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
                            app.persist_state();
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if app.state.dirty_state_persist {
                            app.persist_state();
                        }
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
                        let mut pending_effect: Option<SemanticEffect> = None;
                        let mutated = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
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
                        if let Some(eff) = pending_effect {
                            app.apply_semantic_effect(&mut client, eff);
                        }
                        if mutated {
                            if app.state.dirty_state_persist {
                                app.persist_state();
                            }
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            if app.state.dirty_state_persist {
                                app.persist_state();
                            }
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(&mut client, k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if app.state.dirty_state_persist {
                                    app.persist_state();
                                }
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
                                    redraw = true;
                                }
                                Some(HitTarget::AsciiCell(off)) => {
                                    app.state.search_focused = false;
                                    app.state.edit_pane = EditPane::Ascii;
                                    app.state.set_cursor(off, shift);
                                    app.drag_select = Some(EditPane::Ascii);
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
