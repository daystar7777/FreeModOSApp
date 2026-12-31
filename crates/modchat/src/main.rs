//! ModChat AI — Native FreeModOS `uitk` desktop AI chat client.
//! Supports local llama.cpp servers, OpenAI/Gemini REST endpoints, system prompt presets,
//! persistent multi-turn history under `/home/.appdata/modchat`, and offline demo/inspector mode.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod json;
mod layout;
mod semantic;

#[cfg(target_os = "none")]
mod net;
#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    const STARTUP_SETTLE_NS: u64 = 1_800_000_000;

    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    use crate::engine::{
        build_chat_request_json, AppState, ProviderKind, TransportMode, QUICK_PROMPTS,
    };
    use crate::layout::{
        EndpointField, Hit, InspectorSubTab, Layout, Tab, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::net;
    use crate::semantic::{self, SemanticSideEffect};
    use crate::storage;
    use crate::ui::{self, PointerUi};

    struct ModChatApp {
        state: AppState,
        lay: Layout,
        ptr: PointerUi,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
        semantic_hash: u64,
    }

    impl ModChatApp {
        fn new() -> Self {
            let mut state = AppState::new_with_starters();
            storage::load_all(&mut state);
            state.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "load",
                "/home/.appdata/modchat",
                "hydrated config & history",
            );
            Self {
                state,
                lay: Layout::compute(),
                ptr: PointerUi::default(),
                drag: None,
                font: Font8x16::embedded(),
                semantic_hash: 0,
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.state.sem_log.record(
                now_ms(),
                0,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "modchat",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn persist_config(&mut self, actor: LogActor) {
            let ts = now_ms();
            if storage::save_config(&self.state) {
                self.state
                    .sem_log
                    .log_file(ts, actor, "save_config", "/home/.appdata/modchat/config.txt", "ok");
            } else {
                self.state.sem_log.log_error(
                    ts,
                    semantic::NODE_SAVE_CONFIG,
                    "save_config",
                    "/home/.appdata/modchat/config.txt",
                    "write failed",
                );
            }
        }

        fn persist_history(&mut self, actor: LogActor) {
            let ts = now_ms();
            if storage::save_history(&self.state) {
                self.state.sem_log.log_file(
                    ts,
                    actor,
                    "save_history",
                    "/home/.appdata/modchat/history.txt",
                    &format!("{} chats", self.state.conversations.len()),
                );
            } else {
                self.state.sem_log.log_error(
                    ts,
                    semantic::NODE_SAVE_NOW,
                    "save_history",
                    "/home/.appdata/modchat/history.txt",
                    "write failed",
                );
            }
        }

        fn persist_all_logged(&mut self, actor: LogActor) -> bool {
            let ts = now_ms();
            let ok = storage::save_all(&mut self.state);
            if ok {
                self.state.sem_log.log_file(
                    ts,
                    actor,
                    "save_all",
                    "/home/.appdata/modchat",
                    &format!("{} chats", self.state.conversations.len()),
                );
            } else {
                self.state.sem_log.log_error(
                    ts,
                    semantic::NODE_SAVE_NOW,
                    "save_all",
                    "/home/.appdata/modchat",
                    "write failed",
                );
            }
            ok
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state, &self.lay);
            let _ = tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let mut surf = client.surface_mut(win);
            ui::paint(
                &mut surf,
                &self.font,
                win.active,
                &mut self.state,
                &self.lay,
                self.ptr,
            );
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn execute_live_prompt(
            &mut self,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            actor: LogActor,
        ) {
            self.draw(client, win);
            let json_body = build_chat_request_json(&self.state, self.state.current_conv());
            let profile = self.state.active_profile().clone();
            let prov_name = profile.provider.short_name();
            let res = net::send_chat_request(&profile, &json_body);
            let ts = now_ms();
            if let Some(err) = res.transport_err {
                self.state.sem_log.log_error(
                    ts,
                    semantic::NODE_SEND_BTN,
                    "net.chat",
                    prov_name,
                    &format!("{} ({}ms)", err, res.rtt_ms),
                );
            } else if res.status_code >= 200 && res.status_code < 400 {
                self.state.sem_log.log_net(
                    ts,
                    "chat.post",
                    prov_name,
                    &format!("HTTP {} ({}ms)", res.status_code, res.rtt_ms),
                );
            } else {
                self.state.sem_log.log_error(
                    ts,
                    semantic::NODE_SEND_BTN,
                    "chat.post",
                    prov_name,
                    &format!("HTTP {} ({}ms)", res.status_code, res.rtt_ms),
                );
            }
            self.state.apply_live_reply(
                res.status_code,
                res.rtt_ms,
                &res.body,
                res.transport_err,
            );
            self.persist_history(actor);
        }

        fn apply_semantic_side_effect(
            &mut self,
            effect: SemanticSideEffect,
            client: &mut GuiClient,
            win: &mut ShmWindow,
        ) {
            match effect {
                SemanticSideEffect::None => {}
                SemanticSideEffect::PersistConfig => {
                    self.persist_config(LogActor::Agent);
                }
                SemanticSideEffect::PersistHistory => {
                    self.persist_history(LogActor::Agent);
                }
                SemanticSideEffect::PersistAll => {
                    if !self.persist_all_logged(LogActor::Agent) {
                        self.state.set_status(
                            String::from("Could not write /home/.appdata/modchat (read-only fs?)"),
                            true,
                        );
                    }
                }
                SemanticSideEffect::SendLivePrompt => {
                    self.execute_live_prompt(client, win, LogActor::Agent);
                }
                SemanticSideEffect::RunEndpointProbe => {
                    self.run_endpoint_probe(client, win);
                }
                SemanticSideEffect::CopyLastReply => {
                    if let Some(reply) = self.state.current_conv().last_assistant_reply() {
                        let owned = String::from(reply);
                        self.copy_to_clipboard(&owned, "last assistant reply");
                    }
                }
                SemanticSideEffect::CopyInspector => {
                    let payload = self.state.build_inspector_text();
                    self.copy_to_clipboard(&payload, "inspector wire view");
                }
            }
        }

        fn hit(&self, x: i32, y: i32) -> Option<Hit> {
            let (start, end) = self.state.visible_thread_range();
            self.lay.hit_test(
                x,
                y,
                self.state.tab,
                end - start,
                self.state.active_visible_row(),
            )
        }

        fn send_prompt(&mut self, prompt_raw: &str, client: &mut GuiClient, win: &mut ShmWindow) {
            let Some(prompt) = self.state.push_user_prompt(prompt_raw) else {
                self.state
                    .set_status(String::from("Type a prompt before sending"), false);
                return;
            };
            self.state.tab = Tab::Chat;
            self.state.composer_focused = true;
            self.state.sidebar_focused = false;
            self.state.sem_log.log_human(
                now_ms(),
                semantic::NODE_SEND_BTN,
                "chat.send",
                self.state.active_provider.short_name(),
                &format!("{} chars ({})", prompt.chars().count(), self.state.transport.as_str()),
            );

            match self.state.transport {
                TransportMode::OfflineDemo => {
                    self.state.finish_demo_reply(&prompt);
                    self.persist_history(LogActor::Human);
                }
                TransportMode::LiveHttp => {
                    let prov_name = self.state.active_provider.title();
                    self.state
                        .set_status(format!("Sending request to {prov_name} (5s timeout)..."), false);
                    self.execute_live_prompt(client, win, LogActor::Human);
                }
            }
        }

        fn run_endpoint_probe(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let profile = self.state.active_profile().clone();
            let probe_url = profile.probe_url();
            self.state
                .set_status(format!("Probing {probe_url} (5s timeout)..."), false);
            self.state.last_probe_diag = format!("Testing {probe_url}...");
            self.draw(client, win);

            let res = net::test_endpoint(&profile);
            let ts = now_ms();
            self.state.last_rtt_ms = Some(res.rtt_ms);
            if let Some(err) = res.transport_err {
                self.state.last_http_status = String::from("Probe Err");
                self.state.last_probe_diag = format!("Probe failed ({} ms): {err}", res.rtt_ms);
                self.state
                    .set_status(format!("Endpoint probe failed: {err}"), true);
                self.state
                    .push_trace("PROBE", format!("{probe_url} -> err: {err}"));
                self.state.sem_log.log_error(
                    ts,
                    semantic::NODE_TEST_ENDPOINT,
                    "net.probe",
                    profile.provider.short_name(),
                    &format!("{} ({}ms)", err, res.rtt_ms),
                );
            } else {
                self.state.last_http_status = format!("HTTP {}", res.status_code);
                self.state.last_response_raw = res.body.clone();
                let ok = res.status_code >= 200 && res.status_code < 400;
                self.state.last_probe_diag = format!(
                    "Probe HTTP {} ({} ms, {} bytes)",
                    res.status_code,
                    res.rtt_ms,
                    res.body.len()
                );
                self.state.set_status(
                    format!(
                        "Probe {} -> HTTP {} ({} ms)",
                        profile.provider.short_name(),
                        res.status_code,
                        res.rtt_ms
                    ),
                    !ok,
                );
                self.state.push_trace(
                    "PROBE",
                    format!("{probe_url} -> HTTP {} ({} ms)", res.status_code, res.rtt_ms),
                );
                if ok {
                    self.state.sem_log.log_net(
                        ts,
                        "probe",
                        profile.provider.short_name(),
                        &format!("HTTP {} ({}ms)", res.status_code, res.rtt_ms),
                    );
                } else {
                    self.state.sem_log.log_error(
                        ts,
                        semantic::NODE_TEST_ENDPOINT,
                        "probe",
                        profile.provider.short_name(),
                        &format!("HTTP {} ({}ms)", res.status_code, res.rtt_ms),
                    );
                }
            }
        }

        fn copy_to_clipboard(&mut self, text: &str, label: &str) {
            if text.is_empty() {
                self.state
                    .set_status(format!("Nothing to copy ({label})"), false);
                return;
            }
            if clipboard::fs_set_text(text).is_ok() {
                self.state
                    .set_status(format!("Copied {label} to clipboard ({} chars)", text.chars().count()), false);
                self.state.push_trace("CLIP", format!("Copied {label}"));
            } else {
                self.state
                    .set_status(String::from("Clipboard unavailable"), true);
                self.state.sem_log.log_error(
                    now_ms(),
                    0,
                    "clipboard.copy",
                    label,
                    "clipboard unavailable",
                );
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient, win: &mut ShmWindow) {
            let ts = now_ms();
            match hit {
                Hit::Tab(tab) => {
                    self.state.switch_tab(tab);
                    let (nid, name) = match tab {
                        Tab::Chat => (semantic::NODE_TAB_CHAT, "Chat Tab"),
                        Tab::Endpoints => (semantic::NODE_TAB_ENDPOINTS, "Endpoints Tab"),
                        Tab::Inspector => (semantic::NODE_TAB_INSPECTOR, "Inspector Tab"),
                    };
                    self.state.sem_log.log_human(ts, nid, "select", name, "click");
                }
                Hit::QuickProviderCycle => {
                    let next = self.state.active_provider.next();
                    self.state.set_provider(next);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_PROVIDER_CYCLE,
                        "provider",
                        next.short_name(),
                        "click",
                    );
                    self.persist_config(LogActor::Human);
                }
                Hit::TransportToggle => {
                    self.state.toggle_transport();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_TRANSPORT_TOGGLE,
                        "toggle",
                        "Live HTTP Mode",
                        self.state.transport.as_str(),
                    );
                    self.persist_config(LogActor::Human);
                }
                Hit::NewChat => {
                    self.state.new_conversation();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_NEW_CHAT,
                        "chat.new",
                        "New Chat",
                        "click",
                    );
                    self.persist_history(LogActor::Human);
                }
                Hit::ThreadPrevPage => {
                    self.state.page_threads(false);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_THREAD_PREV,
                        "scroll",
                        "Conversation List",
                        "prev",
                    );
                }
                Hit::ThreadNextPage => {
                    self.state.page_threads(true);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_THREAD_NEXT,
                        "scroll",
                        "Conversation List",
                        "next",
                    );
                }
                Hit::ThreadRow(vis_i) => {
                    let (start, _) = self.state.visible_thread_range();
                    self.state.select_conversation(start + vis_i);
                    self.state.tab = Tab::Chat;
                    self.state.composer_focused = true;
                    self.state.sidebar_focused = false;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_THREAD_ROW_BASE + vis_i as u32,
                        "select",
                        "Conversation",
                        &format!("idx={}", start + vis_i),
                    );
                }
                Hit::ThreadDelete(vis_i) => {
                    let (start, _) = self.state.visible_thread_range();
                    self.state.delete_conversation(start + vis_i);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_THREAD_DELETE_ACTIVE,
                        "chat.delete",
                        "Active Chat",
                        "click",
                    );
                    self.persist_history(LogActor::Human);
                }
                Hit::Preset(idx) => {
                    self.state.apply_preset(idx);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_PRESET_BASE + idx as u32,
                        "preset",
                        "System Preset",
                        &format!("idx={idx}"),
                    );
                    self.persist_history(LogActor::Human);
                }
                Hit::CopyLast => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_COPY_LAST,
                        "copy",
                        "Last Reply",
                        "click",
                    );
                    if let Some(reply) = self.state.current_conv().last_assistant_reply() {
                        let owned = String::from(reply);
                        self.copy_to_clipboard(&owned, "last assistant reply");
                    } else {
                        self.state
                            .set_status(String::from("No assistant reply in current thread"), false);
                    }
                }
                Hit::ClearChat => {
                    self.state.clear_current_messages();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CLEAR_CHAT,
                        "chat.clear",
                        "Active Chat",
                        "click",
                    );
                    self.persist_history(LogActor::Human);
                }
                Hit::SaveNow | Hit::SaveConfig => {
                    let nid = if matches!(hit, Hit::SaveNow) {
                        semantic::NODE_SAVE_NOW
                    } else {
                        semantic::NODE_SAVE_CONFIG
                    };
                    self.state.sem_log.log_human(ts, nid, "save", "Save", "click");
                    if self.persist_all_logged(LogActor::Human) {
                        self.state.set_status(
                            String::from("Saved config & conversations to /home/.appdata/modchat"),
                            false,
                        );
                    } else {
                        self.state.set_status(
                            String::from("Could not write /home/.appdata/modchat (read-only fs?)"),
                            true,
                        );
                    }
                }
                Hit::ChatScrollUp => {
                    self.state.chat_stick_bottom = false;
                    self.state.chat_scroll_px = (self.state.chat_scroll_px - 64).max(0);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CHAT_SCROLL_UP,
                        "scroll",
                        "Conversation Feed",
                        "up",
                    );
                }
                Hit::ChatScrollDown => {
                    self.state.chat_scroll_px =
                        (self.state.chat_scroll_px + 64).min(self.state.chat_scroll_max);
                    if self.state.chat_scroll_px >= self.state.chat_scroll_max {
                        self.state.chat_stick_bottom = true;
                    }
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CHAT_SCROLL_DOWN,
                        "scroll",
                        "Conversation Feed",
                        "down",
                    );
                }
                Hit::ChatFeed => {
                    self.state.composer_focused = true;
                    self.state.sidebar_focused = false;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CHAT_FEED_DOC,
                        "focus",
                        "Conversation Feed",
                        "click",
                    );
                }
                Hit::QuickChip(idx) => {
                    if let Some((label, prompt)) = QUICK_PROMPTS.get(idx) {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_QUICK_CHIP_BASE + idx as u32,
                            "chat.quick",
                            label,
                            "click",
                        );
                        self.send_prompt(prompt, client, win);
                    }
                }
                Hit::Composer => {
                    self.state.composer_focused = true;
                    self.state.sidebar_focused = false;
                    self.state.composer_cursor = self.state.composer.chars().count();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_COMPOSER,
                        "focus",
                        "Message Composer",
                        "click",
                    );
                }
                Hit::SendBtn => {
                    let text = core::mem::take(&mut self.state.composer);
                    self.state.composer_cursor = 0;
                    if text.trim().is_empty() {
                        // Convenient fallback: if user clicks Send with empty box, tell them clearly
                        self.state.set_status(
                            String::from("Type a message or click a quick-prompt chip below the feed"),
                            false,
                        );
                    } else {
                        self.send_prompt(&text, client, win);
                    }
                }
                Hit::ProviderCard(idx) => {
                    let prov = ProviderKind::from_index(idx);
                    self.state.set_provider(prov);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_PROVIDER_CARD_BASE + idx as u32,
                        "provider",
                        prov.short_name(),
                        "click",
                    );
                    self.persist_config(LogActor::Human);
                }
                Hit::ModeOffline => {
                    self.state.transport = TransportMode::OfflineDemo;
                    self.state
                        .set_status(String::from("Switched to Offline Demo mode"), false);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_MODE_OFFLINE,
                        "transport",
                        "Offline Demo",
                        "click",
                    );
                    self.persist_config(LogActor::Human);
                }
                Hit::ModeLive => {
                    self.state.transport = TransportMode::LiveHttp;
                    self.state.set_status(
                        String::from("Switched to Live HTTP/HTTPS mode (5s timeout)"),
                        false,
                    );
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_MODE_LIVE,
                        "transport",
                        "Live HTTP",
                        "click",
                    );
                    self.persist_config(LogActor::Human);
                }
                Hit::InsecureTlsToggle => {
                    let cur = self.state.active_profile().insecure_tls;
                    self.state.active_profile_mut().insecure_tls = !cur;
                    self.state.set_status(
                        format!(
                            "Insecure TLS verify bypass: {}",
                            if !cur { "ON" } else { "OFF" }
                        ),
                        false,
                    );
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INSECURE_TLS,
                        "toggle",
                        "Insecure TLS Bypass",
                        if !cur { "on" } else { "off" },
                    );
                }
                Hit::EndpointInput(field) => {
                    self.state.focus_endpoint_field(field);
                    match field {
                        EndpointField::ApiKey => {
                            self.state.sem_log.log_secret(
                                ts,
                                LogActor::Human,
                                semantic::NODE_EP_API_KEY,
                                "focus",
                                "API Key",
                            );
                        }
                        EndpointField::Url => self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_EP_URL,
                            "focus",
                            "Endpoint URL",
                            "click",
                        ),
                        EndpointField::Model => self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_EP_MODEL,
                            "focus",
                            "Model ID",
                            "click",
                        ),
                        EndpointField::SystemPrompt => self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_EP_SYSTEM,
                            "focus",
                            "System Prompt",
                            "click",
                        ),
                    }
                }
                Hit::ToggleShowKey => {
                    self.state.show_api_key = !self.state.show_api_key;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_TOGGLE_SHOW_KEY,
                        "toggle",
                        "Show API Key",
                        if self.state.show_api_key { "shown" } else { "masked" },
                    );
                }
                Hit::TempDec => {
                    self.state.step_temperature(-1);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_TEMP_DEC,
                        "adjust",
                        "Temperature",
                        &format!("{}.{}", self.state.temp_tenths / 10, self.state.temp_tenths % 10),
                    );
                }
                Hit::TempInc => {
                    self.state.step_temperature(1);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_TEMP_INC,
                        "adjust",
                        "Temperature",
                        &format!("{}.{}", self.state.temp_tenths / 10, self.state.temp_tenths % 10),
                    );
                }
                Hit::MaxTokDec => {
                    self.state.step_max_tokens(false);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_MAX_TOK_DEC,
                        "adjust",
                        "Max Tokens",
                        &format!("{}", self.state.max_tokens),
                    );
                }
                Hit::MaxTokInc => {
                    self.state.step_max_tokens(true);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_MAX_TOK_INC,
                        "adjust",
                        "Max Tokens",
                        &format!("{}", self.state.max_tokens),
                    );
                }
                Hit::TestEndpoint => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_TEST_ENDPOINT,
                        "endpoint.test",
                        self.state.active_provider.short_name(),
                        "click",
                    );
                    self.run_endpoint_probe(client, win);
                }
                Hit::ResetProvider => {
                    self.state.reset_active_provider();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_RESET_PROVIDER,
                        "endpoint.reset",
                        self.state.active_provider.short_name(),
                        "click",
                    );
                    self.persist_config(LogActor::Human);
                }
                Hit::JumpInspector => {
                    self.state.switch_tab(Tab::Inspector);
                    self.state.inspector_scroll_lines = 0;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_JUMP_INSPECTOR,
                        "select",
                        "Inspector Tab",
                        "click",
                    );
                }
                Hit::InspectorSub(sub) => {
                    self.state.select_inspector_sub(sub);
                    let (nid, name) = match sub {
                        InspectorSubTab::Request => (semantic::NODE_INSP_SUB_REQUEST, "Request JSON"),
                        InspectorSubTab::Response => (semantic::NODE_INSP_SUB_RESPONSE, "Last Response"),
                        InspectorSubTab::Trace => (semantic::NODE_INSP_SUB_TRACE, "HTTP Trace"),
                    };
                    self.state.sem_log.log_human(ts, nid, "select", name, "click");
                }
                Hit::CopyInspector => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_COPY_INSPECTOR,
                        "copy",
                        "Inspector Output",
                        "click",
                    );
                    let payload = self.state.build_inspector_text();
                    self.copy_to_clipboard(&payload, "inspector wire view");
                }
                Hit::InspectorScrollUp => {
                    self.state.inspector_scroll_lines =
                        self.state.inspector_scroll_lines.saturating_sub(4);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INSP_SCROLL_UP,
                        "scroll",
                        "Inspector Wire View",
                        "up",
                    );
                }
                Hit::InspectorScrollDown => {
                    self.state.inspector_scroll_lines =
                        self.state.inspector_scroll_lines.saturating_add(4);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INSP_SCROLL_DOWN,
                        "scroll",
                        "Inspector Wire View",
                        "down",
                    );
                }
                Hit::InspectorBody => {}
            }
        }

        fn handle_key(
            &mut self,
            vk: u16,
            mods: u32,
            input: u32,
            client: &mut GuiClient,
            win: &mut ShmWindow,
        ) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let alt = (mods & MOD_ALT) != 0;

            if alt {
                match vk {
                    VK_UP => return self.state.step_conversation(-1),
                    VK_DOWN => return self.state.step_conversation(1),
                    _ => {}
                }
            }

            if ctrl {
                let ts = now_ms();
                match vk {
                    0x31 => {
                        self.state.switch_tab(Tab::Chat);
                        self.state.sem_log.log_human(ts, semantic::NODE_TAB_CHAT, "shortcut", "ctrl+1", "chat");
                        return true;
                    }
                    0x32 => {
                        self.state.switch_tab(Tab::Endpoints);
                        self.state.sem_log.log_human(ts, semantic::NODE_TAB_ENDPOINTS, "shortcut", "ctrl+2", "endpoints");
                        return true;
                    }
                    0x33 => {
                        self.state.switch_tab(Tab::Inspector);
                        self.state.sem_log.log_human(ts, semantic::NODE_TAB_INSPECTOR, "shortcut", "ctrl+3", "inspector");
                        return true;
                    }
                    VK_TAB => {
                        let next = match (self.state.tab, shift) {
                            (Tab::Chat, false) => Tab::Endpoints,
                            (Tab::Endpoints, false) => Tab::Inspector,
                            (Tab::Inspector, false) => Tab::Chat,
                            (Tab::Chat, true) => Tab::Inspector,
                            (Tab::Endpoints, true) => Tab::Chat,
                            (Tab::Inspector, true) => Tab::Endpoints,
                        };
                        self.state.switch_tab(next);
                        self.state.sem_log.log_human(ts, semantic::NID_APP_CTL, "shortcut", "ctrl+tab", "switch tab");
                        return true;
                    }
                    0x46 => {
                        // Ctrl+F: Toggle focus to Conversation List for quick keyboard navigation
                        self.state.tab = Tab::Chat;
                        self.state.sidebar_focused = !self.state.sidebar_focused;
                        self.state.composer_focused = !self.state.sidebar_focused;
                        self.state.set_status(
                            String::from(if self.state.sidebar_focused {
                                "Chat list focused — Up/Down to switch, Enter to chat, Esc to cancel"
                            } else {
                                "Message composer focused"
                            }),
                            false,
                        );
                        self.state.sem_log.log_human(ts, semantic::NODE_THREAD_SCROLL, "shortcut", "ctrl+f", "toggle focus");
                        return true;
                    }
                    0x4E => {
                        // Ctrl+N: New chat
                        self.state.new_conversation();
                        self.state.sem_log.log_human(ts, semantic::NODE_NEW_CHAT, "shortcut", "ctrl+n", "chat.new");
                        self.persist_history(LogActor::Human);
                        return true;
                    }
                    0x50 => {
                        // Ctrl+P: Cycle AI provider
                        let next = self.state.active_provider.next();
                        self.state.set_provider(next);
                        self.state.sem_log.log_human(ts, semantic::NODE_PROVIDER_CYCLE, "shortcut", "ctrl+p", next.short_name());
                        self.persist_config(LogActor::Human);
                        return true;
                    }
                    0x4D => {
                        // Ctrl+M: Toggle Demo / Live HTTP transport mode
                        self.state.toggle_transport();
                        self.state.sem_log.log_human(ts, semantic::NODE_TRANSPORT_TOGGLE, "shortcut", "ctrl+m", self.state.transport.as_str());
                        self.persist_config(LogActor::Human);
                        return true;
                    }
                    0x53 => {
                        // Ctrl+S: Save all
                        self.state.sem_log.log_human(ts, semantic::NODE_SAVE_NOW, "shortcut", "ctrl+s", "save");
                        let ok = self.persist_all_logged(LogActor::Human);
                        self.state.set_status(
                            if ok {
                                String::from("Saved to /home/.appdata/modchat")
                            } else {
                                String::from("Save failed")
                            },
                            !ok,
                        );
                        return true;
                    }
                    0x43 => {
                        // Ctrl+C: Copy active reply or inspector view
                        self.state.sem_log.log_human(ts, semantic::NODE_COPY_LAST, "shortcut", "ctrl+c", "copy");
                        if self.state.tab == Tab::Inspector {
                            let txt = self.state.build_inspector_text();
                            self.copy_to_clipboard(&txt, "inspector payload");
                        } else if let Some(rep) = self.state.current_conv().last_assistant_reply() {
                            let owned = String::from(rep);
                            self.copy_to_clipboard(&owned, "last assistant reply");
                        }
                        return true;
                    }
                    0x56 => {
                        // Ctrl+V: Paste clipboard into focused field
                        if let Some(clip) = clipboard::fs_get_text() {
                            if self.state.tab == Tab::Chat {
                                self.state.composer_focused = true;
                                self.state.sidebar_focused = false;
                            }
                            let changed = self.state.paste_text_active(&clip);
                            if changed {
                                if self.state.tab == Tab::Endpoints
                                    && self.state.active_ep_field == Some(EndpointField::ApiKey)
                                {
                                    self.state.sem_log.log_secret(
                                        ts,
                                        LogActor::Human,
                                        semantic::NODE_EP_API_KEY,
                                        "paste",
                                        "API Key",
                                    );
                                } else {
                                    self.state.sem_log.log_human(
                                        ts,
                                        semantic::NODE_COMPOSER,
                                        "paste",
                                        "input",
                                        &format!("{} chars", clip.chars().count()),
                                    );
                                }
                            }
                            return changed;
                        }
                        return false;
                    }
                    0x4C => {
                        // Ctrl+L: Focus/clear composer
                        self.state.tab = Tab::Chat;
                        self.state.sidebar_focused = false;
                        if self.state.composer_focused && !self.state.composer.is_empty() {
                            self.state.composer.clear();
                            self.state.composer_cursor = 0;
                            self.state
                                .set_status(String::from("Cleared message composer"), false);
                        }
                        self.state.composer_focused = true;
                        self.state.sem_log.log_human(ts, semantic::NODE_COMPOSER, "shortcut", "ctrl+l", "focus/clear");
                        return true;
                    }
                    _ => return false,
                }
            }

            match vk {
                VK_TAB => {
                    match self.state.tab {
                        Tab::Chat => {
                            self.state.sidebar_focused = !self.state.sidebar_focused;
                            self.state.composer_focused = !self.state.sidebar_focused;
                            self.state.set_status(
                                String::from(if self.state.sidebar_focused {
                                    "Focused Chats list (Up/Down to select, Enter/Tab for composer)"
                                } else {
                                    "Focused Message Composer"
                                }),
                                false,
                            );
                        }
                        Tab::Endpoints => {
                            let next = match (self.state.active_ep_field, shift) {
                                (None, false) => EndpointField::Url,
                                (Some(EndpointField::Url), false) => EndpointField::Model,
                                (Some(EndpointField::Model), false) => EndpointField::ApiKey,
                                (Some(EndpointField::ApiKey), false) => EndpointField::SystemPrompt,
                                (Some(EndpointField::SystemPrompt), false) => EndpointField::Url,
                                (None, true) => EndpointField::SystemPrompt,
                                (Some(EndpointField::Url), true) => EndpointField::SystemPrompt,
                                (Some(EndpointField::Model), true) => EndpointField::Url,
                                (Some(EndpointField::ApiKey), true) => EndpointField::Model,
                                (Some(EndpointField::SystemPrompt), true) => EndpointField::ApiKey,
                            };
                            self.state.focus_endpoint_field(next);
                        }
                        Tab::Inspector => {
                            let next = match (self.state.inspector_sub, shift) {
                                (InspectorSubTab::Request, false) => InspectorSubTab::Response,
                                (InspectorSubTab::Response, false) => InspectorSubTab::Trace,
                                (InspectorSubTab::Trace, false) => InspectorSubTab::Request,
                                (InspectorSubTab::Request, true) => InspectorSubTab::Trace,
                                (InspectorSubTab::Response, true) => InspectorSubTab::Request,
                                (InspectorSubTab::Trace, true) => InspectorSubTab::Response,
                            };
                            self.state.select_inspector_sub(next);
                        }
                    }
                    return true;
                }
                VK_ESCAPE => {
                    if self.state.sidebar_focused {
                        self.state.sidebar_focused = false;
                        self.state.composer_focused = true;
                        self.state
                            .set_status(String::from("Focused Message Composer"), false);
                    } else if self.state.active_ep_field.is_some() {
                        self.state.active_ep_field = None;
                        self.state
                            .set_status(String::from("Exited endpoint field edit"), false);
                    } else if self.state.tab != Tab::Chat {
                        self.state.switch_tab(Tab::Chat);
                    } else if !self.state.composer.is_empty() {
                        self.state.composer.clear();
                        self.state.composer_cursor = 0;
                        self.state
                            .set_status(String::from("Cleared message composer draft"), false);
                    }
                    return true;
                }
                VK_RETURN => {
                    if self.state.tab == Tab::Chat && self.state.sidebar_focused {
                        self.state.sidebar_focused = false;
                        self.state.composer_focused = true;
                        self.state
                            .set_status(String::from("Focused Message Composer"), false);
                        return true;
                    }
                    if self.state.tab == Tab::Chat && !self.state.composer.trim().is_empty() {
                        let text = core::mem::take(&mut self.state.composer);
                        self.state.composer_cursor = 0;
                        self.send_prompt(&text, client, win);
                        return true;
                    }
                    if self.state.tab == Tab::Endpoints && self.state.active_ep_field.is_some() {
                        let was_secret = self.state.active_ep_field == Some(EndpointField::ApiKey);
                        self.state.active_ep_field = None;
                        self.persist_all_logged(LogActor::Human);
                        if was_secret {
                            self.state.sem_log.log_secret(
                                now_ms(),
                                LogActor::Human,
                                semantic::NODE_EP_API_KEY,
                                "commit",
                                "API Key",
                            );
                        }
                        self.state
                            .set_status(String::from("Endpoint field updated & saved"), false);
                        return true;
                    }
                    return false;
                }
                VK_BACK => {
                    let changed = self.state.backspace_active();
                    if changed {
                        let ts = now_ms();
                        if self.state.tab == Tab::Endpoints
                            && self.state.active_ep_field == Some(EndpointField::ApiKey)
                        {
                            self.state.sem_log.log_secret(
                                ts,
                                LogActor::Human,
                                semantic::NODE_EP_API_KEY,
                                "edit",
                                "API Key",
                            );
                        } else {
                            self.state
                                .sem_log
                                .log_human(ts, semantic::NODE_COMPOSER, "edit", "input", "backspace");
                        }
                    }
                    return changed;
                }
                VK_DELETE => {
                    if self.state.tab == Tab::Chat && self.state.sidebar_focused {
                        let idx = self.state.active_conv;
                        self.state.delete_conversation(idx);
                        self.state.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_THREAD_DELETE_ACTIVE,
                            "chat.delete",
                            "Active Chat",
                            "key",
                        );
                        self.persist_history(LogActor::Human);
                        return true;
                    }
                    return self.state.delete_active();
                }
                VK_LEFT => return self.state.move_cursor_active(-1),
                VK_RIGHT => return self.state.move_cursor_active(1),
                VK_HOME => return self.state.cursor_home_end(false),
                VK_END => return self.state.cursor_home_end(true),
                VK_UP | VK_PRIOR => {
                    if self.state.tab == Tab::Chat && self.state.sidebar_focused {
                        return self.state.step_conversation(-1);
                    }
                    let delta = if vk == VK_PRIOR { 160 } else { 42 };
                    if self.state.tab == Tab::Chat {
                        self.state.chat_stick_bottom = false;
                        self.state.chat_scroll_px = (self.state.chat_scroll_px - delta).max(0);
                        return true;
                    } else if self.state.tab == Tab::Inspector {
                        let lines = if vk == VK_PRIOR { 12 } else { 3 };
                        self.state.inspector_scroll_lines =
                            self.state.inspector_scroll_lines.saturating_sub(lines);
                        return true;
                    }
                    return false;
                }
                VK_DOWN | VK_NEXT => {
                    if self.state.tab == Tab::Chat && self.state.sidebar_focused {
                        return self.state.step_conversation(1);
                    }
                    let delta = if vk == VK_NEXT { 160 } else { 42 };
                    if self.state.tab == Tab::Chat {
                        self.state.chat_scroll_px =
                            (self.state.chat_scroll_px + delta).min(self.state.chat_scroll_max);
                        if self.state.chat_scroll_px >= self.state.chat_scroll_max {
                            self.state.chat_stick_bottom = true;
                        }
                        return true;
                    } else if self.state.tab == Tab::Inspector {
                        let lines = if vk == VK_NEXT { 12 } else { 3 };
                        self.state.inspector_scroll_lines =
                            self.state.inspector_scroll_lines.saturating_add(lines);
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            let ch = key_char(vk, mods, input).or_else(|| {
                vk_to_ascii(vk, mods)
                    .filter(|&b| (0x20..=0x7E).contains(&b))
                    .map(|b| b as char)
            });
            if let Some(c) = ch {
                if self.state.tab == Tab::Chat {
                    self.state.sidebar_focused = false;
                    self.state.composer_focused = true;
                }
                let changed = self.state.insert_char_active(c);
                if changed {
                    let ts = now_ms();
                    if self.state.tab == Tab::Endpoints
                        && self.state.active_ep_field == Some(EndpointField::ApiKey)
                    {
                        self.state.sem_log.log_secret(
                            ts,
                            LogActor::Human,
                            semantic::NODE_EP_API_KEY,
                            "type",
                            "API Key",
                        );
                    } else {
                        self.state
                            .sem_log
                            .log_human(ts, semantic::NODE_COMPOSER, "type", "input", "char");
                    }
                }
                return changed;
            }
            false
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        // Hydrate application state and allow the launching shell frame to settle
        // cleanly before presenting the native window surface.
        let mut app = ModChatApp::new();
        let t0 = syscall::clock_ns();
        for _ in 0..200 {
            if syscall::clock_ns().saturating_sub(t0) >= STARTUP_SETTLE_NS {
                break;
            }
            let _ = syscall::sleep_ticks(4);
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
            "ModChat AI",
        ) else {
            return 2;
        };

        app.draw(&mut client, &mut win);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            let prev_pos = (win.x, win.y);
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        let _ = app.persist_all_logged(LogActor::Human);
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.ptr = PointerUi::default();
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let pre_tree = semantic::build_semantic_tree_for_dispatch(
                            &app.state,
                            &app.lay,
                            act.node_id,
                            arg_str,
                        );
                        let mut side_effect = SemanticSideEffect::None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("modchat"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, fx) = semantic::handle_semantic_act_with_effect(
                                    &mut app.state,
                                    nid,
                                    action,
                                );
                                side_effect = fx;
                                outcome
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut app.state.sem_log, &inner_logs, act_id);
                        if handled {
                            app.apply_semantic_side_effect(side_effect, &mut client, &mut win);
                            redraw = true;
                        }
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = app.persist_all_logged(LogActor::Human);
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input, &mut client, &mut win);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = app.persist_all_logged(LogActor::Human);
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let h = app.hit(p.x, p.y);
                            app.ptr.hover = h;
                            app.ptr.pressed = h;
                            if let Some(Hit::Composer) = h {
                                app.state.composer_focused = true;
                                app.state.sidebar_focused = false;
                                app.state.composer_cursor = app.state.composer.chars().count();
                            } else if let Some(Hit::EndpointInput(field)) = h {
                                app.state.focus_endpoint_field(field);
                            } else if h.is_none() && win.is_in_titlebar(p.x, p.y) {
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
                                let hover = app.hit(p.x, p.y);
                                if hover != app.ptr.hover {
                                    app.ptr.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.ptr.pressed.take() {
                                let now_hit = app.hit(p.x, p.y);
                                app.ptr.hover = now_hit;
                                if now_hit == Some(target) {
                                    app.handle_click(target, &mut client, &mut win);
                                }
                                redraw = true;
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel != 0 {
                                let ts = now_ms();
                                if app.state.tab == Tab::Chat {
                                    if p.wheel > 0 {
                                        app.state.chat_stick_bottom = false;
                                        app.state.chat_scroll_px =
                                            (app.state.chat_scroll_px - 48).max(0);
                                    } else {
                                        app.state.chat_scroll_px = (app.state.chat_scroll_px + 48)
                                            .min(app.state.chat_scroll_max);
                                        if app.state.chat_scroll_px >= app.state.chat_scroll_max {
                                            app.state.chat_stick_bottom = true;
                                        }
                                    }
                                    app.state.sem_log.log_human(
                                        ts,
                                        semantic::NODE_CHAT_FEED_DOC,
                                        "scroll",
                                        "Conversation Feed",
                                        &format!("px={}", app.state.chat_scroll_px),
                                    );
                                    redraw = true;
                                } else if app.state.tab == Tab::Inspector {
                                    if p.wheel > 0 {
                                        app.state.inspector_scroll_lines =
                                            app.state.inspector_scroll_lines.saturating_sub(3);
                                    } else {
                                        app.state.inspector_scroll_lines =
                                            app.state.inspector_scroll_lines.saturating_add(3);
                                    }
                                    app.state.sem_log.log_human(
                                        ts,
                                        semantic::NODE_INSP_BODY_DOC,
                                        "scroll",
                                        "Inspector Wire View",
                                        &format!("line={}", app.state.inspector_scroll_lines),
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
            if redraw {
                app.draw(&mut client, &mut win);
            } else if (win.x, win.y) != prev_pos {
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
        let st = engine::AppState::new_with_starters();
        let lay = layout::Layout::compute();
        println!("{}", semantic::schema_json(&st, &lay));
    }
}
