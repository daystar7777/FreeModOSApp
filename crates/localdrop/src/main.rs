//! LocalDrop — Native FreeModOS `uitk` LocalSend v2 LAN file sharing & peer transfer utility.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;

#[cfg(target_os = "none")]
mod platform;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_ESCAPE, VK_RETURN,
        VK_TAB, WS_VISIBLE,
    };

    const VK_F4: u16 = 0x73;

    use crate::{
        engine::{
            build_prepare_upload_json, parent_dir, AppState, Hit, Layout, StatusTone, Tab,
            BROWSER_ROWS, HISTORY_ROWS, QUEUE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
        },
        platform, ui,
    };

    struct Runner {
        state: AppState,
        drag: Option<(i32, i32)>,
        pressed: Option<Hit>,
    }

    impl Runner {
        fn new() -> Self {
            let mut state = AppState::new();
            platform::init_storage_and_load(&mut state);
            Self {
                state,
                drag: None,
                pressed: None,
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            {
                let mut surf = client.surface_mut(win);
                ui::paint(&mut surf, font, &self.state, win.active);
            }
            let _ = client.commit_full(win);
        }

        fn handle_hit(&mut self, hit: Hit) {
            // Clicking outside inputs unfocuses unless clicking an input itself
            if !matches!(hit, Hit::Input(_)) {
                self.state.focused_input = None;
            }
            match hit {
                Hit::Input(field) => {
                    self.state.focused_input = Some(field);
                }
                Hit::NavTab(tab) => {
                    self.state.tab = tab;
                    if tab == Tab::Receive {
                        platform::refresh_inbox(&mut self.state);
                    }
                    self.state.set_status(StatusTone::Info, format!("View: {}", tab.label()));
                }
                Hit::SidebarPing => {
                    platform::probe_active_peer(&mut self.state);
                }
                Hit::SidebarCopyFp | Hit::CfgCopyFp => {
                    let fp = self.state.identity.fingerprint.clone();
                    if platform::copy_to_clipboard(&fp) {
                        self.state.set_status(StatusTone::Ok, "Copied SHA-256 device fingerprint to clipboard");
                    } else {
                        self.state.set_status(StatusTone::Info, format!("Fingerprint: {}", fp));
                    }
                }

                // ---- Send Files ----
                Hit::SendHashAll => platform::hash_all_queued(&mut self.state),
                Hit::SendPushNow => platform::send_queue_now(&mut self.state),
                Hit::BrowserUp => {
                    let parent = parent_dir(&self.state.current_dir);
                    self.state.current_dir = parent;
                    platform::refresh_browser(&mut self.state);
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Browsing {}", self.state.current_dir),
                    );
                }
                Hit::BrowserRefresh => {
                    platform::refresh_browser(&mut self.state);
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Refreshed {}", self.state.current_dir),
                    );
                }
                Hit::BrowserNewSample => platform::create_sample_note(&mut self.state),
                Hit::BrowserRow(idx) => {
                    if let Some(entry) = self.state.browser_entries.get(idx).cloned() {
                        if entry.is_dir {
                            self.state.current_dir = entry.full_path;
                            platform::refresh_browser(&mut self.state);
                            self.state.set_status(
                                StatusTone::Info,
                                format!("Opened {}", self.state.current_dir),
                            );
                        } else if let Some(added_path) = self.state.toggle_queue_browser_entry(idx) {
                            platform::hash_queued_path(&mut self.state, &added_path);
                        }
                    }
                }
                Hit::BrowserPrev => {
                    self.state.browser_scroll = self.state.browser_scroll.saturating_sub(BROWSER_ROWS);
                }
                Hit::BrowserNext => {
                    let max_s = self.state.browser_entries.len().saturating_sub(BROWSER_ROWS);
                    self.state.browser_scroll = (self.state.browser_scroll + BROWSER_ROWS).min(max_s);
                }
                Hit::QueueSaveManifest => platform::export_manifest_json(&mut self.state),
                Hit::QueueClear => self.state.clear_queue(),
                Hit::QueueRemove(idx) => self.state.remove_queue_index(idx),
                Hit::QueuePrev => {
                    self.state.queue_scroll = self.state.queue_scroll.saturating_sub(1);
                }
                Hit::QueueNext => {
                    let max_s = self.state.queue.len().saturating_sub(QUEUE_ROWS);
                    self.state.queue_scroll = (self.state.queue_scroll + 1).min(max_s);
                }
                Hit::CopyManifestJson => {
                    let json = build_prepare_upload_json(&self.state.identity, &self.state.queue);
                    if platform::copy_to_clipboard(&json) {
                        self.state.set_status(
                            StatusTone::Ok,
                            format!("Copied LocalSend v2 manifest JSON ({} B) to clipboard", json.len()),
                        );
                    } else {
                        platform::export_manifest_json(&mut self.state);
                    }
                }
                Hit::QuickPeerChip(idx) => self.state.select_peer(idx),
                Hit::SendProtoToggle => {
                    self.state.send_proto = self.state.send_proto.toggle();
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Send transport switched to {}", self.state.send_proto.label()),
                    );
                }
                Hit::SendAnnounce => platform::register_with_active_peer(&mut self.state),

                // ---- LAN Peers ----
                Hit::PeersProbeSelected | Hit::PeerPing => {
                    platform::probe_active_peer(&mut self.state);
                }
                Hit::PeersAddNew => self.state.add_new_peer_draft(),
                Hit::PeerRow(idx) => self.state.select_peer(idx),
                Hit::PeerProtoToggle => {
                    self.state.edit_peer_proto = self.state.edit_peer_proto.toggle();
                }
                Hit::PeerTypeToggle => {
                    self.state.edit_peer_type = self.state.edit_peer_type.next();
                }
                Hit::PeerSave => {
                    if self.state.save_edited_peer() {
                        let _ = platform::save_peers_to_disk(&self.state);
                    }
                }
                Hit::PeerRegister => platform::register_with_active_peer(&mut self.state),
                Hit::PeerUseInSend => {
                    let idx = self.state.selected_peer;
                    self.state.select_peer(idx);
                    self.state.tab = Tab::Send;
                }
                Hit::PeerDelete => {
                    if self.state.delete_selected_peer() {
                        let _ = platform::save_peers_to_disk(&self.state);
                    }
                }

                // ---- Receive / Pull ----
                Hit::ReceiveFetchOffer => platform::fetch_remote_offer(&mut self.state),
                Hit::ReceiveDownloadAll => platform::pull_all_offers(&mut self.state),
                Hit::ReceiveStageDemo => self.state.stage_demo_remote_offer(),
                Hit::ReceivePullOffer(i) => platform::pull_offer_index(&mut self.state, i),
                Hit::InboxVerifyAll => platform::verify_all_inbox(&mut self.state),
                Hit::InboxRefresh => {
                    platform::refresh_inbox(&mut self.state);
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Inbox refreshed ({} files)", self.state.inbox_entries.len()),
                    );
                }
                Hit::InboxRow(idx) => {
                    if let Some(entry) = self.state.inbox_entries.get(idx).cloned() {
                        let _ = platform::copy_to_clipboard(&entry.full_path);
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Copied path: {}", entry.full_path),
                        );
                    }
                }

                // ---- Transfer History ----
                Hit::HistoryExport => platform::export_history_log(&mut self.state),
                Hit::HistoryClear => {
                    self.state.history.clear();
                    self.state.selected_history = 0;
                    self.state.history_scroll = 0;
                    let _ = platform::save_history_to_disk(&self.state);
                    self.state.set_status(StatusTone::Info, "Cleared transfer audit history");
                }
                Hit::HistoryFilter(f) => {
                    self.state.history_filter = f;
                    self.state.history_scroll = 0;
                    self.state.selected_history = 0;
                    self.state.clamp_scrolls();
                }
                Hit::HistoryPrev => {
                    self.state.history_scroll = self.state.history_scroll.saturating_sub(HISTORY_ROWS);
                }
                Hit::HistoryNext => {
                    let len = self.state.filtered_history_indices().len();
                    let max_s = len.saturating_sub(HISTORY_ROWS);
                    self.state.history_scroll = (self.state.history_scroll + HISTORY_ROWS).min(max_s);
                }
                Hit::HistoryRow(fidx) => {
                    self.state.selected_history = fidx;
                }
                Hit::HistoryCopySha => {
                    let filtered = self.state.filtered_history_indices();
                    if let Some(&hidx) = filtered.get(self.state.selected_history) {
                        if let Some(rec) = self.state.history.get(hidx) {
                            if !rec.sha256.is_empty() && platform::copy_to_clipboard(&rec.sha256) {
                                self.state.set_status(StatusTone::Ok, "Copied record SHA-256 digest to clipboard");
                            } else {
                                self.state.set_status(StatusTone::Info, "Selected record has no SHA-256 digest");
                            }
                        }
                    }
                }

                // ---- Settings ----
                Hit::CfgSave => {
                    if self.state.save_settings_from_inputs() {
                        let _ = platform::save_config_to_disk(&self.state);
                    }
                }
                Hit::CfgCheckLan => platform::check_lan_adapter(&mut self.state),
                Hit::CfgProtoToggle => {
                    self.state.cfg_proto = self.state.cfg_proto.toggle();
                }
                Hit::CfgTypeToggle => {
                    self.state.cfg_type = self.state.cfg_type.next();
                }
                Hit::CfgRegenFp => {
                    let seed = userlib::syscall::clock_ns() ^ userlib::syscall::ticks();
                    self.state.identity.regenerate_fingerprint(seed);
                    let _ = platform::save_config_to_disk(&self.state);
                    self.state.set_status(StatusTone::Ok, "Generated new SHA-256 device fingerprint");
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            if vk == VK_ESCAPE {
                if self.state.focused_input.is_some() {
                    self.state.focused_input = None;
                    return true;
                }
                return false;
            }
            if vk == VK_TAB {
                self.state.cycle_focus();
                return true;
            }
            if self.state.focused_input.is_some() {
                if vk == VK_BACK {
                    return self.state.backspace();
                }
                if vk == VK_RETURN {
                    match self.state.tab {
                        Tab::Peers => self.handle_hit(Hit::PeerSave),
                        Tab::Settings => self.handle_hit(Hit::CfgSave),
                        Tab::Receive => self.handle_hit(Hit::ReceiveFetchOffer),
                        _ => self.state.focused_input = None,
                    }
                    return true;
                }
                if mods & MOD_CTRL == 0 {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        if b.is_ascii_graphic() || b == b' ' {
                            return self.state.type_char(b as char);
                        }
                    }
                }
                return false;
            }

            // Global single-key / Ctrl shortcuts when not editing a text box
            let Some(b) = vk_to_ascii(vk, mods) else {
                return false;
            };
            match b {
                b'1' => self.handle_hit(Hit::NavTab(Tab::Send)),
                b'2' => self.handle_hit(Hit::NavTab(Tab::Peers)),
                b'3' => self.handle_hit(Hit::NavTab(Tab::Receive)),
                b'4' => self.handle_hit(Hit::NavTab(Tab::History)),
                b'5' => self.handle_hit(Hit::NavTab(Tab::Settings)),
                b'h' | b'H' => self.handle_hit(Hit::SendHashAll),
                b's' | b'S' => {
                    if self.state.tab == Tab::Settings {
                        self.handle_hit(Hit::CfgSave);
                    } else if self.state.tab == Tab::Peers {
                        self.handle_hit(Hit::PeerSave);
                    } else {
                        self.handle_hit(Hit::SendPushNow);
                    }
                }
                b'p' | b'P' => self.handle_hit(Hit::SidebarPing),
                b'r' | b'R' => {
                    if self.state.tab == Tab::Receive {
                        self.handle_hit(Hit::InboxRefresh);
                    } else {
                        self.handle_hit(Hit::BrowserRefresh);
                    }
                }
                b'd' | b'D' if self.state.tab == Tab::Receive => {
                    self.handle_hit(Hit::ReceiveStageDemo);
                }
                _ => return false,
            }
            true
        }

        fn handle_wheel(&mut self, x: i32, y: i32, delta: i32) -> bool {
            let up = delta > 0;
            match self.state.tab {
                Tab::Send => {
                    if Layout::browser_card().contains_point(x, y) {
                        if up {
                            self.state.browser_scroll = self.state.browser_scroll.saturating_sub(2);
                        } else {
                            let max_s = self.state.browser_entries.len().saturating_sub(BROWSER_ROWS);
                            self.state.browser_scroll = (self.state.browser_scroll + 2).min(max_s);
                        }
                        return true;
                    }
                    if Layout::queue_card().contains_point(x, y) {
                        if up {
                            self.state.queue_scroll = self.state.queue_scroll.saturating_sub(1);
                        } else {
                            let max_s = self.state.queue.len().saturating_sub(QUEUE_ROWS);
                            self.state.queue_scroll = (self.state.queue_scroll + 1).min(max_s);
                        }
                        return true;
                    }
                }
                Tab::History => {
                    if Layout::history_table_card().contains_point(x, y) {
                        if up {
                            self.state.history_scroll = self.state.history_scroll.saturating_sub(2);
                        } else {
                            let len = self.state.filtered_history_indices().len();
                            let max_s = len.saturating_sub(HISTORY_ROWS);
                            self.state.history_scroll = (self.state.history_scroll + 2).min(max_s);
                        }
                        return true;
                    }
                }
                _ => {}
            }
            false
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let start_ns = userlib::syscall::clock_ns();
        let mut runner = Runner::new();
        // Ensure the launching terminal finishes echoing before presenting the GUI window.
        for _ in 0..2000 {
            if userlib::syscall::clock_ns().saturating_sub(start_ns) >= 1_500_000_000 {
                break;
            }
            let _ = userlib::syscall::sleep_ticks(5);
        }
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
            "LocalDrop",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        runner.draw(&mut client, &mut win, &font);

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
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            runner.drag = None;
                            runner.pressed = None;
                            runner.state.hover = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if k.modifiers & MOD_ALT != 0 && k.vk == VK_F4 {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= runner.handle_key(k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = Layout::hit_test(&runner.state, p.x, p.y);
                            runner.state.hover = hit;
                            runner.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                runner.drag = Some((p.x, p.y));
                            } else if hit.is_none() {
                                runner.state.focused_input = None;
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = runner.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hover = Layout::hit_test(&runner.state, p.x, p.y);
                                if runner.state.hover != hover {
                                    runner.state.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = runner.pressed.take() {
                                let current = Layout::hit_test(&runner.state, p.x, p.y);
                                runner.state.hover = current;
                                if current == Some(target) {
                                    runner.handle_hit(target);
                                }
                                redraw = true;
                            }
                            runner.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            redraw |= runner.handle_wheel(p.x, p.y, p.wheel as i32);
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                runner.draw(&mut client, &mut win, &font);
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
