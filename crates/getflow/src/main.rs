//! GetFlow — Native FreeModOS `uitk` aria2-inspired Download Queue Manager.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;

#[cfg(target_os = "none")]
mod net_fetch;
#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;

    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, SemanticOutcome, NID_APP_CTL};
    use gui_core::Font8x16;
    use uitk::{clipboard, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
        WS_VISIBLE,
    };

    use crate::engine::{now_ms, FilterTab, FocusField, InspectorTab, QueueState};
    use crate::layout::{self, HitTarget, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::semantic::{
        self, SemanticEffect, NODE_BTN_CONNS, NODE_BTN_COPY_SHA, NODE_BTN_COPY_URL,
        NODE_BTN_ENQUEUE, NODE_BTN_FETCH_LIVE, NODE_BTN_MOVE_DOWN, NODE_BTN_MOVE_UP,
        NODE_BTN_PASTE_SHA, NODE_BTN_PASTE_URL, NODE_BTN_PAUSE_ALL, NODE_BTN_PIN_SHA,
        NODE_BTN_PRESET_URL, NODE_BTN_PRIORITY, NODE_BTN_REMOVE, NODE_BTN_SAVE,
        NODE_BTN_SCROLL_DOWN, NODE_BTN_SCROLL_UP, NODE_BTN_SPEED_CAP, NODE_BTN_START_ALL,
        NODE_BTN_STEP_TICK, NODE_BTN_TOGGLE_PAUSE, NODE_BTN_VERIFY_SHA, NODE_BTN_VERIFY_SHA_PANEL,
        NODE_BTN_CLEAR_SHA, NODE_FILTER_BASE, NODE_INPUT_EXPECTED_SHA, NODE_INPUT_SEARCH,
        NODE_INPUT_URL, NODE_INSPECTOR_TAB_BASE, NODE_QUEUE_LIST, NODE_QUEUE_ROW_BASE,
    };
    use crate::{net_fetch, storage, ui};

    const VK_F5: u16 = 0x74;

    struct Runtime {
        state: QueueState,
        hover: Option<HitTarget>,
        pressed: Option<HitTarget>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
        font: Font8x16<'static>,
    }

    impl Runtime {
        fn new() -> Self {
            // Startup NEVER touches network — loads persisted queue or rich starter queue instantly!
            let loaded = storage::load_queue();
            let state = QueueState::new(loaded);
            Self {
                state,
                hover: None,
                pressed: None,
                drag: None,
                semantic_hash: 0,
                font: Font8x16::embedded(),
            }
        }

        fn sync_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            semantic::build_semantic_tree(&self.state).commit_if_changed(
                client,
                win,
                &mut self.semantic_hash,
            );
        }

        fn flush_log(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let _ = self.state.sem_log.flush_to_os(client, win.wid);
        }

        fn log_exit(&mut self, client: &mut GuiClient, win: &ShmWindow, reason: &str) {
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
                "getflow",
                reason,
            );
            self.flush_log(client, win);
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, &self.font, win.active, &self.state, self.hover);
            drop(surf);
            let _ = client.commit_full(win);
            self.sync_semantic(client, win);
        }

        fn current_hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            let vis_total = self.state.visible_indices().len();
            let vis_rows = vis_total.saturating_sub(self.state.queue_scroll);
            layout::hit_test(x, y, self.state.inspector_tab.to_idx(), vis_rows)
        }

        fn run_live_fetch(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let Some(item) = self.state.selected_item() else {
                self.state.status_msg = String::from("Select a download item first");
                return;
            };
            let url = item.url.clone();
            let name = item.name.clone();

            self.state.fetching_live = true;
            self.state.status_msg = format!("Fetching {url} (5s timeout)...");
            self.draw(client, win);

            let outcome = net_fetch::fetch_url_bounded(&url, &name);
            self.state.fetching_live = false;
            self.state.apply_http_outcome(outcome);
        }

        fn run_verify_sha(&mut self) {
            let disk_hash = self
                .state
                .selected_item()
                .and_then(|item| storage::hash_local_file(&item.save_path));
            self.state.verify_selected_checksum(disk_hash);
        }

        fn save_now(&mut self, actor: LogActor) {
            let ts = now_ms();
            match storage::save_queue(&self.state) {
                Ok(bytes) => {
                    self.state.dirty = false;
                    self.state.status_msg = format!(
                        "Saved {} downloads ({bytes} B) to /home/.appdata/getflow/queue.gfq",
                        self.state.items.len()
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "queue.save",
                        "/home/.appdata/getflow/queue.gfq",
                        &format!("{} items ({bytes} B)", self.state.items.len()),
                    );
                }
                Err(e) => {
                    self.state.status_msg = format!("Save failed: {e}");
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_SAVE,
                        "queue.save",
                        "/home/.appdata/getflow/queue.gfq",
                        e,
                    );
                }
            }
        }

        fn copy_text(&mut self, text: &str, label: &str) {
            if text.is_empty() {
                self.state.status_msg = format!("Nothing to copy ({label})");
                return;
            }
            match clipboard::fs_set(clipboard::CF_UTF8, text.as_bytes()) {
                Ok(()) => {
                    self.state.status_msg = format!("Copied {label} ({} B) to clipboard", text.len());
                }
                Err(_) => {
                    self.state.status_msg = format!("Clipboard unavailable ({label})");
                }
            }
        }

        fn paste_into_focus(&mut self) -> bool {
            let Some(bytes) = clipboard::fs_get(clipboard::CF_UTF8) else {
                self.state.status_msg = String::from("Clipboard is empty");
                return false;
            };
            let text = String::from_utf8_lossy(&bytes);
            if self.state.insert_str(&text) {
                self.state.status_msg = format!("Pasted {} chars from clipboard", text.len());
                true
            } else {
                false
            }
        }

        fn apply_semantic_effect(
            &mut self,
            effect: SemanticEffect,
            client: &mut GuiClient,
            win: &mut ShmWindow,
        ) {
            match effect {
                SemanticEffect::None => {}
                SemanticEffect::FetchLive => self.run_live_fetch(client, win),
                SemanticEffect::VerifySha => self.run_verify_sha(),
                SemanticEffect::SaveQueue => self.save_now(LogActor::Agent),
                SemanticEffect::CopySha => {
                    let digest = self
                        .state
                        .selected_item()
                        .map(|i| i.computed_sha256.clone())
                        .unwrap_or_default();
                    self.copy_text(&digest, "SHA-256");
                }
                SemanticEffect::PasteUrl => {
                    self.state.focus = FocusField::UrlInput;
                    self.state.url_input.clear();
                    self.state.url_cursor = 0;
                    self.paste_into_focus();
                }
                SemanticEffect::PasteSha => {
                    self.state.focus = FocusField::ExpectedSha;
                    if let Some(item) = self.state.selected_item_mut() {
                        item.expected_sha256.clear();
                    }
                    self.state.sha_cursor = 0;
                    self.paste_into_focus();
                }
                SemanticEffect::CopyUrl => {
                    let url = self
                        .state
                        .selected_item()
                        .map(|i| i.url.clone())
                        .unwrap_or_default();
                    self.copy_text(&url, "URL");
                }
            }
        }

        fn handle_click(&mut self, target: HitTarget, client: &mut GuiClient, win: &mut ShmWindow) {
            let ts = now_ms();
            // Clear text focus unless clicking into an input field
            if !matches!(
                target,
                HitTarget::UrlInput
                    | HitTarget::SearchInput
                    | HitTarget::ExpectedShaInput
                    | HitTarget::PasteUrl
                    | HitTarget::PasteSha
            ) {
                self.state.focus = FocusField::None;
            }

            match target {
                HitTarget::FetchLive => {
                    self.state.sem_log.log_human(ts, NODE_BTN_FETCH_LIVE, "click", "Fetch Live", "start");
                    self.run_live_fetch(client, win);
                }
                HitTarget::TogglePause => {
                    self.state.toggle_pause_selected();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_TOGGLE_PAUSE, "toggle", "Pause/Resume", &msg);
                }
                HitTarget::StepTick => {
                    self.state.step_simulation();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_STEP_TICK, "step", "Step +", &msg);
                }
                HitTarget::VerifySha | HitTarget::VerifyShaBtn => {
                    self.state.inspector_tab = InspectorTab::Checksum;
                    self.run_verify_sha();
                    let msg = self.state.status_msg.clone();
                    let nid = if target == HitTarget::VerifySha {
                        NODE_BTN_VERIFY_SHA
                    } else {
                        NODE_BTN_VERIFY_SHA_PANEL
                    };
                    self.state.sem_log.log_human(ts, nid, "verify", "SHA-256", &msg);
                }
                HitTarget::MoveUp => {
                    self.state.move_selected_order(true);
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_MOVE_UP, "move", "up", &msg);
                }
                HitTarget::MoveDown => {
                    self.state.move_selected_order(false);
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_MOVE_DOWN, "move", "down", &msg);
                }
                HitTarget::RemoveItem => {
                    self.state.remove_selected();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_REMOVE, "remove", "selected", &msg);
                }
                HitTarget::CycleSpeedCap => {
                    self.state.cycle_speed_limit();
                    let lbl = self.state.speed_limit.button_label();
                    self.state.sem_log.log_human(ts, NODE_BTN_SPEED_CAP, "speed", "Speed Limit", lbl);
                }
                HitTarget::CycleConns => {
                    self.state.cycle_connections();
                    let d = format!("{} splits", self.state.default_conns);
                    self.state.sem_log.log_human(ts, NODE_BTN_CONNS, "conns", "Split Connections", &d);
                }
                HitTarget::SaveQueue => self.save_now(LogActor::Human),

                HitTarget::UrlInput => {
                    self.state.focus = FocusField::UrlInput;
                    self.state.url_cursor = self.state.url_input.len();
                    self.state.status_msg =
                        String::from("Focus: Download URL (Enter to enqueue, Esc to exit)");
                    self.state.sem_log.log_human(ts, NODE_INPUT_URL, "focus", "Download URL", "edit");
                }
                HitTarget::AddUrl => {
                    self.state.add_url_from_input();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_ENQUEUE, "enqueue", "URL", &msg);
                }
                HitTarget::PasteUrl => {
                    self.state.focus = FocusField::UrlInput;
                    self.state.url_input.clear();
                    self.state.url_cursor = 0;
                    self.paste_into_focus();
                    self.state.sem_log.log_human(ts, NODE_BTN_PASTE_URL, "paste", "Download URL", "clipboard");
                }
                HitTarget::CyclePresetUrl => {
                    self.state.cycle_preset_url();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_PRESET_URL, "preset", "URL", &msg);
                }
                HitTarget::SearchInput => {
                    self.state.focus = FocusField::SearchInput;
                    self.state.search_cursor = self.state.search_query.len();
                    self.state.status_msg =
                        String::from("Focus: Queue Search Filter (type to filter, Esc to clear)");
                    self.state.sem_log.log_human(ts, NODE_INPUT_SEARCH, "focus", "Queue Search Filter", "edit");
                }

                HitTarget::FilterTab(i) => {
                    let tab = FilterTab::from_idx(i);
                    self.state.set_filter(tab);
                    self.state.sem_log.log_human(ts, NODE_FILTER_BASE + i as u32, "filter", tab.label(), "select");
                }
                HitTarget::StartAll => {
                    self.state.start_all();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_START_ALL, "start_all", "Queue", &msg);
                }
                HitTarget::PauseAll => {
                    self.state.pause_all();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_PAUSE_ALL, "pause_all", "Queue", &msg);
                }

                HitTarget::QueueRow(vis_i) => {
                    self.state.select_visible_row(vis_i);
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_QUEUE_ROW_BASE + vis_i as u32, "select", "QueueRow", &msg);
                }
                HitTarget::QueueScrollUp => {
                    self.state.scroll_queue(-1);
                    let d = format!("offset={}", self.state.queue_scroll);
                    self.state.sem_log.log_human(ts, NODE_BTN_SCROLL_UP, "scroll", "Download Queue", &d);
                }
                HitTarget::QueueScrollDown => {
                    self.state.scroll_queue(1);
                    let d = format!("offset={}", self.state.queue_scroll);
                    self.state.sem_log.log_human(ts, NODE_BTN_SCROLL_DOWN, "scroll", "Download Queue", &d);
                }

                HitTarget::InspectorTab(i) => {
                    self.state.inspector_tab = InspectorTab::from_idx(i);
                    self.state.status_msg = format!("Inspector: {}", self.state.inspector_tab.label());
                    self.state.sem_log.log_human(
                        ts,
                        NODE_INSPECTOR_TAB_BASE + i as u32,
                        "tab",
                        self.state.inspector_tab.label(),
                        "select",
                    );
                }
                HitTarget::CyclePriority => {
                    self.state.cycle_selected_priority();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_PRIORITY, "priority", "Selected", &msg);
                }

                HitTarget::CopySha => {
                    let digest = self
                        .state
                        .selected_item()
                        .map(|i| i.computed_sha256.clone())
                        .unwrap_or_default();
                    self.copy_text(&digest, "SHA-256");
                    self.state.sem_log.log_human(ts, NODE_BTN_COPY_SHA, "copy", "SHA-256", "clipboard");
                }
                HitTarget::ExpectedShaInput => {
                    self.state.focus = FocusField::ExpectedSha;
                    self.state.sha_cursor = self
                        .state
                        .selected_item()
                        .map(|i| i.expected_sha256.len())
                        .unwrap_or(0);
                    self.state.status_msg = String::from(
                        "Focus: Expected SHA-256 (Enter to verify, Esc to exit)",
                    );
                    self.state.sem_log.log_human(ts, NODE_INPUT_EXPECTED_SHA, "focus", "Expected SHA-256", "edit");
                }
                HitTarget::PasteSha => {
                    self.state.focus = FocusField::ExpectedSha;
                    if let Some(item) = self.state.selected_item_mut() {
                        item.expected_sha256.clear();
                    }
                    self.state.sha_cursor = 0;
                    self.paste_into_focus();
                    self.state.sem_log.log_human(ts, NODE_BTN_PASTE_SHA, "paste", "Expected SHA-256", "clipboard");
                }
                HitTarget::PinExpectedSha => {
                    self.state.pin_computed_as_expected();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_PIN_SHA, "sha.pin", "Expected SHA-256", &msg);
                }
                HitTarget::ClearExpectedSha => {
                    self.state.clear_expected_sha();
                    self.state.sem_log.log_human(ts, NODE_BTN_CLEAR_SHA, "sha.clear", "Expected SHA-256", "cleared");
                }
                HitTarget::CopyUrl => {
                    let url = self
                        .state
                        .selected_item()
                        .map(|i| i.url.clone())
                        .unwrap_or_default();
                    self.copy_text(&url, "URL");
                    self.state.sem_log.log_human(ts, NODE_BTN_COPY_URL, "copy", "Download URL", "clipboard");
                }
            }
        }

        fn handle_key(
            &mut self,
            vk: u16,
            mods: u32,
            client: &mut GuiClient,
            win: &mut ShmWindow,
        ) -> (bool, bool) {
            if app_semantic::is_alt_f4(vk, mods) {
                return (false, true);
            }

            // Ctrl shortcuts
            if mods & MOD_CTRL != 0 {
                match vk {
                    0x53 => {
                        // Ctrl+S: Save queue
                        self.save_now(LogActor::Human);
                        return (true, false);
                    }
                    0x44 => {
                        // Ctrl+D: Live Fetch
                        self.state.sem_log.log_human(now_ms(), NODE_BTN_FETCH_LIVE, "key.fetch", "Fetch Live", "ctrl+d");
                        self.run_live_fetch(client, win);
                        return (true, false);
                    }
                    0x46 => {
                        // Ctrl+F: Focus Queue Search Filter
                        self.state.focus = FocusField::SearchInput;
                        self.state.search_cursor = self.state.search_query.len();
                        self.state.status_msg = String::from(
                            "Focus: Queue Search Filter (type to filter, Esc to clear)",
                        );
                        return (true, false);
                    }
                    0x4C => {
                        // Ctrl+L: Focus URL bar
                        self.state.focus = FocusField::UrlInput;
                        self.state.url_cursor = self.state.url_input.len();
                        self.state.status_msg =
                            String::from("Focus: Download URL (Enter to enqueue, Esc to exit)");
                        return (true, false);
                    }
                    0x43 => {
                        // Ctrl+C: Copy selected SHA-256 (on Checksum tab) or URL
                        if self.state.inspector_tab == InspectorTab::Checksum {
                            let sha = self
                                .state
                                .selected_item()
                                .map(|i| i.computed_sha256.clone())
                                .unwrap_or_default();
                            if !sha.is_empty() {
                                self.copy_text(&sha, "SHA-256");
                                return (true, false);
                            }
                        }
                        let url = self
                            .state
                            .selected_item()
                            .map(|i| i.url.clone())
                            .unwrap_or_default();
                        self.copy_text(&url, "URL");
                        return (true, false);
                    }
                    0x56 => {
                        // Ctrl+V: Paste into focused field (or URL bar if none focused)
                        if self.state.focus == FocusField::None {
                            self.state.focus = FocusField::UrlInput;
                            self.state.url_input.clear();
                            self.state.url_cursor = 0;
                        }
                        return (self.paste_into_focus(), false);
                    }
                    _ => return (false, false),
                }
            }

            if vk == VK_F5 {
                self.state.sem_log.log_human(now_ms(), NODE_BTN_FETCH_LIVE, "key.fetch", "Fetch Live", "f5");
                self.run_live_fetch(client, win);
                return (true, false);
            }

            if vk == VK_TAB {
                self.state.cycle_focus((mods & MOD_SHIFT) != 0);
                return (true, false);
            }

            if vk == VK_ESCAPE {
                if self.state.focus == FocusField::SearchInput {
                    let cleared = self.state.clear_search();
                    self.state.focus = FocusField::None;
                    if !cleared {
                        self.state.status_msg = String::from("Focus: Queue Table");
                    }
                    return (true, false);
                }
                if self.state.focus != FocusField::None {
                    self.state.focus = FocusField::None;
                    self.state.status_msg = String::from("Focus: Queue Table");
                    return (true, false);
                }
                if self.state.clear_search() {
                    return (true, false);
                }
                return (false, false);
            }

            // Text-input mode
            if self.state.focus != FocusField::None {
                match vk {
                    VK_RETURN => {
                        match self.state.focus {
                            FocusField::UrlInput => {
                                self.state.add_url_from_input();
                                self.state.focus = FocusField::None;
                            }
                            FocusField::SearchInput => {
                                self.state.focus = FocusField::None;
                                let matches = self.state.visible_indices().len();
                                self.state.status_msg = if self.state.search_query.is_empty() {
                                    format!("Focus: Queue Table ({matches} items)")
                                } else {
                                    format!(
                                        "Filtered '{}' ({matches} match(es) — Esc to clear)",
                                        self.state.search_query
                                    )
                                };
                            }
                            FocusField::ExpectedSha => {
                                self.run_verify_sha();
                                self.state.focus = FocusField::None;
                            }
                            FocusField::None => {}
                        }
                        return (true, false);
                    }
                    VK_BACK => return (self.state.backspace(), false),
                    VK_DELETE => return (self.state.delete_char(), false),
                    VK_LEFT => return (self.state.move_cursor_left(), false),
                    VK_RIGHT => return (self.state.move_cursor_right(), false),
                    VK_HOME => {
                        match self.state.focus {
                            FocusField::UrlInput => self.state.url_cursor = 0,
                            FocusField::SearchInput => self.state.search_cursor = 0,
                            FocusField::ExpectedSha => self.state.sha_cursor = 0,
                            FocusField::None => {}
                        }
                        return (true, false);
                    }
                    VK_END => {
                        match self.state.focus {
                            FocusField::UrlInput => {
                                self.state.url_cursor = self.state.url_input.len();
                            }
                            FocusField::SearchInput => {
                                self.state.search_cursor = self.state.search_query.len();
                            }
                            FocusField::ExpectedSha => {
                                self.state.sha_cursor = self
                                    .state
                                    .selected_item()
                                    .map(|i| i.expected_sha256.len())
                                    .unwrap_or(0);
                            }
                            FocusField::None => {}
                        }
                        return (true, false);
                    }
                    _ => {
                        if let Some(ch) = vk_to_ascii(vk, mods) {
                            if (0x20..=0x7E).contains(&ch) {
                                return (self.state.insert_char(ch as char), false);
                            }
                        }
                        return (false, false);
                    }
                }
            }

            // Navigation & command shortcuts (when no text input is focused)
            let ts = now_ms();
            match vk {
                VK_UP => {
                    self.state.move_selection(-1);
                    self.state.sem_log.log_human(ts, NODE_QUEUE_LIST, "key.nav", "Download Queue", "up");
                    (true, false)
                }
                VK_DOWN => {
                    self.state.move_selection(1);
                    self.state.sem_log.log_human(ts, NODE_QUEUE_LIST, "key.nav", "Download Queue", "down");
                    (true, false)
                }
                VK_HOME => {
                    self.state.select_edge(true);
                    self.state.sem_log.log_human(ts, NODE_QUEUE_LIST, "key.nav", "Download Queue", "first");
                    (true, false)
                }
                VK_END => {
                    self.state.select_edge(false);
                    self.state.sem_log.log_human(ts, NODE_QUEUE_LIST, "key.nav", "Download Queue", "last");
                    (true, false)
                }
                VK_RETURN | VK_SPACE => {
                    self.state.toggle_pause_selected();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_TOGGLE_PAUSE, "key.toggle", "Pause/Resume", &msg);
                    (true, false)
                }
                VK_DELETE => {
                    self.state.remove_selected();
                    let msg = self.state.status_msg.clone();
                    self.state.sem_log.log_human(ts, NODE_BTN_REMOVE, "key.remove", "Selected", &msg);
                    (true, false)
                }
                _ => {
                    let Some(ch) = vk_to_ascii(vk, mods) else {
                        return (false, false);
                    };
                    match ch {
                        b's' | b'S' => {
                            self.state.step_simulation();
                            let msg = self.state.status_msg.clone();
                            self.state.sem_log.log_human(ts, NODE_BTN_STEP_TICK, "key.step", "Step +", &msg);
                            (true, false)
                        }
                        b'v' | b'V' => {
                            self.state.inspector_tab = InspectorTab::Checksum;
                            self.run_verify_sha();
                            let msg = self.state.status_msg.clone();
                            self.state.sem_log.log_human(ts, NODE_BTN_VERIFY_SHA, "key.verify", "SHA-256", &msg);
                            (true, false)
                        }
                        b'p' | b'P' => {
                            self.state.toggle_pause_selected();
                            let msg = self.state.status_msg.clone();
                            self.state.sem_log.log_human(ts, NODE_BTN_TOGGLE_PAUSE, "key.toggle", "Pause/Resume", &msg);
                            (true, false)
                        }
                        b'j' => {
                            self.state.move_selection(1);
                            (true, false)
                        }
                        b'k' => {
                            self.state.move_selection(-1);
                            (true, false)
                        }
                        b'a' | b'A' => {
                            self.state.focus = FocusField::UrlInput;
                            self.state.url_cursor = self.state.url_input.len();
                            self.state.status_msg = String::from(
                                "Focus: Download URL (Enter to enqueue, Esc to exit)",
                            );
                            (true, false)
                        }
                        b'/' => {
                            self.state.focus = FocusField::SearchInput;
                            self.state.search_cursor = self.state.search_query.len();
                            self.state.status_msg = String::from(
                                "Focus: Queue Search Filter (type to filter, Esc to clear)",
                            );
                            (true, false)
                        }
                        b'1' => {
                            self.state.inspector_tab = InspectorTab::SpeedChart;
                            self.state.status_msg = String::from("Inspector: Speed Chart");
                            (true, false)
                        }
                        b'2' => {
                            self.state.inspector_tab = InspectorTab::Segments;
                            self.state.status_msg = String::from("Inspector: Segments");
                            (true, false)
                        }
                        b'3' => {
                            self.state.inspector_tab = InspectorTab::Checksum;
                            self.state.status_msg = String::from("Inspector: SHA-256");
                            (true, false)
                        }
                        b'4' => {
                            self.state.inspector_tab = InspectorTab::Details;
                            self.state.status_msg = String::from("Inspector: Details");
                            (true, false)
                        }
                        _ => (false, false),
                    }
                }
            }
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIDTH,
            HEIGHT,
            WS_VISIBLE,
            0,
            "GetFlow — Download Queue Manager",
        ) else {
            return 2;
        };

        let mut rt = Runtime::new();
        rt.draw(&mut client, &mut win);
        rt.flush_log(&mut client, &win);

        loop {
            let mut redraw = false;
            let mut pos_changed = false;
            for ev in client.drain_events() {
                let prev_pos = (win.x, win.y);
                client.apply_event_to_window(&mut win, &ev);
                if (win.x, win.y) != prev_pos {
                    pos_changed = true;
                }
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        rt.log_exit(&mut client, &win, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            rt.hover = None;
                            rt.pressed = None;
                            rt.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&rt.state);
                        let act_id = act.act_id;
                        let ts = now_ms();
                        let mut effect = SemanticEffect::None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut rt.state.sem_log,
                            SemanticLogger::new("getflow"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) = semantic::handle_semantic_act_with_effect(
                                    &mut rt.state,
                                    nid,
                                    action,
                                );
                                if outcome == SemanticOutcome::Ok {
                                    effect = eff;
                                }
                                outcome
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut rt.state.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            rt.state.sem_log.record(
                                e.ts_ms,
                                e.node_id,
                                if e.act_id != 0 { e.act_id } else { act_id },
                                e.kind,
                                e.level,
                                e.actor,
                                e.sensitive,
                                e.no_coalesce,
                                &e.verb,
                                &e.target,
                                &e.detail,
                            );
                        }
                        if handled {
                            rt.apply_semantic_effect(effect, &mut client, &mut win);
                            if rt.state.dirty && storage::save_queue(&rt.state).is_ok() {
                                rt.state.dirty = false;
                            }
                            redraw = true;
                        }
                        rt.flush_log(&mut client, &win);
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        let (dirty, exit) = rt.handle_key(k.vk, k.modifiers, &mut client, &mut win);
                        if exit {
                            rt.log_exit(&mut client, &win, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= dirty;
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                rt.log_exit(&mut client, &win, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = rt.current_hit(p.x, p.y);
                            rt.hover = hit;
                            rt.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                rt.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = rt.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                    pos_changed = true;
                                }
                            } else {
                                let hit = rt.current_hit(p.x, p.y);
                                if rt.hover != hit {
                                    rt.hover = hit;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = rt.pressed.take() {
                                let hit = rt.current_hit(p.x, p.y);
                                rt.hover = hit;
                                if hit == Some(target) {
                                    rt.handle_click(target, &mut client, &mut win);
                                }
                                redraw = true;
                            }
                            rt.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if layout::rect_queue_panel().contains_point(p.x, p.y) {
                                let delta = if p.wheel > 0 { -1 } else { 1 };
                                rt.state.scroll_queue(delta);
                                let d = format!("offset={}", rt.state.queue_scroll);
                                rt.state.sem_log.log_human(
                                    now_ms(),
                                    NODE_QUEUE_LIST,
                                    "wheel.scroll",
                                    "Download Queue",
                                    &d,
                                );
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                rt.draw(&mut client, &mut win);
            } else if pos_changed {
                rt.sync_semantic(&mut client, &win);
            }
            rt.flush_log(&mut client, &win);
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
        let st = engine::QueueState::new(None);
        println!("{}", semantic::schema_json(&st));
    }
}
