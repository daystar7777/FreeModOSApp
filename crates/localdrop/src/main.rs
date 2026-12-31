//! LocalDrop — Native FreeModOS `uitk` LocalSend v2 LAN file sharing & peer transfer utility.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;

#[cfg(target_os = "none")]
mod platform;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use app_semantic::{
        dispatch_semantic_act_logged, LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL,
    };
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE,
        VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{
            build_prepare_upload_json, now_ms, parent_dir, AppState, Hit, InputField, Layout,
            StatusTone, Tab, BROWSER_ROWS, HISTORY_ROWS, INBOX_ROWS, PEER_ROWS, QUEUE_ROWS, WIN_H,
            WIN_W, WIN_X, WIN_Y,
        },
        platform,
        semantic::{self, ids, PlatformOp},
        ui,
    };

    struct Runner {
        state: AppState,
        drag: Option<(i32, i32)>,
        pressed: Option<Hit>,
        semantic_hash: u64,
    }

    impl Runner {
        fn new() -> Self {
            let mut state = AppState::new();
            platform::init_storage_and_load(&mut state);
            Self {
                state,
                drag: None,
                pressed: None,
                semantic_hash: 0,
            }
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            {
                let mut surf = client.surface_mut(win);
                ui::paint(&mut surf, font, &self.state, win.active);
            }
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state);
            let _ = tree.commit_if_changed(client, win, &mut self.semantic_hash);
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
                "localdrop",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn input_node_id(field: InputField) -> u32 {
            match field {
                InputField::SendHost => ids::INPUT_SEND_HOST,
                InputField::SendPort => ids::INPUT_SEND_PORT,
                InputField::SendPin => ids::INPUT_SEND_PIN,
                InputField::PeerAlias => ids::INPUT_PEER_ALIAS,
                InputField::PeerHost => ids::INPUT_PEER_HOST,
                InputField::PeerPort => ids::INPUT_PEER_PORT,
                InputField::PeerModel => ids::INPUT_PEER_MODEL,
                InputField::PullEndpoint => ids::INPUT_PULL_ENDPOINT,
                InputField::PullPin => ids::INPUT_PULL_PIN,
                InputField::CfgAlias => ids::INPUT_CFG_ALIAS,
                InputField::CfgModel => ids::INPUT_CFG_MODEL,
                InputField::CfgPort => ids::INPUT_CFG_PORT,
                InputField::CfgPin => ids::INPUT_CFG_PIN,
            }
        }

        fn run_platform_op(&mut self, op: PlatformOp) {
            match op {
                PlatformOp::None => {}
                PlatformOp::RefreshBrowser => platform::refresh_browser(&mut self.state),
                PlatformOp::RefreshInbox => platform::refresh_inbox(&mut self.state),
                PlatformOp::HashQueuedIndex(idx) => {
                    if let Some(path) = self.state.queue.get(idx).map(|q| q.path.clone()) {
                        platform::hash_queued_path(&mut self.state, &path);
                    }
                }
                PlatformOp::HashAllQueued => platform::hash_all_queued(&mut self.state),
                PlatformOp::SendQueueNow => platform::send_queue_now(&mut self.state),
                PlatformOp::CreateSampleNote => platform::create_sample_note(&mut self.state),
                PlatformOp::ExportManifestJson => platform::export_manifest_json(&mut self.state),
                PlatformOp::CopyManifestJson => {
                    let json =
                        build_prepare_upload_json(&self.state.identity, &self.state.queue);
                    if platform::copy_to_clipboard(&json) {
                        self.state.set_status(
                            StatusTone::Ok,
                            format!(
                                "Copied LocalSend v2 manifest JSON ({} B) to clipboard",
                                json.len()
                            ),
                        );
                    } else {
                        platform::export_manifest_json(&mut self.state);
                    }
                }
                PlatformOp::CopyFingerprint => {
                    let fp = self.state.identity.fingerprint.clone();
                    if platform::copy_to_clipboard(&fp) {
                        self.state.set_status(
                            StatusTone::Ok,
                            "Copied SHA-256 device fingerprint to clipboard",
                        );
                    } else {
                        self.state
                            .set_status(StatusTone::Info, format!("Fingerprint: {}", fp));
                    }
                }
                PlatformOp::ProbeActivePeer => platform::probe_active_peer(&mut self.state),
                PlatformOp::RegisterActivePeer => {
                    platform::register_with_active_peer(&mut self.state)
                }
                PlatformOp::SavePeers => {
                    let _ = platform::save_peers_to_disk(&self.state);
                }
                PlatformOp::SaveConfig => {
                    let _ = platform::save_config_to_disk(&self.state);
                }
                PlatformOp::RegenFingerprint => {
                    let seed = userlib::syscall::clock_ns() ^ userlib::syscall::ticks();
                    self.state.identity.regenerate_fingerprint(seed);
                    let _ = platform::save_config_to_disk(&self.state);
                    self.state.set_status(
                        StatusTone::Ok,
                        "Generated new SHA-256 device fingerprint",
                    );
                }
                PlatformOp::CheckLanAdapter => platform::check_lan_adapter(&mut self.state),
                PlatformOp::FetchRemoteOffer => platform::fetch_remote_offer(&mut self.state),
                PlatformOp::PullAllOffers => platform::pull_all_offers(&mut self.state),
                PlatformOp::PullOfferIndex(i) => platform::pull_offer_index(&mut self.state, i),
                PlatformOp::VerifyAllInbox => platform::verify_all_inbox(&mut self.state),
                PlatformOp::CopyInboxPath(idx) => {
                    if let Some(entry) = self.state.inbox_entries.get(idx).cloned() {
                        let _ = platform::copy_to_clipboard(&entry.full_path);
                        self.state.set_status(
                            StatusTone::Info,
                            format!("Copied path: {}", entry.full_path),
                        );
                    }
                }
                PlatformOp::ExportHistoryLog => platform::export_history_log(&mut self.state),
                PlatformOp::SaveHistory => {
                    let _ = platform::save_history_to_disk(&self.state);
                }
                PlatformOp::CopyHistorySha => {
                    let filtered = self.state.filtered_history_indices();
                    if let Some(&hidx) = filtered.get(self.state.selected_history) {
                        if let Some(rec) = self.state.history.get(hidx) {
                            if !rec.sha256.is_empty() && platform::copy_to_clipboard(&rec.sha256) {
                                self.state.set_status(
                                    StatusTone::Ok,
                                    "Copied record SHA-256 digest to clipboard",
                                );
                            } else {
                                self.state.set_status(
                                    StatusTone::Info,
                                    "Selected record has no SHA-256 digest",
                                );
                            }
                        }
                    }
                }
            }
        }

        fn handle_hit(&mut self, hit: Hit) {
            let ts = now_ms();
            // Clicking outside inputs unfocuses unless clicking an input itself
            if !matches!(hit, Hit::Input(_)) {
                self.state.focused_input = None;
            }
            match hit {
                Hit::Input(field) => {
                    self.state.focused_input = Some(field);
                    self.state.sem_log.log_human(
                        ts,
                        Self::input_node_id(field),
                        "focus",
                        field.label(),
                        "",
                    );
                }
                Hit::NavTab(tab) => {
                    self.state.tab = tab;
                    if tab == Tab::Receive {
                        platform::refresh_inbox(&mut self.state);
                    }
                    self.state
                        .set_status(StatusTone::Info, format!("View: {}", tab.label()));
                    self.state.sem_log.log_human(
                        ts,
                        ids::TAB_SEND + tab.index() as u32,
                        "tab",
                        tab.label(),
                        "",
                    );
                }
                Hit::SidebarPing => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::SIDEBAR_PING, "click", "Ping Peer", "");
                    platform::probe_active_peer(&mut self.state);
                }
                Hit::SidebarCopyFp | Hit::CfgCopyFp => {
                    self.state.sem_log.log_human(
                        ts,
                        if matches!(hit, Hit::SidebarCopyFp) {
                            ids::SIDEBAR_COPY_FP
                        } else {
                            ids::CFG_COPY_FP
                        },
                        "click",
                        "Copy Fingerprint",
                        "",
                    );
                    self.run_platform_op(PlatformOp::CopyFingerprint);
                }

                // ---- Send Files ----
                Hit::SendHashAll => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::SEND_HASH_ALL, "click", "Hash All", "");
                    platform::hash_all_queued(&mut self.state);
                }
                Hit::SendPushNow => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::SEND_PUSH_NOW, "click", "Send Now", "");
                    platform::send_queue_now(&mut self.state);
                }
                Hit::BrowserUp => {
                    let parent = parent_dir(&self.state.current_dir);
                    self.state.current_dir = parent;
                    self.state.selected_browser = 0;
                    platform::refresh_browser(&mut self.state);
                    let dir = self.state.current_dir.clone();
                    self.state
                        .sem_log
                        .log_human(ts, ids::BROWSER_UP, "browser.up", &dir, "");
                    self.state
                        .set_status(StatusTone::Info, format!("Browsing {}", dir));
                }
                Hit::BrowserRefresh => {
                    platform::refresh_browser(&mut self.state);
                    let dir = self.state.current_dir.clone();
                    self.state
                        .sem_log
                        .log_human(ts, ids::BROWSER_REFRESH, "browser.refresh", &dir, "");
                    self.state
                        .set_status(StatusTone::Info, format!("Refreshed {}", dir));
                }
                Hit::BrowserNewSample => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::BROWSER_NEW_SAMPLE,
                        "click",
                        "New Sample Note",
                        "",
                    );
                    platform::create_sample_note(&mut self.state);
                }
                Hit::BrowserRow(idx) => {
                    if let Some(entry) = self.state.browser_entries.get(idx).cloned() {
                        self.state.selected_browser = idx;
                        if entry.is_dir {
                            self.state.current_dir = entry.full_path;
                            self.state.selected_browser = 0;
                            platform::refresh_browser(&mut self.state);
                            let dir = self.state.current_dir.clone();
                            self.state.sem_log.log_human(
                                ts,
                                ids::BROWSER_SCROLL,
                                "browser.open",
                                &dir,
                                "",
                            );
                            self.state
                                .set_status(StatusTone::Info, format!("Opened {}", dir));
                        } else if let Some(added_path) =
                            self.state.toggle_queue_browser_entry(idx)
                        {
                            platform::hash_queued_path(&mut self.state, &added_path);
                            self.state.sem_log.log_human(
                                ts,
                                ids::BROWSER_SCROLL,
                                "queue.add",
                                &entry.name,
                                "",
                            );
                        } else {
                            self.state.sem_log.log_human(
                                ts,
                                ids::BROWSER_SCROLL,
                                "queue.remove",
                                &entry.name,
                                "",
                            );
                        }
                    }
                }
                Hit::BrowserPrev => {
                    self.state.browser_scroll =
                        self.state.browser_scroll.saturating_sub(BROWSER_ROWS);
                    self.state.sem_log.log_human(
                        ts,
                        ids::BROWSER_PREV,
                        "scroll",
                        "File Browser",
                        &format!("offset={}", self.state.browser_scroll),
                    );
                }
                Hit::BrowserNext => {
                    let max_s = self.state.browser_entries.len().saturating_sub(BROWSER_ROWS);
                    self.state.browser_scroll =
                        (self.state.browser_scroll + BROWSER_ROWS).min(max_s);
                    self.state.sem_log.log_human(
                        ts,
                        ids::BROWSER_NEXT,
                        "scroll",
                        "File Browser",
                        &format!("offset={}", self.state.browser_scroll),
                    );
                }
                Hit::QueueSaveManifest => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::QUEUE_SAVE_MANIFEST,
                        "click",
                        "Save Manifest",
                        "",
                    );
                    platform::export_manifest_json(&mut self.state);
                }
                Hit::QueueClear => {
                    self.state.clear_queue();
                    self.state
                        .sem_log
                        .log_human(ts, ids::QUEUE_CLEAR, "click", "Clear Queue", "");
                }
                Hit::QueueRemove(idx) => {
                    self.state.remove_queue_index(idx);
                    self.state.sem_log.log_human(
                        ts,
                        ids::QUEUE_SCROLL,
                        "queue.remove",
                        "Transfer Queue",
                        &format!("idx={}", idx),
                    );
                }
                Hit::QueuePrev => {
                    self.state.queue_scroll = self.state.queue_scroll.saturating_sub(1);
                    self.state.sem_log.log_human(
                        ts,
                        ids::QUEUE_PREV,
                        "scroll",
                        "Transfer Queue",
                        &format!("offset={}", self.state.queue_scroll),
                    );
                }
                Hit::QueueNext => {
                    let max_s = self.state.queue.len().saturating_sub(QUEUE_ROWS);
                    self.state.queue_scroll = (self.state.queue_scroll + 1).min(max_s);
                    self.state.sem_log.log_human(
                        ts,
                        ids::QUEUE_NEXT,
                        "scroll",
                        "Transfer Queue",
                        &format!("offset={}", self.state.queue_scroll),
                    );
                }
                Hit::CopyManifestJson => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::COPY_MANIFEST_JSON,
                        "click",
                        "Copy Manifest JSON",
                        "",
                    );
                    self.run_platform_op(PlatformOp::CopyManifestJson);
                }
                Hit::QuickPeerChip(idx) => {
                    self.state.select_peer(idx);
                    self.state.sem_log.log_human(
                        ts,
                        ids::QUICK_PEER_BASE + idx as u32,
                        "peer.select",
                        "Quick Peer",
                        &format!("idx={}", idx),
                    );
                }
                Hit::SendProtoToggle => {
                    self.state.send_proto = self.state.send_proto.toggle();
                    let lbl = self.state.send_proto.label();
                    self.state
                        .sem_log
                        .log_human(ts, ids::SEND_PROTO_HTTPS, "toggle", "Send Protocol", lbl);
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Send transport switched to {}", lbl),
                    );
                }
                Hit::SendAnnounce => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::SEND_ANNOUNCE, "click", "Register /v2", "");
                    platform::register_with_active_peer(&mut self.state);
                }

                // ---- LAN Peers ----
                Hit::PeersProbeSelected | Hit::PeerPing => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::PEERS_PROBE_SELECTED, "click", "Probe /info", "");
                    platform::probe_active_peer(&mut self.state);
                }
                Hit::PeersAddNew => {
                    self.state.add_new_peer_draft();
                    self.state
                        .sem_log
                        .log_human(ts, ids::PEERS_ADD_NEW, "click", "Add Peer", "");
                }
                Hit::PeersPrev => {
                    self.state.peer_scroll = self.state.peer_scroll.saturating_sub(1);
                    self.state.sem_log.log_human(
                        ts,
                        ids::PEERS_PREV,
                        "scroll",
                        "LAN Peers List",
                        &format!("offset={}", self.state.peer_scroll),
                    );
                }
                Hit::PeersNext => {
                    let max_s = self.state.peers.len().saturating_sub(PEER_ROWS);
                    self.state.peer_scroll = (self.state.peer_scroll + 1).min(max_s);
                    self.state.sem_log.log_human(
                        ts,
                        ids::PEERS_NEXT,
                        "scroll",
                        "LAN Peers List",
                        &format!("offset={}", self.state.peer_scroll),
                    );
                }
                Hit::PeerRow(idx) => {
                    self.state.select_peer(idx);
                    self.state.sem_log.log_human(
                        ts,
                        ids::PEERS_SCROLL,
                        "peer.select",
                        "LAN Peers List",
                        &format!("idx={}", idx),
                    );
                }
                Hit::PeerProtoToggle => {
                    self.state.edit_peer_proto = self.state.edit_peer_proto.toggle();
                    let lbl = self.state.edit_peer_proto.label();
                    self.state
                        .sem_log
                        .log_human(ts, ids::PEER_PROTO_HTTPS, "toggle", "Peer Protocol", lbl);
                    self.state
                        .set_status(StatusTone::Info, format!("Peer protocol set to {}", lbl));
                }
                Hit::PeerTypeToggle => {
                    self.state.edit_peer_type = self.state.edit_peer_type.next();
                    let lbl = self.state.edit_peer_type.as_str();
                    self.state
                        .sem_log
                        .log_human(ts, ids::PEER_TYPE_CYCLE, "click", "Peer Device Type", lbl);
                    self.state
                        .set_status(StatusTone::Info, format!("Peer device type: {}", lbl));
                }
                Hit::PeerSave => {
                    if self.state.save_edited_peer() {
                        let _ = platform::save_peers_to_disk(&self.state);
                        self.state
                            .sem_log
                            .log_human(ts, ids::PEER_SAVE, "peer.save", "Save Peer", "ok");
                    }
                }
                Hit::PeerRegister => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::PEER_REGISTER, "click", "Register Peer", "");
                    platform::register_with_active_peer(&mut self.state);
                }
                Hit::PeerUseInSend => {
                    let idx = self.state.selected_peer;
                    self.state.select_peer(idx);
                    self.state.tab = Tab::Send;
                    self.state.sem_log.log_human(
                        ts,
                        ids::PEER_USE_IN_SEND,
                        "click",
                        "Use in Send",
                        &format!("idx={}", idx),
                    );
                }
                Hit::PeerDelete => {
                    if self.state.delete_selected_peer() {
                        let _ = platform::save_peers_to_disk(&self.state);
                        self.state
                            .sem_log
                            .log_human(ts, ids::PEER_DELETE, "peer.delete", "Delete Peer", "ok");
                    }
                }

                // ---- Receive / Pull ----
                Hit::ReceiveFetchOffer => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::RECEIVE_FETCH_OFFER,
                        "click",
                        "Fetch Offer",
                        "",
                    );
                    platform::fetch_remote_offer(&mut self.state);
                }
                Hit::ReceiveDownloadAll => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::RECEIVE_DOWNLOAD_ALL,
                        "click",
                        "Download All",
                        "",
                    );
                    platform::pull_all_offers(&mut self.state);
                }
                Hit::ReceiveStageDemo => {
                    self.state.stage_demo_remote_offer();
                    self.state.sem_log.log_human(
                        ts,
                        ids::RECEIVE_STAGE_DEMO,
                        "click",
                        "Stage Demo Offer",
                        "",
                    );
                }
                Hit::ReceivePullOffer(i) => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::OFFER_PULL_BASE + i as u32,
                        "click",
                        "Pull Offer",
                        &format!("idx={}", i),
                    );
                    platform::pull_offer_index(&mut self.state, i);
                }
                Hit::InboxVerifyAll => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::INBOX_VERIFY_ALL, "click", "Verify SHA", "");
                    platform::verify_all_inbox(&mut self.state);
                }
                Hit::InboxRefresh => {
                    platform::refresh_inbox(&mut self.state);
                    self.state.sem_log.log_human(
                        ts,
                        ids::INBOX_REFRESH,
                        "click",
                        "Refresh Inbox",
                        &format!("{} files", self.state.inbox_entries.len()),
                    );
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Inbox refreshed ({} files)", self.state.inbox_entries.len()),
                    );
                }
                Hit::InboxRow(idx) => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::INBOX_SCROLL,
                        "inbox.copy_path",
                        "Inbox Files List",
                        &format!("idx={}", idx),
                    );
                    self.run_platform_op(PlatformOp::CopyInboxPath(idx));
                }

                // ---- Transfer History ----
                Hit::HistoryExport => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::HISTORY_EXPORT, "click", "Export Log", "");
                    platform::export_history_log(&mut self.state);
                }
                Hit::HistoryClear => {
                    self.state.history.clear();
                    self.state.selected_history = 0;
                    self.state.history_scroll = 0;
                    let _ = platform::save_history_to_disk(&self.state);
                    self.state
                        .sem_log
                        .log_human(ts, ids::HISTORY_CLEAR, "click", "Clear Log", "");
                    self.state
                        .set_status(StatusTone::Info, "Cleared transfer audit history");
                }
                Hit::HistoryFilter(f) => {
                    self.state.history_filter = f;
                    self.state.history_scroll = 0;
                    self.state.selected_history = 0;
                    self.state.clamp_scrolls();
                    let count = self.state.filtered_history_indices().len();
                    self.state.sem_log.log_human(
                        ts,
                        ids::HISTORY_FILTER_ALL,
                        "filter",
                        f.label(),
                        &format!("{} records", count),
                    );
                    self.state.set_status(
                        StatusTone::Info,
                        format!("History filter: {} ({} records)", f.label(), count),
                    );
                }
                Hit::HistoryPrev => {
                    self.state.history_scroll =
                        self.state.history_scroll.saturating_sub(HISTORY_ROWS);
                    self.state.sem_log.log_human(
                        ts,
                        ids::HISTORY_PREV,
                        "scroll",
                        "Transfer History List",
                        &format!("offset={}", self.state.history_scroll),
                    );
                }
                Hit::HistoryNext => {
                    let len = self.state.filtered_history_indices().len();
                    let max_s = len.saturating_sub(HISTORY_ROWS);
                    self.state.history_scroll =
                        (self.state.history_scroll + HISTORY_ROWS).min(max_s);
                    self.state.sem_log.log_human(
                        ts,
                        ids::HISTORY_NEXT,
                        "scroll",
                        "Transfer History List",
                        &format!("offset={}", self.state.history_scroll),
                    );
                }
                Hit::HistoryRow(fidx) => {
                    self.state.selected_history = fidx;
                    self.state.sem_log.log_human(
                        ts,
                        ids::HISTORY_SCROLL,
                        "select",
                        "Transfer History List",
                        &format!("row={}", fidx),
                    );
                }
                Hit::HistoryCopySha => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::HISTORY_COPY_SHA,
                        "click",
                        "Copy Record SHA-256",
                        "",
                    );
                    self.run_platform_op(PlatformOp::CopyHistorySha);
                }

                // ---- Settings ----
                Hit::CfgSave => {
                    if self.state.save_settings_from_inputs() {
                        let _ = platform::save_config_to_disk(&self.state);
                        self.state
                            .sem_log
                            .log_human(ts, ids::CFG_SAVE, "cfg.save", "Save Config", "ok");
                    }
                }
                Hit::CfgCheckLan => {
                    self.state
                        .sem_log
                        .log_human(ts, ids::CFG_CHECK_LAN, "click", "Check LAN", "");
                    platform::check_lan_adapter(&mut self.state);
                }
                Hit::CfgProtoToggle => {
                    self.state.cfg_proto = self.state.cfg_proto.toggle();
                    let lbl = self.state.cfg_proto.label();
                    self.state
                        .sem_log
                        .log_human(ts, ids::CFG_PROTO_HTTPS, "toggle", "Default Protocol", lbl);
                    self.state
                        .set_status(StatusTone::Info, format!("Default protocol set to {}", lbl));
                }
                Hit::CfgTypeToggle => {
                    self.state.cfg_type = self.state.cfg_type.next();
                    let lbl = self.state.cfg_type.as_str();
                    self.state
                        .sem_log
                        .log_human(ts, ids::CFG_TYPE_CYCLE, "click", "Device Type", lbl);
                    self.state
                        .set_status(StatusTone::Info, format!("Device type: {}", lbl));
                }
                Hit::CfgRegenFp => {
                    self.state.sem_log.log_human(
                        ts,
                        ids::CFG_REGEN_FP,
                        "click",
                        "Regenerate Fingerprint",
                        "",
                    );
                    self.run_platform_op(PlatformOp::RegenFingerprint);
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if vk == VK_ESCAPE {
                if self.state.focused_input.is_some() {
                    self.state.focused_input = None;
                    self.state.set_status(StatusTone::Info, "Input focus cleared");
                    return true;
                }
                return false;
            }
            if vk == VK_TAB {
                if shift {
                    self.state.cycle_focus_reverse();
                } else {
                    self.state.cycle_focus();
                }
                return true;
            }

            // Ctrl shortcuts work even when a text input is focused
            if ctrl {
                if let Some(b) = vk_to_ascii(vk, mods & !MOD_CTRL) {
                    match b {
                        b's' | b'S' => {
                            match self.state.tab {
                                Tab::Peers => self.handle_hit(Hit::PeerSave),
                                Tab::Settings => self.handle_hit(Hit::CfgSave),
                                Tab::Send => self.handle_hit(Hit::QueueSaveManifest),
                                Tab::History => self.handle_hit(Hit::HistoryExport),
                                Tab::Receive => self.handle_hit(Hit::InboxVerifyAll),
                            }
                            return true;
                        }
                        b'u' | b'U' if self.state.focused_input.is_some() => {
                            let cleared = self.state.clear_focused_input();
                            if cleared {
                                if let Some(field) = self.state.focused_input {
                                    let nid = Self::input_node_id(field);
                                    if field.is_secret() {
                                        self.state.sem_log.log_secret(
                                            now_ms(),
                                            LogActor::Human,
                                            nid,
                                            "pin.clear",
                                            field.label(),
                                        );
                                    } else {
                                        self.state.sem_log.log_human(
                                            now_ms(),
                                            nid,
                                            "input.clear",
                                            field.label(),
                                            "ctrl+u",
                                        );
                                    }
                                }
                            }
                            return cleared;
                        }
                        b'1' => {
                            self.handle_hit(Hit::NavTab(Tab::Send));
                            return true;
                        }
                        b'2' => {
                            self.handle_hit(Hit::NavTab(Tab::Peers));
                            return true;
                        }
                        b'3' => {
                            self.handle_hit(Hit::NavTab(Tab::Receive));
                            return true;
                        }
                        b'4' => {
                            self.handle_hit(Hit::NavTab(Tab::History));
                            return true;
                        }
                        b'5' => {
                            self.handle_hit(Hit::NavTab(Tab::Settings));
                            return true;
                        }
                        _ => {}
                    }
                }
            }

            if let Some(field) = self.state.focused_input {
                let ts = now_ms();
                let nid = Self::input_node_id(field);
                if vk == VK_BACK {
                    let changed = self.state.backspace();
                    if changed {
                        if field.is_secret() {
                            self.state.sem_log.log_secret(
                                ts,
                                LogActor::Human,
                                nid,
                                "pin.edit",
                                field.label(),
                            );
                        } else {
                            self.state
                                .sem_log
                                .log_human(ts, nid, "input.edit", field.label(), "backspace");
                        }
                    }
                    return changed;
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
                if !ctrl {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        if b.is_ascii_graphic() || b == b' ' {
                            let changed = self.state.type_char(b as char);
                            if changed {
                                if field.is_secret() {
                                    self.state.sem_log.log_secret(
                                        ts,
                                        LogActor::Human,
                                        nid,
                                        "pin.edit",
                                        field.label(),
                                    );
                                } else {
                                    self.state.sem_log.log_human(
                                        ts,
                                        nid,
                                        "input.edit",
                                        field.label(),
                                        "type",
                                    );
                                }
                            }
                            return changed;
                        }
                    }
                }
                return false;
            }

            // List / view keyboard navigation when not editing a text box
            match vk {
                VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                    let step = match vk {
                        VK_PRIOR | VK_NEXT => 5usize,
                        _ => 1usize,
                    };
                    let up = matches!(vk, VK_UP | VK_PRIOR);
                    match self.state.tab {
                        Tab::Send => {
                            if self.state.browser_entries.is_empty() {
                                return false;
                            }
                            let max_i = self.state.browser_entries.len() - 1;
                            self.state.selected_browser = if up {
                                self.state.selected_browser.saturating_sub(step)
                            } else {
                                (self.state.selected_browser + step).min(max_i)
                            };
                            self.state.ensure_browser_visible();
                            return true;
                        }
                        Tab::Peers => {
                            if self.state.peers.is_empty() {
                                return false;
                            }
                            let max_i = self.state.peers.len() - 1;
                            let next = if up {
                                self.state.selected_peer.saturating_sub(step)
                            } else {
                                (self.state.selected_peer + step).min(max_i)
                            };
                            self.state.select_peer(next);
                            return true;
                        }
                        Tab::History => {
                            let len = self.state.filtered_history_indices().len();
                            if len == 0 {
                                return false;
                            }
                            let max_i = len - 1;
                            self.state.selected_history = if up {
                                self.state.selected_history.saturating_sub(step)
                            } else {
                                (self.state.selected_history + step).min(max_i)
                            };
                            self.state.ensure_history_visible();
                            return true;
                        }
                        Tab::Receive => {
                            if self.state.inbox_entries.len() <= INBOX_ROWS {
                                return false;
                            }
                            let max_s = self.state.inbox_entries.len().saturating_sub(INBOX_ROWS);
                            self.state.inbox_scroll = if up {
                                self.state.inbox_scroll.saturating_sub(step)
                            } else {
                                (self.state.inbox_scroll + step).min(max_s)
                            };
                            return true;
                        }
                        Tab::Settings => return false,
                    }
                }
                VK_LEFT | VK_RIGHT if self.state.tab == Tab::History => {
                    let next = if vk == VK_LEFT {
                        self.state.history_filter.prev()
                    } else {
                        self.state.history_filter.next()
                    };
                    self.handle_hit(Hit::HistoryFilter(next));
                    return true;
                }
                VK_RETURN | VK_SPACE => {
                    if self.state.tab == Tab::Send
                        && self.state.selected_browser < self.state.browser_entries.len()
                    {
                        self.handle_hit(Hit::BrowserRow(self.state.selected_browser));
                        return true;
                    }
                    if self.state.tab == Tab::Peers && vk == VK_RETURN {
                        self.handle_hit(Hit::PeerUseInSend);
                        return true;
                    }
                }
                VK_BACK if self.state.tab == Tab::Send => {
                    self.handle_hit(Hit::BrowserUp);
                    return true;
                }
                _ => {}
            }

            // Global single-key shortcuts when not editing a text box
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
            let ts = now_ms();
            let up = delta > 0;
            match self.state.tab {
                Tab::Send => {
                    if Layout::browser_card().contains_point(x, y) {
                        if up {
                            self.state.browser_scroll = self.state.browser_scroll.saturating_sub(2);
                        } else {
                            let max_s =
                                self.state.browser_entries.len().saturating_sub(BROWSER_ROWS);
                            self.state.browser_scroll = (self.state.browser_scroll + 2).min(max_s);
                        }
                        self.state.sem_log.log_human(
                            ts,
                            ids::BROWSER_SCROLL,
                            "wheel.scroll",
                            "File Browser",
                            &format!("offset={}", self.state.browser_scroll),
                        );
                        return true;
                    }
                    if Layout::queue_card().contains_point(x, y) {
                        if up {
                            self.state.queue_scroll = self.state.queue_scroll.saturating_sub(1);
                        } else {
                            let max_s = self.state.queue.len().saturating_sub(QUEUE_ROWS);
                            self.state.queue_scroll = (self.state.queue_scroll + 1).min(max_s);
                        }
                        self.state.sem_log.log_human(
                            ts,
                            ids::QUEUE_SCROLL,
                            "wheel.scroll",
                            "Transfer Queue",
                            &format!("offset={}", self.state.queue_scroll),
                        );
                        return true;
                    }
                }
                Tab::Peers => {
                    if Layout::peers_list_card().contains_point(x, y) {
                        if up {
                            self.state.peer_scroll = self.state.peer_scroll.saturating_sub(1);
                        } else {
                            let max_s = self.state.peers.len().saturating_sub(PEER_ROWS);
                            self.state.peer_scroll = (self.state.peer_scroll + 1).min(max_s);
                        }
                        self.state.sem_log.log_human(
                            ts,
                            ids::PEERS_SCROLL,
                            "wheel.scroll",
                            "LAN Peers List",
                            &format!("offset={}", self.state.peer_scroll),
                        );
                        return true;
                    }
                }
                Tab::Receive => {
                    if Layout::inbox_card().contains_point(x, y) {
                        if up {
                            self.state.inbox_scroll = self.state.inbox_scroll.saturating_sub(1);
                        } else {
                            let max_s = self.state.inbox_entries.len().saturating_sub(INBOX_ROWS);
                            self.state.inbox_scroll = (self.state.inbox_scroll + 1).min(max_s);
                        }
                        self.state.sem_log.log_human(
                            ts,
                            ids::INBOX_SCROLL,
                            "wheel.scroll",
                            "Inbox Files List",
                            &format!("offset={}", self.state.inbox_scroll),
                        );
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
                        self.state.sem_log.log_human(
                            ts,
                            ids::HISTORY_SCROLL,
                            "wheel.scroll",
                            "Transfer History List",
                            &format!("offset={}", self.state.history_scroll),
                        );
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
        let _ = runner.state.sem_log.flush_to_os(&mut client, win.wid);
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
                        runner.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let pre_tree = semantic::build_semantic_tree_for_dispatch(
                            &runner.state,
                            act.node_id,
                            arg_str,
                        );
                        let mut pending_op = PlatformOp::None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut runner.state.sem_log,
                            SemanticLogger::new("localdrop"),
                        );
                        let handled = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, op) = semantic::handle_semantic_act_with_op(
                                    &mut runner.state,
                                    nid,
                                    action,
                                );
                                pending_op = op;
                                outcome
                            },
                        );
                        let inner_log =
                            core::mem::replace(&mut runner.state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut runner.state.sem_log, &inner_log);
                        if handled {
                            runner.run_platform_op(pending_op);
                            redraw = true;
                        }
                        let _ = runner.state.sem_log.flush_to_os(&mut client, win.wid);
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
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            runner.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= runner.handle_key(k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                runner.log_exit(&mut client, win.wid, "close_button");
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
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                runner.publish_semantic(&mut client, &win);
                last_win_pos = (win.x, win.y);
            }
            let _ = runner.state.sem_log.flush_to_os(&mut client, win.wid);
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
