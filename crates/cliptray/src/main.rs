//! ClipTray — Native FreeModOS `uitk` Rust clipboard history manager.
//! Polls FreeModOS clipboard updates, stores searchable history under
//! `/home/.appdata/cliptray`, supports pinning favorite snippets, transforms,
//! quick compose, and one-click clipboard restoration.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
mod layout;
mod semantic;

#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel};
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        apply_transform, looks_like_secret, plural_s, wrap_lines, ClipTrayEngine, StatusTone,
        TransformKind,
    };
    use crate::layout::{
        self, HitTarget, PREVIEW_MAX_COLS, PREVIEW_VISIBLE_LINES, VISIBLE_ROWS, WIN_H, WIN_W,
        WIN_X, WIN_Y,
    };
    use crate::semantic::{self, SemanticEffect};
    use crate::storage;
    use crate::ui::{self, PointerState};

    const POLL_INTERVAL_NS: u64 = 500_000_000;
    const DOUBLE_CLICK_NS: u64 = 420_000_000;
    const STARTUP_WARMUP_NS: u64 = 1_800_000_000;
    const HISTORY_PATH_STR: &str = "/home/.appdata/cliptray/history.dat";

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    struct ClipTrayApp {
        eng: ClipTrayEngine,
        ptr: PointerState,
        drag: Option<(i32, i32)>,
        last_gui_seq: u32,
        last_fs_seq: u32,
        last_poll_ns: u64,
        last_row_click: Option<(u64, u64)>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl ClipTrayApp {
        fn new(client: &mut GuiClient) -> Self {
            let ts = now_ms();
            let (mut eng, loaded_disk) = match storage::load_history() {
                Some(loaded) => (loaded, true),
                None => (ClipTrayEngine::new_with_samples(), false),
            };
            if loaded_disk {
                eng.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "history.load",
                    HISTORY_PATH_STR,
                    &format!("{} clips", eng.items.len()),
                );
            }
            eng.sem_log.record(
                ts,
                semantic::NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "cliptray",
                &format!("clips={} pinned={}", eng.items.len(), eng.pinned_count()),
            );
            let mut app = Self {
                eng,
                ptr: PointerState::default(),
                drag: None,
                last_gui_seq: 0,
                last_fs_seq: 0,
                last_poll_ns: syscall::clock_ns(),
                last_row_click: None,
                semantic_hash: 0,
                last_win_pos: (i32::MIN, i32::MIN),
            };
            // Sync initial clipboard state without failing if empty.
            let (gui_seq, fmts) = client.clipboard_formats();
            app.last_gui_seq = gui_seq;
            app.eng.clipboard_seq = gui_seq;
            app.last_fs_seq = clipboard::fs_sequence();
            if gui_seq > 0 && !fmts.is_empty() {
                if let Some(txt) = read_live_clipboard_payload(client, &fmts) {
                    if let Some(id) = app.eng.capture_clipboard(&txt) {
                        app.eng.ensure_valid_selection(VISIBLE_ROWS);
                        if looks_like_secret(&txt) {
                            app.eng.sem_log.log_secret(
                                now_ms(),
                                LogActor::Os,
                                semantic::NODE_LIST_CLIPS,
                                "clip.capture",
                                &format!("clip #{id}"),
                            );
                        } else {
                            app.eng.sem_log.log_state(
                                now_ms(),
                                "clip.capture",
                                &format!("clip #{id}"),
                                &format!("{}B", txt.len()),
                            );
                        }
                    }
                }
            }
            app.persist_if_dirty(LogActor::App);
            app
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.persist_if_dirty(LogActor::Human);
            self.eng.sem_log.record(
                now_ms(),
                semantic::NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "cliptray",
                reason,
            );
            let _ = self.eng.sem_log.flush_to_os(client, wid);
        }

        fn persist_if_dirty(&mut self, actor: LogActor) {
            if self.eng.dirty {
                let ts = now_ms();
                self.eng.saved_ok = storage::save_history(&self.eng);
                self.eng.dirty = false;
                if self.eng.saved_ok {
                    self.eng.sem_log.log_file(
                        ts,
                        actor,
                        "history.save",
                        HISTORY_PATH_STR,
                        &format!("{} clips", self.eng.items.len()),
                    );
                } else {
                    self.eng.sem_log.log_error(
                        ts,
                        semantic::NID_APP_CTL,
                        "history.save",
                        HISTORY_PATH_STR,
                        "write failed",
                    );
                }
            }
        }

        fn poll_clipboard(&mut self, client: &mut GuiClient, force: bool, actor: LogActor) -> bool {
            let now = syscall::clock_ns();
            if !force && (!self.eng.poll_enabled || now.saturating_sub(self.last_poll_ns) < POLL_INTERVAL_NS) {
                return false;
            }
            self.last_poll_ns = now;
            let ts = now / 1_000_000;
            let mut changed = false;

            let (gui_seq, fmts) = client.clipboard_formats();
            if gui_seq != self.last_gui_seq || force {
                let seq_changed = gui_seq != self.last_gui_seq;
                self.last_gui_seq = gui_seq;
                self.eng.clipboard_seq = gui_seq;
                if let Some(txt) = read_live_clipboard_payload(client, &fmts) {
                    if let Some(id) = self.eng.capture_clipboard(&txt) {
                        self.eng.ensure_valid_selection(VISIBLE_ROWS);
                        if looks_like_secret(&txt) {
                            self.eng.sem_log.log_secret(
                                ts,
                                actor,
                                semantic::NODE_BTN_CAPTURE,
                                "clip.capture",
                                &format!("clip #{id}"),
                            );
                        } else {
                            self.eng.sem_log.log_state(
                                ts,
                                "clip.capture",
                                &format!("clip #{id}"),
                                &format!("{}B", txt.len()),
                            );
                        }
                        changed = true;
                    }
                } else if force {
                    self.eng.set_status(
                        "System clipboard is currently empty",
                        StatusTone::Neutral,
                    );
                    changed = true;
                } else if seq_changed {
                    changed = true;
                }
            }

            let fs_seq = clipboard::fs_sequence();
            if fs_seq != self.last_fs_seq {
                self.last_fs_seq = fs_seq;
                if let Some(txt) = clipboard::fs_get_text() {
                    if !txt.is_empty() {
                        if let Some(id) = self.eng.capture_clipboard(&txt) {
                            self.eng.ensure_valid_selection(VISIBLE_ROWS);
                            if looks_like_secret(&txt) {
                                self.eng.sem_log.log_secret(
                                    ts,
                                    LogActor::Os,
                                    semantic::NODE_LIST_CLIPS,
                                    "clip.capture_fs",
                                    &format!("clip #{id}"),
                                );
                            } else {
                                self.eng.sem_log.log_state(
                                    ts,
                                    "clip.capture_fs",
                                    &format!("clip #{id}"),
                                    &format!("{}B", txt.len()),
                                );
                            }
                            changed = true;
                        }
                    }
                }
            }

            if changed {
                self.persist_if_dirty(actor);
            }
            changed
        }

        fn restore_payload(
            &mut self,
            client: &mut GuiClient,
            id: u64,
            payload: &str,
            note: Option<&str>,
            actor: LogActor,
        ) {
            let ts = now_ms();
            let gui_ok = client.clipboard_set_text(payload).is_ok();
            let _ = clipboard::fs_set_text(payload);
            let (seq, _) = client.clipboard_formats();
            self.last_gui_seq = seq;
            self.eng.clipboard_seq = seq;
            self.last_fs_seq = clipboard::fs_sequence();

            if gui_ok {
                self.eng.mark_restored(id, payload, note);
                if looks_like_secret(payload) {
                    self.eng.sem_log.log_secret(
                        ts,
                        actor,
                        semantic::NODE_BTN_COPY,
                        "clip.restore",
                        &format!("clip #{id}"),
                    );
                } else {
                    let detail = match note {
                        Some(t) => format!("{t} {}B", payload.len()),
                        None => format!("{}B", payload.len()),
                    };
                    if actor == LogActor::Human {
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_COPY,
                            "clip.restore",
                            &format!("clip #{id}"),
                            &detail,
                        );
                    } else {
                        self.eng.sem_log.log_state(
                            ts,
                            "clip.restore",
                            &format!("clip #{id}"),
                            &detail,
                        );
                    }
                }
            } else {
                self.eng.set_status(
                    format!("Clip #{id} saved to session store (compositor busy)"),
                    StatusTone::Warning,
                );
                self.eng.sem_log.log_error(
                    ts,
                    semantic::NODE_BTN_COPY,
                    "clip.restore",
                    &format!("clip #{id}"),
                    "compositor busy",
                );
            }
            self.persist_if_dirty(actor);
        }

        fn copy_selected(&mut self, client: &mut GuiClient) -> bool {
            let Some(item) = self.eng.selected_item().cloned() else {
                return false;
            };
            self.restore_payload(client, item.id, &item.text, None, LogActor::Human);
            true
        }

        fn copy_transformed(&mut self, client: &mut GuiClient, kind: TransformKind) -> bool {
            let Some(item) = self.eng.selected_item().cloned() else {
                return false;
            };
            let transformed = apply_transform(&item.text, kind);
            if transformed.is_empty() {
                self.eng
                    .set_status("Transform produced empty text", StatusTone::Warning);
                return true;
            }
            self.restore_payload(
                client,
                item.id,
                &transformed,
                Some(kind.label()),
                LogActor::Human,
            );
            true
        }

        fn copy_visible_slot(&mut self, client: &mut GuiClient, one_based: usize) -> bool {
            let ids = self.eng.filtered_ids();
            let idx = self.eng.list_scroll + one_based.saturating_sub(1);
            let Some(&id) = ids.get(idx) else {
                return false;
            };
            self.eng.select_by_id(id, VISIBLE_ROWS);
            self.copy_selected(client)
        }

        fn hit_at(&self, x: i32, y: i32) -> Option<HitTarget> {
            let filtered = self.eng.filtered_ids();
            let visible = filtered
                .len()
                .saturating_sub(self.eng.list_scroll)
                .min(VISIBLE_ROWS);
            let preview_scrollable = self
                .eng
                .selected_item()
                .map(|it| wrap_lines(&it.text, PREVIEW_MAX_COLS).len() > PREVIEW_VISIBLE_LINES)
                .unwrap_or(false);
            layout::hit_test(
                x,
                y,
                !self.eng.query.is_empty(),
                visible,
                self.eng.compose.is_some(),
                self.eng.selected_item().is_some(),
                preview_scrollable,
            )
        }

        fn scroll_preview(&mut self, delta: i32) -> bool {
            let Some(item) = self.eng.selected_item() else {
                return false;
            };
            let total = wrap_lines(&item.text, PREVIEW_MAX_COLS).len();
            let max_scroll = total.saturating_sub(PREVIEW_VISIBLE_LINES) as i32;
            let next = (self.eng.preview_scroll as i32 + delta).clamp(0, max_scroll) as usize;
            if next != self.eng.preview_scroll {
                self.eng.preview_scroll = next;
                true
            } else {
                false
            }
        }

        fn handle_click(&mut self, client: &mut GuiClient, target: HitTarget, click_y: i32) -> bool {
            let ts = now_ms();
            if target != HitTarget::ClearHistory {
                self.eng.confirm_clear = false;
            }
            match target {
                HitTarget::SearchClear => {
                    self.eng.set_query(String::new(), VISIBLE_ROWS);
                    self.eng.search_focused = true;
                    self.eng.set_status("Search cleared", StatusTone::Neutral);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_SEARCH_CLEAR,
                        "search.clear",
                        "Search",
                        "cleared",
                    );
                }
                HitTarget::SearchBox => {
                    self.eng.compose = None;
                    self.eng.search_focused = true;
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_SEARCH,
                        "focus",
                        "Search",
                        "focused",
                    );
                }
                HitTarget::TogglePoll => {
                    self.eng.poll_enabled = !self.eng.poll_enabled;
                    self.eng.dirty = true;
                    self.eng.set_status(
                        if self.eng.poll_enabled {
                            "Live clipboard polling resumed"
                        } else {
                            "Live clipboard polling paused"
                        },
                        StatusTone::Neutral,
                    );
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_CHK_LIVE_POLL,
                        "toggle",
                        "Live Poll",
                        if self.eng.poll_enabled { "on" } else { "paused" },
                    );
                    self.persist_if_dirty(LogActor::Human);
                }
                HitTarget::CaptureNow => {
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CAPTURE,
                        "capture",
                        "Clipboard",
                        "manual",
                    );
                    self.poll_clipboard(client, true, LogActor::Human);
                }
                HitTarget::NewClip => {
                    if self.eng.compose.is_some() {
                        self.eng.compose = None;
                        self.eng.set_status("Returned to clip inspector", StatusTone::Neutral);
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_NEW_CLIP,
                            "compose.close",
                            "Inspector",
                            "returned",
                        );
                    } else {
                        self.eng.open_compose_new();
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_NEW_CLIP,
                            "compose.new",
                            "Composer",
                            "opened",
                        );
                    }
                }
                HitTarget::ClearHistory => {
                    let removed = self.eng.press_clear_history(VISIBLE_ROWS);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_CLEAR,
                        "clear",
                        "History",
                        &format!("removed={removed}"),
                    );
                    if removed > 0 {
                        self.persist_if_dirty(LogActor::Human);
                    }
                }
                HitTarget::FilterTab(tab) => {
                    self.eng.search_focused = false;
                    self.eng.set_filter(tab, VISIBLE_ROWS);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::tab_node_id(tab),
                        "tab",
                        tab.label(),
                        "selected",
                    );
                }
                HitTarget::CycleSort => {
                    self.eng.cycle_sort(VISIBLE_ROWS);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_SORT,
                        "sort",
                        "History",
                        self.eng.sort.label(),
                    );
                }
                HitTarget::ListScrollbar => {
                    let mid = (layout::LIST_SCROLLBAR.top + layout::LIST_SCROLLBAR.bottom) / 2;
                    let delta = if click_y < mid { -(VISIBLE_ROWS as i32) } else { VISIBLE_ROWS as i32 };
                    self.eng.scroll_list(delta, VISIBLE_ROWS);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_LIST_CLIPS,
                        "scroll",
                        "Clipboard History",
                        &format!("offset={}", self.eng.list_scroll),
                    );
                }
                HitTarget::RowPin(slot) => {
                    let ids = self.eng.filtered_ids();
                    if let Some(&id) = ids.get(self.eng.list_scroll + slot) {
                        let pinned = self.eng.toggle_pin(id, VISIBLE_ROWS).unwrap_or(false);
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_ROW_PIN_BASE + slot as u32,
                            "pin",
                            &format!("clip #{id}"),
                            if pinned { "pinned" } else { "unpinned" },
                        );
                        self.persist_if_dirty(LogActor::Human);
                    }
                }
                HitTarget::Row(slot) => {
                    self.eng.search_focused = false;
                    self.eng.compose = None;
                    let ids = self.eng.filtered_ids();
                    if let Some(&id) = ids.get(self.eng.list_scroll + slot) {
                        let now = syscall::clock_ns();
                        let is_double = self
                            .last_row_click
                            .map(|(prev_id, ts)| prev_id == id && now.saturating_sub(ts) <= DOUBLE_CLICK_NS)
                            .unwrap_or(false);
                        self.last_row_click = Some((id, now));
                        self.eng.select_by_id(id, VISIBLE_ROWS);
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_ROW_BASE + slot as u32,
                            "select",
                            &format!("clip #{id}"),
                            if is_double { "double_click" } else { "click" },
                        );
                        if is_double {
                            self.copy_selected(client);
                        }
                    }
                }
                HitTarget::PreviewUp => {
                    self.scroll_preview(-3);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_PREVIEW_UP,
                        "preview.scroll",
                        "Preview",
                        &format!("line={}", self.eng.preview_scroll + 1),
                    );
                }
                HitTarget::PreviewDown => {
                    self.scroll_preview(3);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_PREVIEW_DOWN,
                        "preview.scroll",
                        "Preview",
                        &format!("line={}", self.eng.preview_scroll + 1),
                    );
                }
                HitTarget::Transform(kind) => {
                    self.copy_transformed(client, kind);
                }
                HitTarget::EditSelected => {
                    self.eng.open_compose_edit_selected();
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_EDIT,
                        "compose.edit",
                        "Selected Clip",
                        "editing",
                    );
                }
                HitTarget::CopySelected => {
                    self.copy_selected(client);
                }
                HitTarget::PinSelected => {
                    if let Some(id) = self.eng.selected_id {
                        let pinned = self.eng.toggle_pin(id, VISIBLE_ROWS).unwrap_or(false);
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_PIN,
                            "pin",
                            &format!("clip #{id}"),
                            if pinned { "pinned" } else { "unpinned" },
                        );
                        self.persist_if_dirty(LogActor::Human);
                    }
                }
                HitTarget::DeleteSelected => {
                    if let Some(id) = self.eng.selected_id {
                        self.eng.delete_item(id, VISIBLE_ROWS);
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_DELETE,
                            "delete",
                            &format!("clip #{id}"),
                            "deleted",
                        );
                        self.persist_if_dirty(LogActor::Human);
                    }
                }
                HitTarget::ComposeBox => {}
                HitTarget::ComposePinToggle => {
                    if let Some(comp) = self.eng.compose.as_mut() {
                        comp.pin_on_save = !comp.pin_on_save;
                        let pinned = comp.pin_on_save;
                        self.eng.sem_log.log_human(
                            ts,
                            semantic::NODE_CHK_COMPOSE_PIN,
                            "compose.pin",
                            "Composer",
                            if pinned { "on" } else { "off" },
                        );
                    }
                }
                HitTarget::ComposeSaveCopy => {
                    self.commit_compose(client, true);
                }
                HitTarget::ComposeSave => {
                    self.commit_compose(client, false);
                }
                HitTarget::ComposeCancel => {
                    self.eng.compose = None;
                    self.eng.set_status("Cancelled snippet composer", StatusTone::Neutral);
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_COMPOSE_CANCEL,
                        "compose.cancel",
                        "Composer",
                        "cancelled",
                    );
                }
            }
            true
        }

        fn commit_compose(&mut self, client: &mut GuiClient, also_copy: bool) {
            let ts = now_ms();
            let Some(comp) = self.eng.compose.clone() else { return };
            let secret = looks_like_secret(&comp.buffer);
            if let Some(id) = self.eng.save_composed(&comp.buffer, comp.pin_on_save, comp.editing_id) {
                self.eng.ensure_valid_selection(VISIBLE_ROWS);
                if secret {
                    self.eng.sem_log.log_secret(
                        ts,
                        LogActor::Human,
                        semantic::NODE_BTN_COMPOSE_SAVE,
                        "compose.save",
                        &format!("clip #{id}"),
                    );
                } else {
                    self.eng.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_COMPOSE_SAVE,
                        "compose.save",
                        &format!("clip #{id}"),
                        &format!("{}B copy={also_copy}", comp.buffer.len()),
                    );
                }
                if also_copy {
                    self.restore_payload(client, id, &comp.buffer, None, LogActor::Human);
                } else {
                    self.persist_if_dirty(LogActor::Human);
                }
            }
        }

        fn apply_semantic_effect(&mut self, client: &mut GuiClient, effect: SemanticEffect) {
            match effect {
                SemanticEffect::None => {}
                SemanticEffect::CaptureClipboard => {
                    self.poll_clipboard(client, true, LogActor::Agent);
                }
                SemanticEffect::RestoreClipboard { id, payload } => {
                    let ts = now_ms();
                    let gui_ok = client.clipboard_set_text(&payload).is_ok();
                    let _ = clipboard::fs_set_text(&payload);
                    let (seq, _) = client.clipboard_formats();
                    self.last_gui_seq = seq;
                    self.eng.clipboard_seq = seq;
                    self.last_fs_seq = clipboard::fs_sequence();
                    if !gui_ok {
                        self.eng.set_status(
                            format!("Clip #{id} saved to session store (compositor busy)"),
                            StatusTone::Warning,
                        );
                        self.eng.sem_log.log_error(
                            ts,
                            semantic::NODE_BTN_COPY,
                            "clip.restore",
                            &format!("clip #{id}"),
                            "compositor busy",
                        );
                    }
                }
                SemanticEffect::SaveHistory => {
                    self.save_now(LogActor::Agent);
                }
            }
        }

        fn save_now(&mut self, actor: LogActor) {
            let ts = now_ms();
            self.eng.saved_ok = storage::save_history(&self.eng);
            self.eng.dirty = false;
            if self.eng.saved_ok {
                let count = self.eng.items.len();
                self.eng.set_status(
                    format!(
                        "Saved {count} clip{} to /home/.appdata/cliptray",
                        plural_s(count)
                    ),
                    StatusTone::Success,
                );
                self.eng.sem_log.log_file(
                    ts,
                    actor,
                    "history.save",
                    HISTORY_PATH_STR,
                    &format!("{count} clips"),
                );
            } else {
                self.eng.set_status(
                    "Unable to persist history to /home/.appdata/cliptray",
                    StatusTone::Warning,
                );
                self.eng.sem_log.log_error(
                    ts,
                    semantic::NID_APP_CTL,
                    "history.save",
                    HISTORY_PATH_STR,
                    "write failed",
                );
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            self.last_win_pos = (win.x, win.y);
            semantic::build_semantic_tree(&self.eng).commit_if_changed(
                client,
                win,
                &mut self.semantic_hash,
            );
        }

        fn sync_semantic_if_moved(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            if (win.x, win.y) != self.last_win_pos {
                self.publish_semantic(client, win);
            }
        }

        fn handle_key(&mut self, client: &mut GuiClient, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if self.eng.compose.is_some() {
                if vk == VK_ESCAPE {
                    self.eng.compose = None;
                    self.eng.set_status("Cancelled snippet composer", StatusTone::Neutral);
                    return true;
                }
                if ctrl && (vk == VK_RETURN || vk == b'S' as u16) {
                    self.commit_compose(client, true);
                    return true;
                }
                if ctrl && vk == b'P' as u16 {
                    if let Some(comp) = self.eng.compose.as_mut() {
                        comp.pin_on_save = !comp.pin_on_save;
                    }
                    return true;
                }
                if vk == VK_RETURN {
                    if let Some(comp) = self.eng.compose.as_mut() {
                        if comp.buffer.len() < 8192 {
                            comp.buffer.push('\n');
                        }
                    }
                    return true;
                }
                if vk == VK_BACK {
                    if let Some(comp) = self.eng.compose.as_mut() {
                        comp.buffer.pop();
                    }
                    return true;
                }
                if vk == VK_TAB {
                    if let Some(comp) = self.eng.compose.as_mut() {
                        if comp.buffer.len() < 8190 {
                            comp.buffer.push_str("  ");
                        }
                    }
                    return true;
                }
                if !ctrl && !alt {
                    if let Some(ch) = decode_printable(vk, mods, input) {
                        if let Some(comp) = self.eng.compose.as_mut() {
                            if comp.buffer.len() < 8192 {
                                comp.buffer.push(ch);
                                return true;
                            }
                        }
                    }
                }
                return false;
            }

            // Global shortcuts in normal/search mode
            if ctrl {
                match vk {
                    0x43 => {
                        // Ctrl+C: copy selected clip to clipboard
                        return self.copy_selected(client);
                    }
                    0x45 => {
                        // Ctrl+E: edit selected clip
                        self.eng.open_compose_edit_selected();
                        self.eng.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_BTN_EDIT,
                            "key.edit",
                            "Selected Clip",
                            "compose",
                        );
                        return true;
                    }
                    0x46 => {
                        // Ctrl+F: focus search box
                        self.eng.search_focused = true;
                        self.eng.set_status(
                            "Search focused — type to filter, Esc to clear",
                            StatusTone::Neutral,
                        );
                        self.eng.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_INPUT_SEARCH,
                            "key.search",
                            "Search",
                            "focused",
                        );
                        return true;
                    }
                    0x4E => {
                        // Ctrl+N: compose new clip
                        self.eng.open_compose_new();
                        self.eng.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_BTN_NEW_CLIP,
                            "key.new",
                            "Composer",
                            "opened",
                        );
                        return true;
                    }
                    0x50 => {
                        // Ctrl+P: pin/unpin selected clip
                        if let Some(id) = self.eng.selected_id {
                            let pinned = self.eng.toggle_pin(id, VISIBLE_ROWS).unwrap_or(false);
                            self.eng.sem_log.log_human(
                                now_ms(),
                                semantic::NODE_BTN_PIN,
                                "key.pin",
                                &format!("clip #{id}"),
                                if pinned { "pinned" } else { "unpinned" },
                            );
                            self.persist_if_dirty(LogActor::Human);
                            return true;
                        }
                    }
                    0x53 => {
                        // Ctrl+S: persist history immediately
                        self.save_now(LogActor::Human);
                        return true;
                    }
                    0x44 => {
                        // Ctrl+D: delete selected clip
                        if let Some(id) = self.eng.selected_id {
                            self.eng.delete_item(id, VISIBLE_ROWS);
                            self.eng.sem_log.log_human(
                                now_ms(),
                                semantic::NODE_BTN_DELETE,
                                "key.delete",
                                &format!("clip #{id}"),
                                "deleted",
                            );
                            self.persist_if_dirty(LogActor::Human);
                            return true;
                        }
                    }
                    0x52 => {
                        // Ctrl+R: capture system clipboard now
                        self.poll_clipboard(client, true, LogActor::Human);
                        return true;
                    }
                    0x31..=0x39 => {
                        return self.copy_visible_slot(client, (vk - 0x30) as usize);
                    }
                    _ => return false,
                }
            }

            if alt {
                match vk {
                    0x50 => {
                        if let Some(id) = self.eng.selected_id {
                            let pinned = self.eng.toggle_pin(id, VISIBLE_ROWS).unwrap_or(false);
                            self.eng.sem_log.log_human(
                                now_ms(),
                                semantic::NODE_BTN_PIN,
                                "key.pin",
                                &format!("clip #{id}"),
                                if pinned { "pinned" } else { "unpinned" },
                            );
                            self.persist_if_dirty(LogActor::Human);
                            return true;
                        }
                    }
                    VK_UP => return self.scroll_preview(-3),
                    VK_DOWN => return self.scroll_preview(3),
                    _ => {}
                }
                return false;
            }

            match vk {
                VK_UP => {
                    self.eng.move_selection(-1, VISIBLE_ROWS);
                    return true;
                }
                VK_DOWN => {
                    self.eng.move_selection(1, VISIBLE_ROWS);
                    return true;
                }
                VK_LEFT if !self.eng.search_focused && self.eng.query.is_empty() => {
                    let prev = self.eng.filter.prev();
                    self.eng.set_filter(prev, VISIBLE_ROWS);
                    return true;
                }
                VK_RIGHT if !self.eng.search_focused && self.eng.query.is_empty() => {
                    let next = self.eng.filter.next();
                    self.eng.set_filter(next, VISIBLE_ROWS);
                    return true;
                }
                VK_PRIOR => {
                    self.eng.move_selection(-(VISIBLE_ROWS as i32), VISIBLE_ROWS);
                    return true;
                }
                VK_NEXT => {
                    self.eng.move_selection(VISIBLE_ROWS as i32, VISIBLE_ROWS);
                    return true;
                }
                VK_HOME if self.eng.query.is_empty() => {
                    self.eng.move_selection(-10_000, VISIBLE_ROWS);
                    return true;
                }
                VK_END if self.eng.query.is_empty() => {
                    self.eng.move_selection(10_000, VISIBLE_ROWS);
                    return true;
                }
                VK_RETURN => {
                    return self.copy_selected(client);
                }
                VK_TAB => {
                    let next = if shift {
                        self.eng.filter.prev()
                    } else {
                        self.eng.filter.next()
                    };
                    self.eng.set_filter(next, VISIBLE_ROWS);
                    self.eng.sem_log.log_human(
                        now_ms(),
                        semantic::tab_node_id(next),
                        "key.tab",
                        next.label(),
                        "selected",
                    );
                    return true;
                }
                VK_ESCAPE => {
                    if self.eng.confirm_clear {
                        self.eng.confirm_clear = false;
                        self.eng.set_status("Clear cancelled", StatusTone::Neutral);
                        return true;
                    }
                    if !self.eng.query.is_empty() {
                        self.eng.set_query(String::new(), VISIBLE_ROWS);
                        self.eng.set_status("Search cleared", StatusTone::Neutral);
                        return true;
                    }
                    if self.eng.search_focused {
                        self.eng.search_focused = false;
                        self.eng.set_status("List focused — use Up/Down and Enter to copy", StatusTone::Neutral);
                        return true;
                    }
                    return false;
                }
                VK_DELETE if self.eng.query.is_empty() => {
                    if let Some(id) = self.eng.selected_id {
                        self.eng.delete_item(id, VISIBLE_ROWS);
                        self.eng.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_BTN_DELETE,
                            "key.delete",
                            &format!("clip #{id}"),
                            "deleted",
                        );
                        self.persist_if_dirty(LogActor::Human);
                        return true;
                    }
                    return false;
                }
                VK_BACK => {
                    if !self.eng.query.is_empty() {
                        let mut q = self.eng.query.clone();
                        q.pop();
                        self.eng.search_focused = true;
                        self.eng.set_query(q, VISIBLE_ROWS);
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            // Typing any printable key filters live in the search box!
            if let Some(ch) = decode_printable(vk, mods, input) {
                if self.eng.query.len() < 96 {
                    let mut q = self.eng.query.clone();
                    q.push(ch);
                    self.eng.search_focused = true;
                    self.eng.set_query(q, VISIBLE_ROWS);
                    return true;
                }
            }
            false
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, win.active, &self.eng, self.ptr);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }
    }

    fn decode_printable(vk: u16, mods: u32, input: u32) -> Option<char> {
        if let Some(ch) = key_char(vk, mods, input) {
            if !ch.is_control() {
                return Some(ch);
            }
        }
        let b = vk_to_ascii(vk, mods)?;
        if (0x20..=0x7E).contains(&b) {
            Some(b as char)
        } else {
            None
        }
    }

    fn read_live_clipboard_payload(client: &mut GuiClient, fmts: &[u32]) -> Option<String> {
        if fmts.is_empty() {
            return None;
        }
        if let Some(txt) = client.clipboard_get_text() {
            if !txt.is_empty() {
                return Some(txt);
            }
        }
        if fmts.contains(&clipboard::CF_URI_LIST) || fmts.contains(&clipboard::CF_HDROP) {
            let (paths, _cut) = client.clipboard_get_files();
            if !paths.is_empty() {
                return Some(paths.join("\n"));
            }
        }
        None
    }

    pub fn main(_args: &[u8]) -> i32 {
        let start_ns = syscall::clock_ns();
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let font = Font8x16::embedded();
        let mut app = ClipTrayApp::new(&mut client);

        // Let the launching terminal settle and receive initial compositor theme/clipboard state
        // before presenting the window.
        let present_at = start_ns.saturating_add(STARTUP_WARMUP_NS);
        loop {
            for ev in client.drain_events() {
                if matches!(ev, UiEvent::Disconnected) {
                    return 0;
                }
            }
            let now = syscall::clock_ns();
            if now >= present_at {
                break;
            }
            let wait_ns = (present_at - now).min(200_000_000);
            if client.is_disconnected() || client.wait_next(&[], wait_ns).is_err() {
                return 0;
            }
        }

        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "ClipTray")
        else {
            return 2;
        };
        app.draw(&mut client, &mut win, &font);
        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);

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
                            app.ptr = PointerState::default();
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(&mut client, k.vk, k.modifiers, k.input);
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let pre_tree = semantic::build_semantic_tree_for_dispatch(
                            &app.eng,
                            act.node_id,
                            arg_str,
                        );
                        let mut pending_effect = SemanticEffect::None;
                        let mut logger = core::mem::replace(
                            &mut app.eng.sem_log,
                            app_semantic::SemanticLogger::new("cliptray"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut logger,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, effect) =
                                    semantic::handle_semantic_act(&mut app.eng, nid, action);
                                if outcome == app_semantic::SemanticOutcome::Ok {
                                    pending_effect = effect;
                                }
                                outcome
                            },
                        );
                        let inner = core::mem::replace(&mut app.eng.sem_log, logger);
                        for e in inner.entries() {
                            let entry_ts = if e.ts_ms == 0 { ts } else { e.ts_ms };
                            app.eng.sem_log.record(
                                entry_ts,
                                e.node_id,
                                e.act_id,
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
                            app.apply_semantic_effect(&mut client, pending_effect);
                            app.persist_if_dirty(LogActor::Agent);
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = app.hit_at(p.x, p.y);
                            app.ptr.hover = hit;
                            app.ptr.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hover = app.hit_at(p.x, p.y);
                                if app.ptr.hover != hover {
                                    app.ptr.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.ptr.pressed.take() {
                                app.ptr.hover = app.hit_at(p.x, p.y);
                                if app.ptr.hover == Some(target) {
                                    redraw |= app.handle_click(&mut client, target, p.y);
                                } else {
                                    redraw = true;
                                }
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            let step = if p.wheel > 0 { -1 } else if p.wheel < 0 { 1 } else { 0 };
                            if step != 0 {
                                if layout::PREVIEW_BOX.contains_point(p.x, p.y) {
                                    if app.scroll_preview(step * 2) {
                                        app.eng.sem_log.log_human(
                                            ts,
                                            semantic::NODE_DOC_PREVIEW,
                                            "wheel.preview",
                                            "Preview",
                                            &format!("line={}", app.eng.preview_scroll + 1),
                                        );
                                        redraw = true;
                                    }
                                } else if layout::LIST_PANEL.contains_point(p.x, p.y) {
                                    app.eng.scroll_list(step, VISIBLE_ROWS);
                                    app.eng.sem_log.log_human(
                                        ts,
                                        semantic::NODE_LIST_CLIPS,
                                        "wheel.scroll",
                                        "Clipboard History",
                                        &format!("offset={}", app.eng.list_scroll),
                                    );
                                    redraw = true;
                                }
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if app.poll_clipboard(&mut client, false, LogActor::Os) {
                redraw = true;
            }
            if redraw {
                app.draw(&mut client, &mut win, &font);
            } else {
                app.sync_semantic_if_moved(&mut client, &win);
            }
            let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_next(&[], POLL_INTERVAL_NS).is_err() {
                app.persist_if_dirty(LogActor::App);
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let eng = engine::ClipTrayEngine::new_with_samples();
        println!("{}", semantic::schema_json(&eng));
    }
}
