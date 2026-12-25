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
            Self {
                state,
                lay: Layout::compute(),
                ptr: PointerUi::default(),
                drag: None,
                font: Font8x16::embedded(),
                semantic_hash: 0,
            }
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

        fn execute_live_prompt(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            self.draw(client, win);
            let json_body = build_chat_request_json(&self.state, self.state.current_conv());
            let profile = self.state.active_profile().clone();
            let res = net::send_chat_request(&profile, &json_body);
            self.state.apply_live_reply(
                res.status_code,
                res.rtt_ms,
                &res.body,
                res.transport_err,
            );
            let _ = storage::save_history(&self.state);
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
                    let _ = storage::save_config(&self.state);
                }
                SemanticSideEffect::PersistHistory => {
                    let _ = storage::save_history(&self.state);
                }
                SemanticSideEffect::PersistAll => {
                    if !storage::save_all(&mut self.state) {
                        self.state.set_status(
                            String::from("Could not write /home/.appdata/modchat (read-only fs?)"),
                            true,
                        );
                    }
                }
                SemanticSideEffect::SendLivePrompt => {
                    self.execute_live_prompt(client, win);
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

            match self.state.transport {
                TransportMode::OfflineDemo => {
                    self.state.finish_demo_reply(&prompt);
                    let _ = storage::save_history(&self.state);
                }
                TransportMode::LiveHttp => {
                    let prov_name = self.state.active_provider.title();
                    self.state
                        .set_status(format!("Sending request to {prov_name} (5s timeout)..."), false);
                    self.execute_live_prompt(client, win);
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
            self.state.last_rtt_ms = Some(res.rtt_ms);
            if let Some(err) = res.transport_err {
                self.state.last_http_status = String::from("Probe Err");
                self.state.last_probe_diag = format!("Probe failed ({} ms): {err}", res.rtt_ms);
                self.state
                    .set_status(format!("Endpoint probe failed: {err}"), true);
                self.state
                    .push_trace("PROBE", format!("{probe_url} -> err: {err}"));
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
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient, win: &mut ShmWindow) {
            match hit {
                Hit::Tab(tab) => {
                    self.state.switch_tab(tab);
                }
                Hit::QuickProviderCycle => {
                    let next = self.state.active_provider.next();
                    self.state.set_provider(next);
                    let _ = storage::save_config(&self.state);
                }
                Hit::TransportToggle => {
                    self.state.toggle_transport();
                    let _ = storage::save_config(&self.state);
                }
                Hit::NewChat => {
                    self.state.new_conversation();
                    let _ = storage::save_history(&self.state);
                }
                Hit::ThreadPrevPage => self.state.page_threads(false),
                Hit::ThreadNextPage => self.state.page_threads(true),
                Hit::ThreadRow(vis_i) => {
                    let (start, _) = self.state.visible_thread_range();
                    self.state.select_conversation(start + vis_i);
                    self.state.tab = Tab::Chat;
                    self.state.composer_focused = true;
                    self.state.sidebar_focused = false;
                }
                Hit::ThreadDelete(vis_i) => {
                    let (start, _) = self.state.visible_thread_range();
                    self.state.delete_conversation(start + vis_i);
                    let _ = storage::save_history(&self.state);
                }
                Hit::Preset(idx) => {
                    self.state.apply_preset(idx);
                    let _ = storage::save_history(&self.state);
                }
                Hit::CopyLast => {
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
                    let _ = storage::save_history(&self.state);
                }
                Hit::SaveNow | Hit::SaveConfig => {
                    if storage::save_all(&mut self.state) {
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
                }
                Hit::ChatScrollDown => {
                    self.state.chat_scroll_px =
                        (self.state.chat_scroll_px + 64).min(self.state.chat_scroll_max);
                    if self.state.chat_scroll_px >= self.state.chat_scroll_max {
                        self.state.chat_stick_bottom = true;
                    }
                }
                Hit::ChatFeed => {
                    self.state.composer_focused = true;
                    self.state.sidebar_focused = false;
                }
                Hit::QuickChip(idx) => {
                    if let Some((_, prompt)) = QUICK_PROMPTS.get(idx) {
                        self.send_prompt(prompt, client, win);
                    }
                }
                Hit::Composer => {
                    self.state.composer_focused = true;
                    self.state.sidebar_focused = false;
                    self.state.composer_cursor = self.state.composer.chars().count();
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
                    self.state.set_provider(ProviderKind::from_index(idx));
                    let _ = storage::save_config(&self.state);
                }
                Hit::ModeOffline => {
                    self.state.transport = TransportMode::OfflineDemo;
                    self.state
                        .set_status(String::from("Switched to Offline Demo mode"), false);
                    let _ = storage::save_config(&self.state);
                }
                Hit::ModeLive => {
                    self.state.transport = TransportMode::LiveHttp;
                    self.state.set_status(
                        String::from("Switched to Live HTTP/HTTPS mode (5s timeout)"),
                        false,
                    );
                    let _ = storage::save_config(&self.state);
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
                }
                Hit::EndpointInput(field) => {
                    self.state.focus_endpoint_field(field);
                }
                Hit::ToggleShowKey => {
                    self.state.show_api_key = !self.state.show_api_key;
                }
                Hit::TempDec => self.state.step_temperature(-1),
                Hit::TempInc => self.state.step_temperature(1),
                Hit::MaxTokDec => self.state.step_max_tokens(false),
                Hit::MaxTokInc => self.state.step_max_tokens(true),
                Hit::TestEndpoint => {
                    self.run_endpoint_probe(client, win);
                }
                Hit::ResetProvider => {
                    self.state.reset_active_provider();
                    let _ = storage::save_config(&self.state);
                }
                Hit::JumpInspector => {
                    self.state.switch_tab(Tab::Inspector);
                    self.state.inspector_scroll_lines = 0;
                }
                Hit::InspectorSub(sub) => {
                    self.state.select_inspector_sub(sub);
                }
                Hit::CopyInspector => {
                    let payload = self.state.build_inspector_text();
                    self.copy_to_clipboard(&payload, "inspector wire view");
                }
                Hit::InspectorScrollUp => {
                    self.state.inspector_scroll_lines =
                        self.state.inspector_scroll_lines.saturating_sub(4);
                }
                Hit::InspectorScrollDown => {
                    self.state.inspector_scroll_lines =
                        self.state.inspector_scroll_lines.saturating_add(4);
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
                match vk {
                    0x31 => {
                        self.state.switch_tab(Tab::Chat);
                        return true;
                    }
                    0x32 => {
                        self.state.switch_tab(Tab::Endpoints);
                        return true;
                    }
                    0x33 => {
                        self.state.switch_tab(Tab::Inspector);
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
                        return true;
                    }
                    0x4E => {
                        // Ctrl+N: New chat
                        self.state.new_conversation();
                        let _ = storage::save_history(&self.state);
                        return true;
                    }
                    0x50 => {
                        // Ctrl+P: Cycle AI provider
                        let next = self.state.active_provider.next();
                        self.state.set_provider(next);
                        let _ = storage::save_config(&self.state);
                        return true;
                    }
                    0x4D => {
                        // Ctrl+M: Toggle Demo / Live HTTP transport mode
                        self.state.toggle_transport();
                        let _ = storage::save_config(&self.state);
                        return true;
                    }
                    0x53 => {
                        // Ctrl+S: Save all
                        let ok = storage::save_all(&mut self.state);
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
                            return self.state.paste_text_active(&clip);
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
                        self.state.active_ep_field = None;
                        let _ = storage::save_all(&mut self.state);
                        self.state
                            .set_status(String::from("Endpoint field updated & saved"), false);
                        return true;
                    }
                    return false;
                }
                VK_BACK => return self.state.backspace_active(),
                VK_DELETE => {
                    if self.state.tab == Tab::Chat && self.state.sidebar_focused {
                        let idx = self.state.active_conv;
                        self.state.delete_conversation(idx);
                        let _ = storage::save_history(&self.state);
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
                return self.state.insert_char_active(c);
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
                        let _ = storage::save_all(&mut app.state);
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
                        let mut side_effect = SemanticSideEffect::None;
                        let handled = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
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
                        if handled {
                            app.apply_semantic_side_effect(side_effect, &mut client, &mut win);
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = storage::save_all(&mut app.state);
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input, &mut client, &mut win);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = storage::save_all(&mut app.state);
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
                                    redraw = true;
                                } else if app.state.tab == Tab::Inspector {
                                    if p.wheel > 0 {
                                        app.state.inspector_scroll_lines =
                                            app.state.inspector_scroll_lines.saturating_sub(3);
                                    } else {
                                        app.state.inspector_scroll_lines =
                                            app.state.inspector_scroll_lines.saturating_add(3);
                                    }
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
