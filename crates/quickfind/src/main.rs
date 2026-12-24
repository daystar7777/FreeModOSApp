//! QuickFind — Instant Everything & Raycast-style file indexer and app launcher for FreeModOS.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg(target_os = "none")]
mod fs_os;

#[cfg(target_os = "none")]
mod app {
    use crate::{
        engine::{
            compute_stats, default_preset_queries, deserialize_state, format_size,
            push_recent_query, run_search, serialize_state, toggle_pin, EntryKind, IndexStats,
            IndexedEntry, MatchMode, PersistedState, PreviewContent, Scope, SearchHit, SizeFilter,
            SortMode,
        },
        fs_os,
        layout::{Hit, InspectorTab, Layout, VISIBLE_PRESETS, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y},
    };
    use alloc::{format, string::String, vec::Vec};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        clipboard, fonts, fonts::Weight, key_char, theme, vk_to_ascii, widgets, GuiClient,
        ShmWindow, UiEvent,
    };
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    const VK_C: u16 = 0x43;
    const VK_K: u16 = 0x4B;
    const VK_L: u16 = 0x4C;
    const VK_P: u16 = 0x50;
    const VK_U: u16 = 0x55;
    const VK_F5: u16 = 0x74;

    // Cohesive dark-glass teal palette aligned with QuickFind identity & FreeModOS dark chrome.
    const BG_PANEL: Color = Color::rgb(24, 33, 49);
    const BG_PANEL_ALT: Color = Color::rgb(21, 29, 44);
    const BG_INSET: Color = Color::rgb(12, 17, 28);
    const BG_HEADER: Color = Color::rgb(28, 39, 58);
    const BG_ROW_SEL: Color = Color::rgb(20, 56, 70);
    const BG_ROW_HOV: Color = Color::rgb(31, 44, 66);
    const BG_BTN: Color = Color::rgb(31, 43, 64);
    const BG_BTN_HOV: Color = Color::rgb(42, 57, 84);
    const BG_TEAL: Color = Color::rgb(15, 118, 110);
    const BG_TEAL_HOV: Color = Color::rgb(19, 146, 136);
    const BG_TEAL_DIM: Color = Color::rgb(17, 74, 78);
    const BG_AMBER_DIM: Color = Color::rgb(82, 54, 16);
    const BORDER_DIM: Color = Color::rgb(46, 62, 90);
    const BORDER_BTN: Color = Color::rgb(66, 86, 120);
    const TEAL_BRIGHT: Color = Color::rgb(45, 212, 191);
    const TEAL_TEXT: Color = Color::rgb(236, 254, 250);
    const SKY_BRIGHT: Color = Color::rgb(56, 189, 248);
    const AMBER_BRIGHT: Color = Color::rgb(251, 191, 36);
    const VIOLET_BRIGHT: Color = Color::rgb(167, 139, 250);
    const EMERALD_BRIGHT: Color = Color::rgb(52, 211, 153);
    const ROSE_BRIGHT: Color = Color::rgb(251, 113, 133);
    const TEXT_PRIMARY: Color = Color::rgb(241, 246, 252);
    const TEXT_SECONDARY: Color = Color::rgb(186, 202, 224);
    const TEXT_MUTED: Color = Color::rgb(134, 154, 184);

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum StatusTone {
        Ok,
        Info,
        Warn,
    }

    struct PresetItem {
        query: String,
        desc: String,
        is_recent: bool,
    }

    struct App {
        layout: Layout,
        entries: Vec<IndexedEntry>,
        stats: IndexStats,
        hits: Vec<SearchHit>,
        query: String,
        caret: usize, // character index in `query`
        search_focused: bool,
        scope: Scope,
        size_filter: SizeFilter,
        sort: SortMode,
        mode: MatchMode,
        pinned_paths: Vec<String>,
        recent_queries: Vec<String>,
        selected: usize,
        scroll: usize,
        inspector_tab: InspectorTab,
        preview_for_path: String,
        preview: PreviewContent,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        last_row_click: Option<(usize, u64)>,
        status_msg: String,
        status_tone: StatusTone,
    }

    impl App {
        fn new() -> Self {
            let _ = fs_os::seed_starter_workspace();
            let state = fs_os::load_state_text()
                .map(|t| deserialize_state(&t))
                .unwrap_or_else(PersistedState::default);

            let (entries, scan_ms) = fs_os::index_home_and_apps();
            let stats = compute_stats(&entries, scan_ms);

            let mut app = Self {
                layout: Layout::compute(),
                entries,
                stats,
                hits: Vec::new(),
                query: String::new(),
                caret: 0,
                search_focused: true,
                scope: state.scope,
                size_filter: SizeFilter::Any,
                sort: state.sort,
                mode: state.mode,
                pinned_paths: state.pinned_paths,
                recent_queries: state.recent_queries,
                selected: 0,
                scroll: 0,
                inspector_tab: InspectorTab::Preview,
                preview_for_path: String::new(),
                preview: PreviewContent::Empty,
                hover: None,
                pressed: None,
                drag: None,
                last_row_click: None,
                status_msg: String::new(),
                status_tone: StatusTone::Ok,
            };
            app.refresh_search(true);
            app.set_status(
                StatusTone::Ok,
                format!(
                    "Indexed {} items ({} apps, {} files, {} dirs) in {} ms",
                    app.stats.total_entries,
                    app.stats.app_count,
                    app.stats.file_count,
                    app.stats.dir_count,
                    app.stats.scan_ms
                ),
            );
            app
        }

        fn save_state(&self) {
            let st = PersistedState {
                scope: self.scope,
                sort: self.sort,
                mode: self.mode,
                pinned_paths: self.pinned_paths.clone(),
                recent_queries: self.recent_queries.clone(),
            };
            fs_os::save_state_text(&serialize_state(&st));
        }

        fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
            self.status_tone = tone;
            self.status_msg = msg.into();
        }

        fn reindex(&mut self) {
            let _ = fs_os::seed_starter_workspace();
            let (entries, scan_ms) = fs_os::index_home_and_apps();
            self.stats = compute_stats(&entries, scan_ms);
            self.entries = entries;
            self.preview_for_path.clear();
            self.refresh_search(true);
            self.set_status(
                StatusTone::Ok,
                format!(
                    "Reindexed /home: {} items ({} apps, {} files) in {} ms",
                    self.stats.total_entries,
                    self.stats.app_count,
                    self.stats.file_count,
                    self.stats.scan_ms
                ),
            );
        }

        fn refresh_search(&mut self, reset_selection: bool) {
            self.hits = run_search(
                &self.entries,
                &self.query,
                self.scope,
                self.size_filter,
                self.sort,
                self.mode,
                &self.pinned_paths,
            );
            if self.hits.is_empty() {
                self.selected = 0;
                self.scroll = 0;
            } else if reset_selection {
                self.selected = 0;
                self.scroll = 0;
            } else {
                if self.selected >= self.hits.len() {
                    self.selected = self.hits.len() - 1;
                }
                self.ensure_selected_visible();
            }
            self.sync_preview();
        }

        fn ensure_selected_visible(&mut self) {
            if self.hits.is_empty() {
                self.scroll = 0;
                return;
            }
            if self.selected < self.scroll {
                self.scroll = self.selected;
            } else if self.selected >= self.scroll + VISIBLE_ROWS {
                self.scroll = self.selected + 1 - VISIBLE_ROWS;
            }
            let max_scroll = self.hits.len().saturating_sub(VISIBLE_ROWS);
            if self.scroll > max_scroll {
                self.scroll = max_scroll;
            }
        }

        fn selected_entry(&self) -> Option<&IndexedEntry> {
            let hit = self.hits.get(self.selected)?;
            self.entries.get(hit.index)
        }

        fn sync_preview(&mut self) {
            let Some(entry) = self.selected_entry().cloned() else {
                self.preview_for_path.clear();
                self.preview = PreviewContent::Empty;
                return;
            };
            if self.preview_for_path == entry.path {
                return;
            }
            self.preview_for_path = entry.path.clone();
            self.preview = fs_os::load_preview(&entry, &self.entries);
        }

        fn build_preset_items(&self) -> Vec<PresetItem> {
            let mut list = Vec::new();
            for q in self.recent_queries.iter().take(2) {
                list.push(PresetItem {
                    query: q.clone(),
                    desc: String::from("Recent search"),
                    is_recent: true,
                });
            }
            for &(q, desc) in default_preset_queries() {
                if list.len() >= VISIBLE_PRESETS {
                    break;
                }
                if !list.iter().any(|p| p.query.eq_ignore_ascii_case(q)) {
                    list.push(PresetItem {
                        query: String::from(q),
                        desc: String::from(desc),
                        is_recent: false,
                    });
                }
            }
            list
        }

        fn query_char_len(&self) -> usize {
            self.query.chars().count()
        }

        fn caret_byte_index(&self) -> usize {
            self.query
                .char_indices()
                .nth(self.caret)
                .map(|(i, _)| i)
                .unwrap_or(self.query.len())
        }

        fn set_query(&mut self, new_query: &str) {
            self.query.clear();
            self.query.push_str(new_query);
            self.caret = self.query_char_len();
            self.search_focused = true;
            self.refresh_search(true);
        }

        fn insert_char(&mut self, ch: char) {
            if self.query_char_len() >= 96 {
                return;
            }
            let idx = self.caret_byte_index();
            self.query.insert(idx, ch);
            self.caret += 1;
            self.refresh_search(true);
        }

        fn backspace_char(&mut self) {
            if self.caret == 0 {
                return;
            }
            let prev_char = self.caret - 1;
            let start = self
                .query
                .char_indices()
                .nth(prev_char)
                .map(|(i, _)| i)
                .unwrap_or(0);
            let end = self.caret_byte_index();
            if start < end && end <= self.query.len() {
                self.query.replace_range(start..end, "");
                self.caret = prev_char;
                self.refresh_search(true);
            }
        }

        fn delete_char(&mut self) {
            let len = self.query_char_len();
            if self.caret >= len {
                return;
            }
            let start = self.caret_byte_index();
            let end = self
                .query
                .char_indices()
                .nth(self.caret + 1)
                .map(|(i, _)| i)
                .unwrap_or(self.query.len());
            if start < end && end <= self.query.len() {
                self.query.replace_range(start..end, "");
                self.refresh_search(true);
            }
        }

        fn toggle_pin_selected(&mut self) {
            let Some(entry) = self.selected_entry().cloned() else {
                self.set_status(StatusTone::Warn, "Select an item to pin.");
                return;
            };
            let now_pinned = toggle_pin(&mut self.pinned_paths, &entry.path);
            self.save_state();
            self.refresh_search(false);
            if now_pinned {
                self.set_status(StatusTone::Ok, format!("Pinned {}", entry.name));
            } else {
                self.set_status(StatusTone::Info, format!("Unpinned {}", entry.name));
            }
        }

        fn copy_selected_path(&mut self) {
            let Some(entry) = self.selected_entry().cloned() else {
                self.set_status(StatusTone::Warn, "No item selected to copy.");
                return;
            };
            match clipboard::fs_set(clipboard::CF_UTF8, entry.path.as_bytes()) {
                Ok(()) => self.set_status(
                    StatusTone::Ok,
                    format!("Copied path: {}", entry.path),
                ),
                Err(e) => self.set_status(
                    StatusTone::Warn,
                    format!("Clipboard error ({}): {}", io::errno_name(e), entry.path),
                ),
            }
        }

        fn open_selected(&mut self, client: &mut GuiClient) {
            if !self.query.trim().is_empty() {
                push_recent_query(&mut self.recent_queries, &self.query);
                self.save_state();
            }
            let Some(entry) = self.selected_entry().cloned() else {
                self.set_status(StatusTone::Warn, "No matching item to open.");
                return;
            };

            if entry.is_dir {
                let filter = format!("in:{} ", entry.name);
                self.scope = Scope::All;
                self.set_query(&filter);
                self.set_status(
                    StatusTone::Info,
                    format!("Scoped into folder {}", entry.path),
                );
                return;
            }

            if entry.kind == EntryKind::App || entry.ext == "elf" {
                let target = if !entry.entry_exec.is_empty() {
                    entry.entry_exec.as_str()
                } else {
                    entry.path.as_str()
                };
                let cmd = uitk::quote_launch_arg(target);
                match uitk::launch_via_desktop(&cmd) {
                    Ok(pid) => {
                        if pid > 0 && pid <= u32::MAX as u64 {
                            let _ = client.allow_set_foreground(pid as u32);
                        }
                        self.set_status(
                            StatusTone::Ok,
                            format!("Launched {} (pid {})", entry.name, pid),
                        );
                    }
                    Err(e) => {
                        let _ = clipboard::fs_set(clipboard::CF_UTF8, target.as_bytes());
                        self.set_status(
                            StatusTone::Info,
                            format!(
                                "Launch unavailable ({}); copied {}",
                                io::errno_name(e),
                                target
                            ),
                        );
                    }
                }
                return;
            }

            // Regular file: try default desktop association, otherwise show live preview cleanly.
            if let Some(handler) = uitk::associations::handlers(&entry.path)
                .into_iter()
                .find(|h| h.is_default)
            {
                match uitk::associations::launch(
                    &handler,
                    &entry.path,
                    winproto::LAUNCH_CONNECTOR_FD,
                ) {
                    Ok(pid) => {
                        if pid > 0 && (pid as u64) <= u32::MAX as u64 {
                            let _ = client.allow_set_foreground(pid as u32);
                        }
                        self.set_status(
                            StatusTone::Ok,
                            format!("Opened {} with {} (pid {})", entry.name, handler.label, pid),
                        );
                        return;
                    }
                    Err(_) => {}
                }
            }

            self.inspector_tab = InspectorTab::Preview;
            self.preview_for_path.clear();
            self.sync_preview();
            self.set_status(
                StatusTone::Info,
                format!("Previewing {} ({})", entry.name, format_size(entry.size)),
            );
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32, client: &mut GuiClient) -> bool {
            let ctrl = mods & MOD_CTRL != 0;
            let shift = mods & MOD_SHIFT != 0;

            if ctrl {
                match vk {
                    VK_K => {
                        self.search_focused = true;
                        self.caret = self.query_char_len();
                        self.set_status(StatusTone::Info, "Search box focused.");
                        return true;
                    }
                    VK_P => {
                        self.toggle_pin_selected();
                        return true;
                    }
                    VK_C => {
                        self.copy_selected_path();
                        return true;
                    }
                    VK_L | VK_U => {
                        self.set_query("");
                        self.set_status(StatusTone::Info, "Cleared search query.");
                        return true;
                    }
                    _ => return false,
                }
            }

            match vk {
                VK_F5 => {
                    self.reindex();
                    return true;
                }
                VK_ESCAPE => {
                    if !self.query.is_empty() {
                        self.set_query("");
                        self.set_status(StatusTone::Info, "Cleared search query.");
                    } else if self.scope != Scope::All || self.size_filter != SizeFilter::Any {
                        self.scope = Scope::All;
                        self.size_filter = SizeFilter::Any;
                        self.save_state();
                        self.refresh_search(true);
                        self.set_status(StatusTone::Info, "Reset scope and size filters.");
                    }
                    return true;
                }
                VK_TAB => {
                    self.scope = if shift {
                        self.scope.prev()
                    } else {
                        self.scope.next()
                    };
                    self.save_state();
                    self.refresh_search(true);
                    self.set_status(
                        StatusTone::Info,
                        format!("Scope: {} ({} matches)", self.scope.label(), self.hits.len()),
                    );
                    return true;
                }
                VK_UP => {
                    if !self.hits.is_empty() && self.selected > 0 {
                        self.selected -= 1;
                        self.ensure_selected_visible();
                        self.sync_preview();
                    }
                    return true;
                }
                VK_DOWN => {
                    if !self.hits.is_empty() && self.selected + 1 < self.hits.len() {
                        self.selected += 1;
                        self.ensure_selected_visible();
                        self.sync_preview();
                    }
                    return true;
                }
                VK_PRIOR => {
                    if !self.hits.is_empty() {
                        self.selected = self.selected.saturating_sub(VISIBLE_ROWS);
                        self.ensure_selected_visible();
                        self.sync_preview();
                    }
                    return true;
                }
                VK_NEXT => {
                    if !self.hits.is_empty() {
                        self.selected = (self.selected + VISIBLE_ROWS).min(self.hits.len() - 1);
                        self.ensure_selected_visible();
                        self.sync_preview();
                    }
                    return true;
                }
                VK_RETURN => {
                    self.open_selected(client);
                    return true;
                }
                VK_BACK => {
                    self.search_focused = true;
                    self.backspace_char();
                    return true;
                }
                VK_DELETE => {
                    self.search_focused = true;
                    self.delete_char();
                    return true;
                }
                VK_LEFT => {
                    self.search_focused = true;
                    if self.caret > 0 {
                        self.caret -= 1;
                    }
                    return true;
                }
                VK_RIGHT => {
                    self.search_focused = true;
                    let len = self.query_char_len();
                    if self.caret < len {
                        self.caret += 1;
                    }
                    return true;
                }
                VK_HOME => {
                    self.search_focused = true;
                    self.caret = 0;
                    return true;
                }
                VK_END => {
                    self.search_focused = true;
                    self.caret = self.query_char_len();
                    return true;
                }
                _ => {}
            }

            // Instant Raycast/Everything typing: printable characters always edit the search query.
            if let Some(ch) = key_char(vk, mods, input) {
                self.search_focused = true;
                self.insert_char(ch);
                return true;
            }
            if let Some(b) = vk_to_ascii(vk, mods) {
                if (0x20..=0x7E).contains(&b) {
                    self.search_focused = true;
                    self.insert_char(b as char);
                    return true;
                }
            }
            false
        }

        fn handle_click(&mut self, hit: Hit, time_ns: u64, client: &mut GuiClient) {
            match hit {
                Hit::SearchInput => {
                    self.search_focused = true;
                    self.caret = self.query_char_len();
                }
                Hit::ClearBtn => {
                    self.scope = Scope::All;
                    self.size_filter = SizeFilter::Any;
                    self.set_query("");
                    self.save_state();
                    self.set_status(StatusTone::Info, "Cleared query and reset filters.");
                }
                Hit::ReindexBtn => {
                    self.reindex();
                }
                Hit::ScopeTab(scope) => {
                    self.scope = scope;
                    self.save_state();
                    self.refresh_search(true);
                    self.set_status(
                        StatusTone::Info,
                        format!("Scope: {} ({} matches)", scope.label(), self.hits.len()),
                    );
                }
                Hit::SizeFilterBtn => {
                    self.size_filter = self.size_filter.next();
                    self.refresh_search(true);
                    self.set_status(
                        StatusTone::Info,
                        format!(
                            "Size filter: {} ({} matches)",
                            self.size_filter.label(),
                            self.hits.len()
                        ),
                    );
                }
                Hit::SortBtn => {
                    self.sort = self.sort.next();
                    self.save_state();
                    self.refresh_search(false);
                    self.set_status(
                        StatusTone::Info,
                        format!("Sorted by {}", self.sort.label()),
                    );
                }
                Hit::ModeBtn => {
                    self.mode = self.mode.next();
                    self.save_state();
                    self.refresh_search(true);
                    self.set_status(
                        StatusTone::Info,
                        format!("Matcher switched to {}", self.mode.label()),
                    );
                }
                Hit::ResultRow(vis_idx) => {
                    let abs_idx = self.scroll + vis_idx;
                    if abs_idx < self.hits.len() {
                        let is_double = self
                            .last_row_click
                            .is_some_and(|(prev, ts)| prev == abs_idx && time_ns.saturating_sub(ts) < 450_000_000);
                        self.selected = abs_idx;
                        self.ensure_selected_visible();
                        self.sync_preview();
                        self.last_row_click = Some((abs_idx, time_ns));
                        if is_double {
                            self.open_selected(client);
                        }
                    }
                }
                Hit::ActionOpen => {
                    self.open_selected(client);
                }
                Hit::ActionCopy => {
                    self.copy_selected_path();
                }
                Hit::ActionPin => {
                    self.toggle_pin_selected();
                }
                Hit::InspectorTabBtn(tab) => {
                    self.inspector_tab = tab;
                    if tab == InspectorTab::Preview {
                        self.sync_preview();
                    }
                }
                Hit::PresetQueryRow(idx) => {
                    let presets = self.build_preset_items();
                    if let Some(item) = presets.get(idx) {
                        self.scope = Scope::All;
                        self.set_query(&item.query);
                        self.inspector_tab = InspectorTab::Preview;
                        self.set_status(
                            StatusTone::Info,
                            format!("Applied query '{}' ({} matches)", item.query, self.hits.len()),
                        );
                    }
                }
            }
        }

        fn visible_results(&self) -> usize {
            self.hits.len().saturating_sub(self.scroll).min(VISIBLE_ROWS)
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame(
                &mut surf,
                font,
                "QuickFind — Instant Search & Launcher",
                win.active,
                true,
            );

            // Subtle dark-glass workspace canvas
            surf.fill_rect(
                Rect::new(1, 32, (WIN_W as i32) - 1, (WIN_H as i32) - 1),
                theme::WIN_BG,
            );

            self.draw_search_bar(&mut surf, font);
            self.draw_filter_toolbar(&mut surf, font);
            self.draw_results_panel(&mut surf, font);
            self.draw_inspector_panel(&mut surf, font);
            self.draw_status_bar(&mut surf, font);

            drop(surf);
            let _ = client.commit_full(win);
        }

        fn draw_search_bar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let r = self.layout.search_input;
            let border = if self.search_focused {
                TEAL_BRIGHT
            } else {
                BORDER_BTN
            };
            surf.fill_rounded_rect(r, 8, BG_INSET);
            surf.draw_rounded_outline(r, 8, border);

            // Crisp vector magnifying glass icon inside left side of search bar
            let cx = r.left + 20;
            let cy = r.top + 17;
            draw_search_icon(surf, cx, cy, TEAL_BRIGHT, r);

            // Live match counter pill on right inside search bar
            let badge_txt = format!("{} hits", self.hits.len());
            let badge_w = (fonts::text_width(Weight::Bold, 12, &badge_txt) + 16).max(52);
            let badge_rect = Rect::from_xywh(r.right - badge_w - 8, r.top + 8, badge_w, 22);
            surf.fill_rounded_rect(badge_rect, 6, BG_TEAL_DIM);
            surf.draw_rounded_outline(badge_rect, 6, TEAL_BRIGHT);
            let bx = badge_rect.left + (badge_rect.width() - fonts::text_width(Weight::Bold, 12, &badge_txt)) / 2;
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                bx,
                badge_rect.top + 3,
                &badge_txt,
                TEAL_TEXT,
                badge_rect,
            );

            // Query text or placeholder
            let text_clip = Rect::new(r.left + 38, r.top + 4, badge_rect.left - 8, r.bottom - 4);
            let ty = r.top + (r.height() - FONT_H) / 2;
            if self.query.is_empty() {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    14,
                    text_clip.left,
                    ty,
                    "Search /home files & apps...  (ext:rs, >1kb, app:, in:workspace)",
                    TEXT_MUTED,
                    text_clip,
                );
                if self.search_focused {
                    surf.fill_rect(
                        Rect::from_xywh(text_clip.left, r.top + 9, 2, 20),
                        TEAL_BRIGHT,
                    );
                }
            } else {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    14,
                    text_clip.left,
                    ty,
                    &self.query,
                    TEXT_PRIMARY,
                    text_clip,
                );
                if self.search_focused {
                    let prefix_end = self.caret_byte_index();
                    let caret_x = text_clip.left
                        + fonts::text_width(Weight::Regular, 14, &self.query[..prefix_end]);
                    if caret_x < text_clip.right {
                        surf.fill_rect(Rect::from_xywh(caret_x, r.top + 9, 2, 20), TEAL_BRIGHT);
                    }
                }
            }

            // Clear button
            draw_pill_btn(
                surf,
                font,
                self.layout.clear_btn,
                "Clear",
                false,
                self.hover == Some(Hit::ClearBtn),
                self.pressed == Some(Hit::ClearBtn),
                None,
            );

            // Reindex button (primary teal)
            draw_pill_btn(
                surf,
                font,
                self.layout.reindex_btn,
                "Reindex (F5)",
                true,
                self.hover == Some(Hit::ReindexBtn),
                self.pressed == Some(Hit::ReindexBtn),
                None,
            );
        }

        fn draw_filter_toolbar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            for &(scope, rect) in &self.layout.scope_tabs {
                let active = self.scope == scope;
                let hovered = self.hover == Some(Hit::ScopeTab(scope));
                let pressed = self.pressed == Some(Hit::ScopeTab(scope));
                let label = if scope == Scope::Pinned && !self.pinned_paths.is_empty() {
                    format!("Pin({})", self.pinned_paths.len())
                } else {
                    String::from(scope.label())
                };
                let (bg, border, ink) = if active {
                    (BG_TEAL, TEAL_BRIGHT, TEAL_TEXT)
                } else if pressed {
                    (BG_TEAL_DIM, TEAL_BRIGHT, TEXT_PRIMARY)
                } else if hovered {
                    (BG_BTN_HOV, BORDER_BTN, TEXT_PRIMARY)
                } else {
                    (BG_PANEL, BORDER_DIM, TEXT_SECONDARY)
                };
                surf.fill_rounded_rect(rect, 6, bg);
                surf.draw_rounded_outline(rect, 6, border);
                let weight = if active { Weight::Bold } else { Weight::Regular };
                let tw = fonts::text_width(weight, 12, &label);
                let tx = rect.left + ((rect.width() - tw) / 2).max(4);
                let ty = rect.top + (rect.height() - FONT_H) / 2;
                fonts::draw_text(surf, font, weight, 12, tx, ty, &label, ink, rect);
            }

            // Size filter toggle pill
            let size_active = self.size_filter != SizeFilter::Any;
            draw_pill_btn(
                surf,
                font,
                self.layout.size_btn,
                self.size_filter.label(),
                false,
                self.hover == Some(Hit::SizeFilterBtn),
                self.pressed == Some(Hit::SizeFilterBtn),
                size_active.then_some(AMBER_BRIGHT),
            );

            // Sort mode cycler
            draw_pill_btn(
                surf,
                font,
                self.layout.sort_btn,
                self.sort.label(),
                false,
                self.hover == Some(Hit::SortBtn),
                self.pressed == Some(Hit::SortBtn),
                (self.sort != SortMode::Relevance).then_some(SKY_BRIGHT),
            );

            // Match mode cycler
            draw_pill_btn(
                surf,
                font,
                self.layout.mode_btn,
                self.mode.label(),
                false,
                self.hover == Some(Hit::ModeBtn),
                self.pressed == Some(Hit::ModeBtn),
                (self.mode != MatchMode::Fuzzy).then_some(VIOLET_BRIGHT),
            );
        }

        fn draw_results_panel(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let panel = self.layout.results_panel;
            surf.fill_rounded_rect(panel, 8, BG_PANEL);
            surf.draw_rounded_outline(panel, 8, BORDER_DIM);

            // Table header bar
            let hdr = self.layout.results_header;
            surf.fill_rect(Rect::new(hdr.left + 1, hdr.top + 1, hdr.right - 1, hdr.bottom), BG_HEADER);
            surf.fill_rect(Rect::new(panel.left + 1, hdr.bottom, panel.right - 1, hdr.bottom + 1), BORDER_DIM);
            let hty = hdr.top + 6;
            fonts::draw_text(surf, font, Weight::Bold, 12, 24, hty, "NAME & PATH", TEXT_MUTED, hdr);
            fonts::draw_text(surf, font, Weight::Bold, 12, 368, hty, "TYPE", TEXT_MUTED, hdr);
            fonts::draw_text(surf, font, Weight::Bold, 12, 434, hty, "SIZE", TEXT_MUTED, hdr);

            if self.hits.is_empty() {
                let empty_rect = Rect::new(panel.left + 24, panel.top + 130, panel.right - 24, panel.top + 230);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    16,
                    empty_rect.left,
                    empty_rect.top,
                    "No matching files or apps",
                    TEXT_SECONDARY,
                    empty_rect,
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    empty_rect.left,
                    empty_rect.top + 28,
                    "Try clearing filters, switching Scope (Tab), or using Fuzzy mode.",
                    TEXT_MUTED,
                    empty_rect,
                );
                return;
            }

            let vis_count = self.visible_results();
            for vis_i in 0..vis_count {
                let abs_i = self.scroll + vis_i;
                let hit = &self.hits[abs_i];
                let entry = &self.entries[hit.index];
                let row_rect = self.layout.result_rows[vis_i];
                let selected = abs_i == self.selected;
                let hovered = self.hover == Some(Hit::ResultRow(vis_i));

                let row_bg = if selected {
                    BG_ROW_SEL
                } else if hovered {
                    BG_ROW_HOV
                } else if vis_i % 2 == 1 {
                    BG_PANEL_ALT
                } else {
                    BG_PANEL
                };
                surf.fill_rounded_rect(row_rect, 5, row_bg);
                if selected {
                    surf.draw_rounded_outline(row_rect, 5, TEAL_BRIGHT);
                    surf.fill_rounded_rect(
                        Rect::from_xywh(row_rect.left, row_rect.top + 3, 3, row_rect.height() - 6),
                        1,
                        TEAL_BRIGHT,
                    );
                }

                // Category icon badge (26x22)
                let badge_rect = Rect::from_xywh(row_rect.left + 8, row_rect.top + 6, 30, 22);
                draw_kind_badge(surf, font, badge_rect, entry.kind, 12);

                // Display name with fuzzy matched character highlights
                let name_x = badge_rect.right + 8;
                let name_max_w = (360 - name_x).max(60);
                let name_clip = Rect::new(name_x, row_rect.top, 362, row_rect.top + 20);
                let name_display = truncate_to_width(Weight::Bold, 14, &entry.name, name_max_w);
                draw_highlighted_text(
                    surf,
                    font,
                    Weight::Bold,
                    14,
                    name_x,
                    row_rect.top + 1,
                    &name_display,
                    &hit.matched_chars,
                    if selected { TEAL_TEXT } else { TEXT_PRIMARY },
                    TEAL_BRIGHT,
                    name_clip,
                );

                // Pinned star indicator if pinned
                if hit.pinned {
                    let star_x = (name_x + fonts::text_width(Weight::Bold, 14, &name_display) + 6).min(350);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        star_x,
                        row_rect.top + 2,
                        "*",
                        AMBER_BRIGHT,
                        Rect::new(star_x, row_rect.top, 362, row_rect.top + 18),
                    );
                }

                // Subtitle (parent path or app summary)
                let sub_raw = if entry.kind == EntryKind::App && !entry.summary.is_empty() {
                    entry.summary.as_str()
                } else {
                    entry.dir.as_str()
                };
                let sub_txt = truncate_path_middle(Weight::Regular, 12, sub_raw, name_max_w);
                let sub_clip = Rect::new(name_x, row_rect.top + 17, 362, row_rect.bottom);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    name_x,
                    row_rect.top + 17,
                    &sub_txt,
                    if selected { TEXT_SECONDARY } else { TEXT_MUTED },
                    sub_clip,
                );

                // Type pill column (`x = 368..424`)
                let type_txt = if entry.kind == EntryKind::App {
                    String::from("APP")
                } else if entry.is_dir {
                    String::from("DIR")
                } else if !entry.ext.is_empty() {
                    entry.ext.to_ascii_uppercase()
                } else {
                    String::from("FILE")
                };
                let type_short = truncate_to_width(Weight::Bold, 12, &type_txt, 48);
                let type_pill = Rect::from_xywh(366, row_rect.top + 7, 54, 20);
                let (_, type_border, type_ink) = kind_colors(entry.kind);
                surf.fill_rounded_rect(type_pill, 4, BG_INSET);
                surf.draw_rounded_outline(type_pill, 4, type_border);
                let ttw = fonts::text_width(Weight::Bold, 12, &type_short);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    type_pill.left + ((type_pill.width() - ttw) / 2).max(2),
                    type_pill.top + 2,
                    &type_short,
                    type_ink,
                    type_pill,
                );

                // Size column (`x = 428..500`, right-aligned)
                let size_str = if entry.is_dir {
                    String::from("--")
                } else {
                    format_size(entry.size)
                };
                let sw = fonts::text_width(Weight::Regular, 12, &size_str);
                let sx = (row_rect.right - 8 - sw).max(426);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    sx,
                    row_rect.top + 9,
                    &size_str,
                    if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    Rect::new(426, row_rect.top, row_rect.right - 4, row_rect.bottom),
                );
            }

            // Scrollbar track & proportional thumb
            let track = self.layout.scrollbar_track;
            surf.fill_rounded_rect(track, 2, BG_INSET);
            if self.hits.len() > VISIBLE_ROWS {
                let total = self.hits.len() as i32;
                let vis = VISIBLE_ROWS as i32;
                let th = ((track.height() * vis) / total).clamp(24, track.height());
                let max_scroll = (self.hits.len() - VISIBLE_ROWS) as i32;
                let travel = (track.height() - th).max(0);
                let ty = track.top + (travel * (self.scroll as i32)) / max_scroll.max(1);
                surf.fill_rounded_rect(
                    Rect::from_xywh(track.left, ty, track.width(), th),
                    2,
                    TEAL_BRIGHT,
                );
            }
        }

        fn draw_inspector_panel(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let panel = self.layout.inspector_panel;
            surf.fill_rounded_rect(panel, 8, BG_PANEL);
            surf.draw_rounded_outline(panel, 8, BORDER_DIM);

            let Some(entry) = self.selected_entry() else {
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    14,
                    panel.left + 16,
                    panel.top + 24,
                    "Inspector",
                    TEXT_SECONDARY,
                    panel,
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    panel.left + 16,
                    panel.top + 52,
                    "Select a result to inspect metadata and live content.",
                    TEXT_MUTED,
                    panel,
                );
                self.draw_preview_section(surf, font, None);
                return;
            };

            let hit = &self.hits[self.selected];

            // Header card with large category badge + name + path
            let hdr = self.layout.inspector_header;
            surf.fill_rounded_rect(hdr, 6, BG_HEADER);
            surf.draw_rounded_outline(hdr, 6, BORDER_DIM);
            let icon_rect = Rect::from_xywh(hdr.left + 8, hdr.top + 10, 38, 34);
            draw_kind_badge(surf, font, icon_rect, entry.kind, 12);

            let title_x = icon_rect.right + 10;
            let title_max_w = (hdr.right - title_x - 8).max(40);
            let title_txt = truncate_to_width(Weight::Bold, 14, &entry.name, title_max_w);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                14,
                title_x,
                hdr.top + 8,
                &title_txt,
                TEXT_PRIMARY,
                Rect::new(title_x, hdr.top + 4, hdr.right - 6, hdr.top + 28),
            );
            let path_txt = truncate_path_middle(Weight::Regular, 12, &entry.path, title_max_w);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                title_x,
                hdr.top + 28,
                &path_txt,
                TEXT_MUTED,
                Rect::new(title_x, hdr.top + 26, hdr.right - 6, hdr.bottom - 2),
            );

            // Action Buttons row
            let open_label = if entry.kind == EntryKind::App || entry.ext == "elf" {
                "Launch"
            } else if entry.is_dir {
                "Browse"
            } else {
                "Open"
            };
            draw_pill_btn(
                surf,
                font,
                self.layout.action_open,
                open_label,
                true,
                self.hover == Some(Hit::ActionOpen),
                self.pressed == Some(Hit::ActionOpen),
                None,
            );
            draw_pill_btn(
                surf,
                font,
                self.layout.action_copy,
                "Copy Path",
                false,
                self.hover == Some(Hit::ActionCopy),
                self.pressed == Some(Hit::ActionCopy),
                None,
            );
            let pin_label = if hit.pinned { "* Pinned" } else { "+ Pin" };
            draw_pill_btn(
                surf,
                font,
                self.layout.action_pin,
                pin_label,
                false,
                self.hover == Some(Hit::ActionPin),
                self.pressed == Some(Hit::ActionPin),
                hit.pinned.then_some(AMBER_BRIGHT),
            );

            // Metadata grid card
            let meta = self.layout.meta_card;
            surf.fill_rounded_rect(meta, 6, BG_INSET);
            surf.draw_rounded_outline(meta, 6, BORDER_DIM);

            let size_label = if entry.is_dir {
                String::from("Folder")
            } else {
                format!("{} ({} B)", format_size(entry.size), entry.size)
            };
            let ext_label = if entry.kind == EntryKind::App {
                format!("v{}", entry.version)
            } else if entry.is_dir {
                String::from("directory")
            } else if entry.ext.is_empty() {
                String::from("(none)")
            } else {
                format!(".{}", entry.ext)
            };
            let score_label = format!("{} pts", hit.score);

            draw_meta_kv(surf, font, meta.left + 8, meta.top + 7, 134, "Kind:", entry.kind.label());
            draw_meta_kv(surf, font, meta.left + 148, meta.top + 7, 130, "Score:", &score_label);
            draw_meta_kv(surf, font, meta.left + 8, meta.top + 28, 134, "Ext:", &ext_label);
            draw_meta_kv(
                surf,
                font,
                meta.left + 148,
                meta.top + 28,
                130,
                "State:",
                if hit.pinned { "Pinned" } else { "Indexed" },
            );
            draw_meta_kv(surf, font, meta.left + 8, meta.top + 49, 268, "Size:", &size_label);

            self.draw_preview_section(surf, font, Some(entry));
        }

        fn draw_preview_section(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            entry: Option<&IndexedEntry>,
        ) {
            let card = self.layout.preview_card;
            surf.fill_rounded_rect(card, 6, BG_INSET);
            surf.draw_rounded_outline(card, 6, BORDER_DIM);

            // Sub-tabs: Preview | Queries
            for (tab, rect, label) in [
                (InspectorTab::Preview, self.layout.tab_preview, "Preview"),
                (InspectorTab::Queries, self.layout.tab_queries, "Queries"),
            ] {
                let active = self.inspector_tab == tab;
                let hovered = self.hover == Some(Hit::InspectorTabBtn(tab));
                let (bg, border, ink) = if active {
                    (BG_TEAL_DIM, TEAL_BRIGHT, TEAL_TEXT)
                } else if hovered {
                    (BG_BTN_HOV, BORDER_BTN, TEXT_PRIMARY)
                } else {
                    (BG_PANEL, BORDER_DIM, TEXT_MUTED)
                };
                surf.fill_rounded_rect(rect, 4, bg);
                surf.draw_rounded_outline(rect, 4, border);
                let tw = fonts::text_width(Weight::Bold, 12, label);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    rect.left + ((rect.width() - tw) / 2).max(2),
                    rect.top + 3,
                    label,
                    ink,
                    rect,
                );
            }

            surf.fill_rect(
                Rect::new(card.left + 1, self.layout.tab_preview.bottom + 4, card.right - 1, self.layout.tab_preview.bottom + 5),
                BORDER_DIM,
            );

            let body = self.layout.preview_body;
            if self.inspector_tab == InspectorTab::Queries {
                let presets = self.build_preset_items();
                for (i, item) in presets.iter().enumerate().take(VISIBLE_PRESETS) {
                    let rr = self.layout.preset_rows[i];
                    let hov = self.hover == Some(Hit::PresetQueryRow(i));
                    surf.fill_rounded_rect(rr, 4, if hov { BG_ROW_HOV } else { BG_PANEL_ALT });
                    if hov {
                        surf.draw_rounded_outline(rr, 4, TEAL_BRIGHT);
                    }
                    let tag = if item.is_recent { "REC" } else { "DSL" };
                    let tag_col = if item.is_recent { AMBER_BRIGHT } else { TEAL_BRIGHT };
                    fonts::draw_text(surf, font, Weight::Bold, 12, rr.left + 6, rr.top + 3, tag, tag_col, rr);
                    let q_clip = Rect::new(rr.left + 36, rr.top, rr.left + 132, rr.bottom);
                    let q_disp = truncate_to_width(Weight::Bold, 12, &item.query, 94);
                    fonts::draw_text(surf, font, Weight::Bold, 12, rr.left + 36, rr.top + 3, &q_disp, TEXT_PRIMARY, q_clip);
                    let d_clip = Rect::new(rr.left + 134, rr.top, rr.right - 4, rr.bottom);
                    let d_disp = truncate_to_width(Weight::Regular, 12, &item.desc, rr.right - rr.left - 138);
                    fonts::draw_text(surf, font, Weight::Regular, 12, rr.left + 134, rr.top + 3, &d_disp, TEXT_MUTED, d_clip);
                }
                return;
            }

            // Live Preview content
            match &self.preview {
                PreviewContent::Empty => {
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Regular,
                        12,
                        body.left + 4,
                        body.top + 10,
                        "No item selected for preview.",
                        TEXT_MUTED,
                        body,
                    );
                }
                PreviewContent::Text {
                    encoding,
                    lines,
                    total_lines,
                    truncated,
                } => {
                    let hdr_txt = if *truncated {
                        format!("{encoding} · {total_lines}+ lines (preview)")
                    } else {
                        format!("{encoding} · {total_lines} lines")
                    };
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        body.left + 2,
                        body.top + 1,
                        &hdr_txt,
                        TEAL_BRIGHT,
                        Rect::new(body.left, body.top, body.right, body.top + 18),
                    );
                    for (i, line) in lines.iter().enumerate().take(9) {
                        let y = body.top + 19 + (i as i32) * 16;
                        if y + FONT_H > body.bottom + 2 {
                            break;
                        }
                        let num = format!("{:02}", i + 1);
                        surf.draw_text_8x16(font, body.left + 2, y, &num, TEXT_MUTED, None, body);
                        surf.draw_text_8x16(
                            font,
                            body.left + 24,
                            y,
                            line,
                            TEXT_PRIMARY,
                            None,
                            Rect::new(body.left + 24, y, body.right, y + FONT_H),
                        );
                    }
                }
                PreviewContent::Hex {
                    format_label,
                    rows,
                    total_bytes,
                } => {
                    let hdr_txt = format!("{format_label} ({})", format_size(*total_bytes));
                    let hdr_disp = truncate_to_width(Weight::Bold, 12, &hdr_txt, body.width() - 4);
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        body.left + 2,
                        body.top + 1,
                        &hdr_disp,
                        ROSE_BRIGHT,
                        Rect::new(body.left, body.top, body.right, body.top + 18),
                    );
                    for (i, row) in rows.iter().enumerate().take(9) {
                        let y = body.top + 19 + (i as i32) * 16;
                        if y + FONT_H > body.bottom + 2 {
                            break;
                        }
                        surf.draw_text_8x16(
                            font,
                            body.left + 2,
                            y,
                            row,
                            TEXT_SECONDARY,
                            None,
                            body,
                        );
                    }
                }
                PreviewContent::Directory {
                    child_count,
                    children,
                } => {
                    let hdr_txt = format!("Directory Contents ({child_count} entries)");
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        body.left + 2,
                        body.top + 1,
                        &hdr_txt,
                        SKY_BRIGHT,
                        Rect::new(body.left, body.top, body.right, body.top + 18),
                    );
                    if children.is_empty() {
                        fonts::draw_text(
                            surf,
                            font,
                            Weight::Regular,
                            12,
                            body.left + 4,
                            body.top + 26,
                            "(Empty directory)",
                            TEXT_MUTED,
                            body,
                        );
                    } else {
                        for (i, child) in children.iter().enumerate().take(9) {
                            let y = body.top + 20 + (i as i32) * 16;
                            if y + 14 > body.bottom {
                                break;
                            }
                            let disp = truncate_to_width(Weight::Regular, 12, child, body.width() - 8);
                            let col = if child.starts_with("[DIR]") {
                                SKY_BRIGHT
                            } else {
                                TEXT_PRIMARY
                            };
                            fonts::draw_text(surf, font, Weight::Regular, 12, body.left + 4, y, &disp, col, body);
                        }
                    }
                }
                PreviewContent::App {
                    app_id,
                    version,
                    summary,
                    exec_path,
                    caps_hint,
                } => {
                    fonts::draw_text(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        body.left + 2,
                        body.top + 2,
                        "App Launcher Manifest",
                        TEAL_BRIGHT,
                        body,
                    );
                    let id_ver = format!("{app_id}  (v{version})");
                    draw_meta_kv(surf, font, body.left + 2, body.top + 24, body.width() - 4, "Pkg:", &id_ver);
                    draw_meta_kv(surf, font, body.left + 2, body.top + 44, body.width() - 4, "Caps:", caps_hint);
                    let exec_disp = truncate_path_middle(Weight::Regular, 12, exec_path, body.width() - 46);
                    draw_meta_kv(surf, font, body.left + 2, body.top + 64, body.width() - 4, "Exec:", &exec_disp);

                    // Wrap summary cleanly across up to 4 lines
                    let mut y = body.top + 90;
                    for chunk in wrap_text_simple(summary, 36).into_iter().take(4) {
                        fonts::draw_text(
                            surf,
                            font,
                            Weight::Regular,
                            12,
                            body.left + 4,
                            y,
                            &chunk,
                            TEXT_SECONDARY,
                            body,
                        );
                        y += 17;
                    }
                    let _ = entry;
                }
            }
        }

        fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = self.layout.status_bar;
            surf.fill_rect(bar, BG_INSET);
            surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), BORDER_DIM);

            let dot_color = match self.status_tone {
                StatusTone::Ok => EMERALD_BRIGHT,
                StatusTone::Info => TEAL_BRIGHT,
                StatusTone::Warn => AMBER_BRIGHT,
            };
            surf.fill_circle(bar.left + 12, bar.top + 15, 4, dot_color, bar);

            let right_hints = "Up/Dn Nav · Enter Open · Tab Scope · Ctrl+P Pin · F5 Reindex";
            let hints_w = fonts::text_width(Weight::Regular, 12, right_hints);
            let hints_x = (bar.right - hints_w - 10).max(bar.left + 430);

            let msg_max_w = (hints_x - (bar.left + 24) - 12).max(120);
            let msg_disp = truncate_to_width(Weight::Regular, 12, &self.status_msg, msg_max_w);
            let ty = bar.top + (bar.height() - FONT_H) / 2;
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                bar.left + 24,
                ty,
                &msg_disp,
                TEXT_SECONDARY,
                Rect::new(bar.left + 22, bar.top, hints_x - 8, bar.bottom),
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                hints_x,
                ty,
                right_hints,
                TEXT_MUTED,
                Rect::new(hints_x, bar.top, bar.right - 6, bar.bottom),
            );
        }
    }

    fn kind_colors(kind: EntryKind) -> (Color, Color, Color) {
        match kind {
            EntryKind::App => (Color::rgb(17, 88, 84), TEAL_BRIGHT, Color::rgb(153, 246, 228)),
            EntryKind::Dir => (Color::rgb(20, 62, 102), SKY_BRIGHT, Color::rgb(186, 230, 253)),
            EntryKind::Doc => (Color::rgb(92, 58, 16), AMBER_BRIGHT, Color::rgb(254, 240, 138)),
            EntryKind::Code => (Color::rgb(62, 38, 108), VIOLET_BRIGHT, Color::rgb(233, 213, 255)),
            EntryKind::Media => (Color::rgb(16, 82, 58), EMERALD_BRIGHT, Color::rgb(167, 243, 208)),
            EntryKind::Archive => (Color::rgb(96, 40, 72), Color::rgb(244, 114, 182), Color::rgb(251, 207, 232)),
            EntryKind::Binary => (Color::rgb(96, 32, 46), ROSE_BRIGHT, Color::rgb(254, 205, 211)),
            EntryKind::Other => (Color::rgb(42, 54, 76), TEXT_MUTED, TEXT_PRIMARY),
        }
    }

    fn draw_kind_badge(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        kind: EntryKind,
        px: u16,
    ) {
        let (bg, border, ink) = kind_colors(kind);
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let label = kind.badge();
        let tw = fonts::text_width(Weight::Bold, px, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, Weight::Bold, px, tx, ty, label, ink, rect);
    }

    fn draw_pill_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        primary: bool,
        hovered: bool,
        pressed: bool,
        accent_tint: Option<Color>,
    ) {
        let (bg, border, ink) = if primary {
            let b = if pressed {
                BG_TEAL_DIM
            } else if hovered {
                BG_TEAL_HOV
            } else {
                BG_TEAL
            };
            (b, TEAL_BRIGHT, TEAL_TEXT)
        } else if let Some(accent) = accent_tint {
            let b = if hovered { BG_BTN_HOV } else { BG_AMBER_DIM };
            (b, accent, TEXT_PRIMARY)
        } else if pressed {
            (BG_INSET, TEAL_BRIGHT, TEXT_PRIMARY)
        } else if hovered {
            (BG_BTN_HOV, TEAL_BRIGHT, TEXT_PRIMARY)
        } else {
            (BG_BTN, BORDER_BTN, TEXT_PRIMARY)
        };
        surf.fill_rounded_rect(rect, 6, bg);
        surf.draw_rounded_outline(rect, 6, border);
        let weight = if primary || accent_tint.is_some() {
            Weight::Bold
        } else {
            Weight::Regular
        };
        let tw = fonts::text_width(weight, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, weight, 12, tx, ty, label, ink, rect);
    }

    fn draw_meta_kv(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        x: i32,
        y: i32,
        max_w: i32,
        key: &str,
        val: &str,
    ) {
        let kw = fonts::text_width(Weight::Bold, 12, key);
        let clip = Rect::from_xywh(x, y, max_w, 18);
        fonts::draw_text(surf, font, Weight::Bold, 12, x, y, key, TEXT_MUTED, clip);
        let vx = x + kw + 5;
        let vw = (max_w - kw - 5).max(20);
        let disp = truncate_to_width(Weight::Regular, 12, val, vw);
        fonts::draw_text(surf, font, Weight::Regular, 12, vx, y, &disp, TEXT_PRIMARY, clip);
    }

    fn draw_search_icon(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, color: Color, clip: Rect) {
        // Outer & inner circle ring (r=6, inner r=4)
        for dy in -6..=6 {
            for dx in -6..=6 {
                let d2 = dx * dx + dy * dy;
                if (18..=40).contains(&d2) && clip.contains_point(cx + dx, cy + dy) {
                    surf.put_rgb(cx + dx, cy + dy, color);
                }
            }
        }
        // Diagonal handle at 45 degrees
        for step in 4..=9 {
            for thick in 0..=1 {
                let px = cx + step;
                let py = cy + step + thick;
                if clip.contains_point(px, py) {
                    surf.put_rgb(px, py, color);
                }
            }
        }
    }

    fn draw_highlighted_text(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        weight: Weight,
        px: u16,
        mut x: i32,
        y: i32,
        text: &str,
        matched_chars: &[usize],
        normal_color: Color,
        highlight_color: Color,
        clip: Rect,
    ) {
        if matched_chars.is_empty() {
            fonts::draw_text(surf, font, weight, px, x, y, text, normal_color, clip);
            return;
        }
        let mut run = String::new();
        let mut run_hl = false;
        for (char_idx, ch) in text.chars().enumerate() {
            let is_hl = matched_chars.binary_search(&char_idx).is_ok();
            if !run.is_empty() && is_hl != run_hl {
                let col = if run_hl { highlight_color } else { normal_color };
                let next_x = fonts::draw_text(surf, font, weight, px, x, y, &run, col, clip);
                if run_hl && next_x > x {
                    surf.fill_rect(
                        Rect::new(x, y + 15, next_x, y + 17).intersect(clip),
                        highlight_color,
                    );
                }
                x = next_x;
                run.clear();
            }
            run_hl = is_hl;
            run.push(ch);
        }
        if !run.is_empty() {
            let col = if run_hl { highlight_color } else { normal_color };
            let next_x = fonts::draw_text(surf, font, weight, px, x, y, &run, col, clip);
            if run_hl && next_x > x {
                surf.fill_rect(
                    Rect::new(x, y + 15, next_x, y + 17).intersect(clip),
                    highlight_color,
                );
            }
        }
    }

    fn truncate_to_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
        if max_w <= 8 {
            return String::new();
        }
        if fonts::text_width(weight, px, text) <= max_w {
            return String::from(text);
        }
        let dots = "...";
        let dots_w = fonts::text_width(weight, px, dots);
        let budget = (max_w - dots_w).max(0);
        let mut out = String::new();
        for ch in text.chars() {
            let mut probe = out.clone();
            probe.push(ch);
            if fonts::text_width(weight, px, &probe) > budget {
                break;
            }
            out.push(ch);
        }
        out.push_str(dots);
        out
    }

    fn truncate_path_middle(weight: Weight, px: u16, path: &str, max_w: i32) -> String {
        if fonts::text_width(weight, px, path) <= max_w {
            return String::from(path);
        }
        let chars: Vec<char> = path.chars().collect();
        if chars.len() <= 10 {
            return truncate_to_width(weight, px, path, max_w);
        }
        let prefix = "/home/...";
        let mut tail_start = chars.len();
        while tail_start > 0 {
            let cand = format!(
                "{}{}",
                prefix,
                chars[tail_start - 1..].iter().collect::<String>()
            );
            if fonts::text_width(weight, px, &cand) > max_w {
                break;
            }
            tail_start -= 1;
        }
        if tail_start < chars.len() && path.starts_with("/home/") {
            format!("{}{}", prefix, chars[tail_start..].iter().collect::<String>())
        } else {
            truncate_to_width(weight, px, path, max_w)
        }
    }

    fn wrap_text_simple(text: &str, max_chars: usize) -> Vec<String> {
        let mut lines = Vec::new();
        let mut cur = String::new();
        for word in text.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else if cur.chars().count() + 1 + word.chars().count() <= max_chars {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(cur);
                cur = String::from(word);
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        lines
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
            "QuickFind",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = App::new();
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
                            app.pressed = None;
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input, &mut client);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let vis_res = app.visible_results();
                            let vis_pre = app.build_preset_items().len();
                            let hit = app.layout.hit_test(p.x, p.y, vis_res, app.inspector_tab, vis_pre);
                            app.hover = hit;
                            app.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (x, y) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (x, y) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, x, y);
                                }
                            } else {
                                let vis_res = app.visible_results();
                                let vis_pre = app.build_preset_items().len();
                                let hover = app.layout.hit_test(p.x, p.y, vis_res, app.inspector_tab, vis_pre);
                                if app.hover != hover {
                                    app.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.pressed.take() {
                                let vis_res = app.visible_results();
                                let vis_pre = app.build_preset_items().len();
                                let now = app.layout.hit_test(p.x, p.y, vis_res, app.inspector_tab, vis_pre);
                                app.hover = now;
                                if now == Some(target) {
                                    let ts = if p.time_ns != 0 {
                                        p.time_ns
                                    } else {
                                        syscall::clock_ns()
                                    };
                                    app.handle_click(target, ts, &mut client);
                                }
                                redraw = true;
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if app.hits.len() > VISIBLE_ROWS && app.layout.results_panel.contains_point(p.x, p.y) {
                                let max_scroll = app.hits.len() - VISIBLE_ROWS;
                                let old = app.scroll;
                                if p.wheel > 0 {
                                    app.scroll = app.scroll.saturating_sub(2);
                                } else if p.wheel < 0 {
                                    app.scroll = (app.scroll + 2).min(max_scroll);
                                }
                                redraw |= app.scroll != old;
                            }
                        }
                        _ => {}
                    },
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
