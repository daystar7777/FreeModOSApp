//! AgentHub (`agenthub` v0.1.0) — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! Multi-Provider AI Desktop Workspace, Local BM25 RAG, MCP Tool Registry & CLI/Desktop Agent Launcher.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod formats;
mod json;
mod model;
#[cfg(target_os = "none")]
mod net;
mod protocol;
mod rag;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;
    use alloc::string::String;
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, LAUNCH_CONNECTOR_FD, MK_LBUTTON, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        quick_prompt_text, AppTab, FocusField, Hit, HubState, Layout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::model::{AgentFilter, ProviderKind, SendMode, SystemPreset};
    use crate::net;
    use crate::protocol::{build_redacted_wire_preview, extract_assistant_reply};
    use crate::semantic::{self, SemanticSideEffect};
    use crate::ui::{self, PointerUi};

    struct AgentHubApp {
        state: HubState,
        lay: Layout,
        fs: NativeFs,
        ptr: PointerUi,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
        semantic_hash: u64,
    }

    impl AgentHubApp {
        fn new_boxed() -> Box<Self> {
            let fs = NativeFs::new();
            let mut state = HubState::new();
            // Load local redacted workspace & detect installed agents on disk (NEVER touches network on startup!)
            state.load_workspace_fs(&fs);
            let _ = state.scan_agents_and_mcp(&fs);
            state.set_status(
                String::from("Ready — Offline RAG active | 6 providers | Zero-Leak BYOK"),
                false,
            );
            Box::new(Self {
                state,
                lay: Layout::compute(),
                fs,
                ptr: PointerUi::default(),
                drag: None,
                font: Font8x16::embedded(),
                semantic_hash: 0,
            })
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state, &self.lay);
            let _ = tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, &self.font, win.active, &self.state, &self.lay, self.ptr);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn copy_text(&mut self, client: &mut GuiClient, text: &str, label: &str) {
            let ok = client.clipboard_set_text(text).is_ok() || clipboard::fs_set_text(text).is_ok();
            if ok {
                self.state
                    .set_status(format!("Copied {label} ({} chars)", text.chars().count()), false);
            } else {
                self.state
                    .set_status(String::from("Clipboard unavailable"), true);
            }
        }

        fn paste_text(&self, client: &mut GuiClient) -> Option<String> {
            client
                .clipboard_get_text()
                .or_else(clipboard::fs_get_text)
        }

        fn run_live_send(&mut self) {
            let (json_body, citations) = match self.state.prepare_live_request() {
                Ok(v) => v,
                Err(msg) => {
                    self.state.set_status(msg, true);
                    return;
                }
            };
            let prof = self.state.active_profile().clone();
            let outcome = net::send_live_chat(&prof, &json_body);
            if let Some(err) = outcome.transport_err {
                self.state.last_live_summary = format!("Live err: {err}");
                self.state.set_status(
                    format!("Live HTTP failed ({err}) — Offline RAG remains available"),
                    true,
                );
                return;
            }
            if outcome.status_code >= 200 && outcome.status_code < 300 {
                match extract_assistant_reply(prof.kind, &outcome.body) {
                    Ok(reply) => {
                        self.state.push_live_reply(
                            reply,
                            citations,
                            outcome.status_code,
                            outcome.rtt_ms,
                        );
                    }
                    Err(e) => {
                        self.state.last_live_summary = format!("HTTP {} parse err", outcome.status_code);
                        self.state.set_status(format!("Live response parse error: {e}"), true);
                    }
                }
            } else {
                self.state.last_live_summary =
                    format!("HTTP {} ({} ms)", outcome.status_code, outcome.rtt_ms);
                self.state.set_status(
                    format!(
                        "Live endpoint returned HTTP {} ({} ms)",
                        outcome.status_code, outcome.rtt_ms
                    ),
                    true,
                );
            }
        }

        fn run_test_endpoint(&mut self) {
            let prof = self.state.active_profile().clone();
            let outcome = net::probe_endpoint(&prof);
            if let Some(err) = outcome.transport_err {
                self.state.last_live_summary = format!("Probe err: {err}");
                self.state.set_status(format!("Endpoint probe failed: {err}"), true);
            } else {
                self.state.last_live_summary =
                    format!("Probe HTTP {} ({} ms)", outcome.status_code, outcome.rtt_ms);
                self.state.set_status(
                    format!(
                        "{} endpoint HTTP {} ({} ms)",
                        prof.kind.short_name(),
                        outcome.status_code,
                        outcome.rtt_ms
                    ),
                    outcome.status_code >= 400,
                );
            }
        }

        fn launch_selected_agent(&mut self, client: &mut GuiClient) {
            let Some(plan) = self.state.build_launch_plan() else {
                self.state
                    .set_status(String::from("No agent selected"), true);
                return;
            };
            if plan.is_install_fallback {
                let _ = client.clipboard_set_text(&plan.install_cmd);
                let _ = clipboard::fs_set_text(&plan.install_cmd);
            }
            match uitk::spawn_gui_app_in(&plan.exec_path, &plan.args, LAUNCH_CONNECTOR_FD, &plan.cwd)
            {
                Ok(pid) => {
                    if pid > 0 && (pid as u64) <= u32::MAX as u64 {
                        let _ = client.allow_set_foreground(pid as u32);
                    }
                    if plan.is_install_fallback {
                        self.state.set_status(
                            format!(
                                "Opened Terminal (pid {pid}) — copied `{}`",
                                plan.install_cmd
                            ),
                            false,
                        );
                    } else {
                        self.state.set_status(
                            format!("Launched {} (pid {pid})", plan.agent_name),
                            false,
                        );
                    }
                }
                Err(e) => {
                    let _ = clipboard::fs_set_text(&plan.install_cmd);
                    self.state.set_status(
                        format!(
                            "Launch {} unavailable ({}); copied `{}`",
                            plan.agent_name,
                            userlib::errno_name(e),
                            plan.install_cmd
                        ),
                        true,
                    );
                }
            }
        }

        fn apply_side_effect(&mut self, fx: SemanticSideEffect, client: &mut GuiClient) {
            match fx {
                SemanticSideEffect::None => {}
                SemanticSideEffect::SaveWorkspace => {
                    if let Err(e) = self.state.save_workspace_fs(&mut self.fs) {
                        self.state.set_status(format!("Save failed: {e}"), true);
                    }
                }
                SemanticSideEffect::ExportMd => {
                    if let Err(e) = self.state.export_md_fs(&mut self.fs) {
                        self.state.set_status(format!("Export MD failed: {e}"), true);
                    }
                }
                SemanticSideEffect::ExportPdf => {
                    if let Err(e) = self.state.export_pdf_fs(&mut self.fs) {
                        self.state.set_status(format!("Export PDF failed: {e}"), true);
                    }
                }
                SemanticSideEffect::ExportJson => {
                    if let Err(e) = self.state.export_json_fs(&mut self.fs) {
                        self.state.set_status(format!("Export JSON failed: {e}"), true);
                    }
                }
                SemanticSideEffect::SendLive => self.run_live_send(),
                SemanticSideEffect::IndexHome => {
                    let _ = self.state.index_home_fs(&self.fs);
                }
                SemanticSideEffect::RescanAgents => {
                    let _ = self.state.scan_agents_and_mcp(&self.fs);
                }
                SemanticSideEffect::LaunchSelectedAgent => self.launch_selected_agent(client),
                SemanticSideEffect::CopyAgentInstallCmd => {
                    if let Some(ag) = self.state.selected_agent() {
                        let cmd = ag.install_cmd();
                        self.copy_text(client, &cmd, "install command");
                    }
                }
                SemanticSideEffect::TestEndpointLive => self.run_test_endpoint(),
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient) {
            match hit {
                Hit::Tab(t) => self.state.switch_tab(t),
                Hit::SaveWorkspace | Hit::SaveRedactedConfig => {
                    if let Err(e) = self.state.save_workspace_fs(&mut self.fs) {
                        self.state.set_status(format!("Save failed: {e}"), true);
                    }
                }
                Hit::ExportMd => {
                    if let Err(e) = self.state.export_md_fs(&mut self.fs) {
                        self.state.set_status(format!("Export MD failed: {e}"), true);
                    }
                }
                Hit::ExportPdf => {
                    if let Err(e) = self.state.export_pdf_fs(&mut self.fs) {
                        self.state.set_status(format!("Export PDF failed: {e}"), true);
                    }
                }
                Hit::ExportJson => {
                    if let Err(e) = self.state.export_json_fs(&mut self.fs) {
                        self.state.set_status(format!("Export JSON failed: {e}"), true);
                    }
                }
                Hit::ChatProvider(i) | Hit::ProvCard(i) => {
                    self.state.select_provider(ProviderKind::from_index(i));
                }
                Hit::ModelPrev => self.state.cycle_active_model(-1),
                Hit::ModelNext | Hit::ProvModelCycle => self.state.cycle_active_model(1),
                Hit::TempDec => self.state.step_temp(-1),
                Hit::TempInc => self.state.step_temp(1),
                Hit::MaxTokDec => self.state.step_max_tokens(false),
                Hit::MaxTokInc => self.state.step_max_tokens(true),
                Hit::Preset(i) => self.state.set_preset(SystemPreset::from_index(i)),
                Hit::ToggleAttachRag => {
                    self.state.attach_rag = !self.state.attach_rag;
                    self.state.recompute_tokens();
                    self.state.set_status(
                        format!(
                            "Attach Top-3 RAG Context: {}",
                            if self.state.attach_rag { "ON" } else { "OFF" }
                        ),
                        false,
                    );
                }
                Hit::ToggleSendMode => {
                    self.state.send_mode = match self.state.send_mode {
                        SendMode::OfflineRag => SendMode::LiveApi,
                        SendMode::LiveApi => SendMode::OfflineRag,
                    };
                    self.state
                        .set_status(format!("Send mode: {}", self.state.send_mode.label()), false);
                }
                Hit::NewChat => self.state.new_chat(),
                Hit::ClearChat => self.state.clear_chat(),
                Hit::ChatScrollUp => {
                    self.state.chat_scroll = self.state.chat_scroll.saturating_sub(1);
                }
                Hit::ChatScrollDown => {
                    if !self.state.messages.is_empty() {
                        self.state.chat_scroll =
                            (self.state.chat_scroll + 1).min(self.state.messages.len() - 1);
                    }
                }
                Hit::QuickPrompt(i) => {
                    self.state.send_offline_message(Some(quick_prompt_text(i)));
                }
                Hit::SendOffline => {
                    self.state.send_offline_message(None);
                }
                Hit::SendLive => self.run_live_send(),
                Hit::RagIndexHome => {
                    let _ = self.state.index_home_fs(&self.fs);
                }
                Hit::RagResetDocs => self.state.reset_rag_docs(),
                Hit::RagDocRow(slot) => {
                    let idx = self.state.rag_doc_page * 6 + slot;
                    if idx < self.state.rag_docs.len() {
                        self.state.rag_selected_doc = idx;
                    }
                }
                Hit::RagDocPrev => {
                    self.state.rag_doc_page = self.state.rag_doc_page.saturating_sub(1);
                }
                Hit::RagDocNext => {
                    if (self.state.rag_doc_page + 1) * 6 < self.state.rag_docs.len() {
                        self.state.rag_doc_page += 1;
                    }
                }
                Hit::RagSearch => self.state.run_rag_search(),
                Hit::RagClearQuery => {
                    self.state.rag_query.clear();
                    self.state.rag_hits.clear();
                    self.state.recompute_tokens();
                }
                Hit::RagHitRow(slot) => {
                    if let Some(hit) = self.state.rag_hits.get(slot) {
                        self.state.rag_selected_hit = slot;
                        if hit.doc_idx < self.state.rag_docs.len() {
                            self.state.rag_selected_doc = hit.doc_idx;
                        }
                    }
                }
                Hit::RagUseInChat => self.state.use_rag_query_in_chat(),
                Hit::AgentFilter(i) => {
                    self.state.agent_filter = AgentFilter::ALL[i % 4];
                    self.state.agent_page = 0;
                    let filtered = self.state.filtered_agent_indices();
                    if let Some(&first) = filtered.first() {
                        self.state.selected_agent_idx = first;
                    }
                }
                Hit::AgentsRescan | Hit::McpProbe => {
                    let _ = self.state.scan_agents_and_mcp(&self.fs);
                }
                Hit::AgentRow(slot) => {
                    let filtered = self.state.filtered_agent_indices();
                    if let Some(&ag_idx) = filtered.get(self.state.agent_page * 6 + slot) {
                        self.state.selected_agent_idx = ag_idx;
                    }
                }
                Hit::AgentPagePrev => {
                    self.state.agent_page = self.state.agent_page.saturating_sub(1);
                }
                Hit::AgentPageNext => {
                    let filtered = self.state.filtered_agent_indices();
                    if (self.state.agent_page + 1) * 6 < filtered.len() {
                        self.state.agent_page += 1;
                    }
                }
                Hit::AgentLaunch => self.launch_selected_agent(client),
                Hit::AgentCopyCmd => {
                    if let Some(ag) = self.state.selected_agent() {
                        let cmd = ag.install_cmd();
                        self.copy_text(client, &cmd, "pkg install command");
                    }
                }
                Hit::McpRow(i) => {
                    if i < self.state.mcp_servers.len() {
                        self.state.selected_mcp_idx = i;
                    }
                }
                Hit::McpToggle => {
                    if let Some(srv) = self.state.mcp_servers.get_mut(self.state.selected_mcp_idx) {
                        srv.enabled = !srv.enabled;
                        let msg = format!(
                            "MCP server '{}' {}",
                            srv.name,
                            if srv.enabled { "enabled" } else { "disabled" }
                        );
                        self.state.set_status(msg, false);
                    }
                }
                Hit::ClearApiKey => self.state.clear_active_api_key(),
                Hit::TimeoutDec => self.state.step_timeout(-1),
                Hit::TimeoutInc => self.state.step_timeout(1),
                Hit::ToggleVerifyTls => {
                    let p = self.state.active_profile_mut();
                    p.verify_tls = !p.verify_tls;
                }
                Hit::TestEndpoint => self.run_test_endpoint(),
                Hit::ResetProvider => self.state.reset_active_provider(),
                Hit::Input(f) => self.state.focus_field(f),
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32, client: &mut GuiClient) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if ctrl {
                match vk {
                    0x31 => {
                        self.state.switch_tab(AppTab::Chat);
                        return true;
                    }
                    0x32 => {
                        self.state.switch_tab(AppTab::Rag);
                        return true;
                    }
                    0x33 => {
                        self.state.switch_tab(AppTab::Agents);
                        return true;
                    }
                    0x34 => {
                        self.state.switch_tab(AppTab::Providers);
                        return true;
                    }
                    0x53 => {
                        let _ = self.state.save_workspace_fs(&mut self.fs);
                        return true;
                    }
                    0x45 => {
                        let _ = self.state.export_json_fs(&mut self.fs);
                        return true;
                    }
                    0x4D => {
                        let _ = self.state.export_md_fs(&mut self.fs);
                        return true;
                    }
                    0x50 => {
                        let _ = self.state.export_pdf_fs(&mut self.fs);
                        return true;
                    }
                    0x43 => {
                        // Safe Copy: NEVER copy raw API key!
                        match self.state.tab {
                            AppTab::Providers => {
                                let preview = build_redacted_wire_preview(
                                    self.state.active_profile(),
                                    self.state.preset,
                                    self.state.temp_tenths,
                                    self.state.max_tokens,
                                );
                                self.copy_text(client, &preview, "redacted wire preview");
                            }
                            AppTab::Chat => {
                                if let Some(last) = self.state.messages.last() {
                                    let txt = last.content.clone();
                                    self.copy_text(client, &txt, "last reply");
                                }
                            }
                            AppTab::Agents => {
                                if let Some(ag) = self.state.selected_agent() {
                                    let cmd = ag.install_cmd();
                                    self.copy_text(client, &cmd, "install command");
                                }
                            }
                            AppTab::Rag => {
                                if let Some(h) = self.state.rag_hits.get(self.state.rag_selected_hit)
                                {
                                    let txt = format!("{} {}", h.citation, h.snippet);
                                    self.copy_text(client, &txt, "RAG citation");
                                }
                            }
                        }
                        return true;
                    }
                    0x56 => {
                        if let Some(clip) = self.paste_text(client) {
                            return self.state.paste_active(&clip);
                        }
                        return false;
                    }
                    _ => {}
                }
            }

            match vk {
                VK_TAB => {
                    self.state.cycle_focus_in_tab(shift);
                    return true;
                }
                VK_ESCAPE => {
                    self.state.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    match self.state.tab {
                        AppTab::Chat => {
                            if self.state.send_mode == SendMode::LiveApi {
                                self.run_live_send();
                            } else {
                                self.state.send_offline_message(None);
                            }
                        }
                        AppTab::Rag => self.state.run_rag_search(),
                        AppTab::Agents => self.launch_selected_agent(client),
                        AppTab::Providers => {
                            let _ = self.state.save_workspace_fs(&mut self.fs);
                        }
                    }
                    return true;
                }
                VK_BACK => return self.state.backspace_active(),
                VK_DELETE => return self.state.delete_active(),
                VK_LEFT => {
                    self.state.move_cursor(-1);
                    return true;
                }
                VK_RIGHT => {
                    self.state.move_cursor(1);
                    return true;
                }
                VK_HOME => {
                    self.state.cursor = 0;
                    return true;
                }
                VK_END => {
                    self.state.cursor = self.state.active_field_char_len();
                    return true;
                }
                VK_UP if self.state.tab == AppTab::Chat => {
                    self.state.chat_scroll = self.state.chat_scroll.saturating_sub(1);
                    return true;
                }
                VK_DOWN if self.state.tab == AppTab::Chat => {
                    if !self.state.messages.is_empty() {
                        self.state.chat_scroll =
                            (self.state.chat_scroll + 1).min(self.state.messages.len() - 1);
                    }
                    return true;
                }
                _ => {}
            }

            if !ctrl {
                if let Some(ch) = key_char(vk, mods, input) {
                    if !ch.is_control() {
                        return self.state.insert_char_active(ch);
                    }
                } else if let Some(b) = vk_to_ascii(vk, mods) {
                    let ch = b as char;
                    if !ch.is_control() {
                        return self.state.insert_char_active(ch);
                    }
                }
            }
            false
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 16384)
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
            "AgentHub",
        ) else {
            return 2;
        };

        let mut app = AgentHubApp::new_boxed();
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
                        let _ = app.state.save_workspace_fs(&mut app.fs);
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
                        let mut fx = SemanticSideEffect::None;
                        let handled = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, action| {
                                let (out, side) = semantic::handle_semantic_act_with_effect(
                                    &mut app.state,
                                    nid,
                                    action,
                                );
                                fx = side;
                                out
                            },
                        );
                        if handled {
                            app.apply_side_effect(fx, &mut client);
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = app.state.save_workspace_fs(&mut app.fs);
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input, &mut client);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = app.state.save_workspace_fs(&mut app.fs);
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let h = app.lay.hit_test(p.x, p.y, app.state.tab);
                            app.ptr.hover = h;
                            app.ptr.pressed = h;
                            if let Some(Hit::Input(f)) = h {
                                app.state.focus_field(f);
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
                                let hover = app.lay.hit_test(p.x, p.y, app.state.tab);
                                if hover != app.ptr.hover {
                                    app.ptr.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.ptr.pressed.take() {
                                let now = app.lay.hit_test(p.x, p.y, app.state.tab);
                                app.ptr.hover = now;
                                if now == Some(target) {
                                    app.handle_click(target, &mut client);
                                }
                                redraw = true;
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel != 0 && app.state.tab == AppTab::Chat {
                                if p.wheel > 0 {
                                    app.state.chat_scroll = app.state.chat_scroll.saturating_sub(1);
                                } else if !app.state.messages.is_empty() {
                                    app.state.chat_scroll = (app.state.chat_scroll + 1)
                                        .min(app.state.messages.len() - 1);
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

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::string::String;
    use app_semantic::{Role, SemanticAction, SemanticOutcome, MAX_NODES, ST_INTERACTIVE, ST_SECRET};
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{AppTab, FocusField, Hit, HubState, Layout, WIN_H, WIN_W};
    use crate::formats::{
        export_chat_markdown, export_chat_pdf, export_workspace_json, import_workspace_json,
    };
    use crate::json::parse_json;
    use crate::model::{ProviderKind, SystemPreset, KEY_MASK_DISPLAY};
    use crate::protocol::{
        build_http_wire_request, build_provider_request_json, build_redacted_wire_preview,
        estimate_tokens, extract_assistant_reply, parse_ipv4, parse_url,
    };
    use crate::semantic::{
        self, SemanticSideEffect, NODE_AGENT_FILTER_BASE, NODE_BTN_CLEAR_KEY, NODE_BTN_MCP_TOGGLE,
        NODE_BTN_MODEL_NEXT, NODE_BTN_RAG_SEARCH, NODE_BTN_SEND_OFFLINE, NODE_BTN_TEMP_INC,
        NODE_CHAT_PROV_BASE, NODE_CHK_ATTACH_RAG, NODE_INPUT_CHAT_PROMPT, NODE_INPUT_PROV_API_KEY,
        NODE_INPUT_PROV_MODEL, NODE_INPUT_PROV_URL, NODE_INPUT_RAG_QUERY, NODE_PRESET_BASE,
        NODE_PROV_CARD_BASE, NODE_TAB_AGENTS, NODE_TAB_CHAT, NODE_TAB_PROVIDERS, NODE_TAB_RAG,
    };

    #[test]
    fn test_multi_provider_request_envelopes_and_response_parsing() {
        let mut st = HubState::new();
        st.temp_tenths = 6;
        st.max_tokens = 2048;

        // 1. Ollama Local /api/chat
        st.select_provider(ProviderKind::OllamaLocal);
        let ollama_body = build_provider_request_json(
            st.active_profile(),
            st.preset,
            &st.messages,
            &st.rag_hits,
            true,
            st.temp_tenths,
            st.max_tokens,
        );
        let oj = parse_json(&ollama_body).expect("valid Ollama JSON");
        assert_eq!(oj.get("model").unwrap().as_str().unwrap(), "qwen2.5-coder:7b");
        assert_eq!(oj.get("stream").unwrap().as_bool(), Some(false));
        assert!(ollama_body.contains("\"temperature\":0.6"));
        assert!(ollama_body.contains("\"num_predict\":2048"));
        assert!(ollama_body.contains("[source:"));
        let (parsed_ol, wire_ol) =
            build_http_wire_request(st.active_profile(), &ollama_body, true).unwrap();
        assert!(!parsed_ol.https);
        assert_eq!(parsed_ol.host, "127.0.0.1");
        assert_eq!(parsed_ol.port, 11434);
        assert_eq!(parsed_ol.path, "/api/chat");
        assert!(wire_ol.starts_with("POST /api/chat HTTP/1.1\r\n"));
        let ol_reply = extract_assistant_reply(
            ProviderKind::OllamaLocal,
            r#"{"model":"qwen2.5-coder:7b","message":{"role":"assistant","content":"Ollama OK"}}"#,
        )
        .unwrap();
        assert_eq!(ol_reply, "Ollama OK");

        // 2. OpenAI /v1/chat/completions
        st.select_provider(ProviderKind::OpenAi);
        st.set_active_api_key("sk-test-openai-live");
        let oa_body = build_provider_request_json(
            st.active_profile(),
            st.preset,
            &st.messages,
            &[],
            false,
            st.temp_tenths,
            st.max_tokens,
        );
        let oaj = parse_json(&oa_body).expect("valid OpenAI JSON");
        assert_eq!(oaj.get("model").unwrap().as_str().unwrap(), "gpt-4o-mini");
        assert!(oa_body.contains("\"max_tokens\":2048"));
        let (_, wire_redacted) =
            build_http_wire_request(st.active_profile(), &oa_body, true).unwrap();
        assert!(wire_redacted.contains("Authorization: Bearer ********"));
        assert!(!wire_redacted.contains("sk-test-openai-live"));
        let oa_reply = extract_assistant_reply(
            ProviderKind::OpenAi,
            r#"{"choices":[{"message":{"role":"assistant","content":"OpenAI OK"}}]}"#,
        )
        .unwrap();
        assert_eq!(oa_reply, "OpenAI OK");

        // 3. Anthropic /v1/messages
        st.select_provider(ProviderKind::Anthropic);
        st.set_active_api_key("sk-ant-demo");
        let an_body = build_provider_request_json(
            st.active_profile(),
            SystemPreset::Architect,
            &st.messages,
            &[],
            false,
            7,
            1024,
        );
        assert!(parse_json(&an_body).is_ok());
        let (_, wire_an) = build_http_wire_request(st.active_profile(), &an_body, true).unwrap();
        assert!(wire_an.contains("anthropic-version: 2023-06-01"));
        assert!(wire_an.contains("x-api-key: ********"));
        assert!(!wire_an.contains("sk-ant-demo"));
        let an_reply = extract_assistant_reply(
            ProviderKind::Anthropic,
            r#"{"content":[{"type":"text","text":"Claude OK"}]}"#,
        )
        .unwrap();
        assert_eq!(an_reply, "Claude OK");

        // 4. Google Gemini native :generateContent
        st.select_provider(ProviderKind::Gemini);
        st.active_profile_mut().endpoint_url = String::from(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent",
        );
        let gm_body = build_provider_request_json(
            st.active_profile(),
            SystemPreset::DocsWriter,
            &st.messages,
            &[],
            false,
            7,
            1024,
        );
        assert!(parse_json(&gm_body).is_ok());
        assert!(gm_body.contains("generationConfig"));
        let gm_reply = extract_assistant_reply(
            ProviderKind::Gemini,
            r#"{"candidates":[{"content":{"parts":[{"text":"Gemini OK"}]}}]}"#,
        )
        .unwrap();
        assert_eq!(gm_reply, "Gemini OK");

        // URL & IPv4 parsing checks
        assert_eq!(parse_ipv4("127.0.0.1"), Some([127, 0, 0, 1]));
        assert_eq!(parse_ipv4("api.openai.com"), None);
        assert!(parse_url("ftp://bad").is_none());
    }

    #[test]
    fn test_local_rag_chunking_and_bm25_retrieval_with_citations() {
        let mut fs = MemoryFs::new();
        fs.insert_file(
            "/home/notes/kernel_guide.md",
            b"# Microkernel IPC Guide\n\nFreeModOS uses capability ports and zero-copy shared memory rings for compositor frames and semantic batches.",
        );
        fs.insert_file(
            "/home/code/sample.rs",
            b"// Sample no_std driver\npub fn compute_checksum(buf: &[u8]) -> u32 { 42 }\n",
        );
        fs.insert_file(
            "/home/docs/korean_manual.txt",
            "자체 로컬 RAG 검색 엔진은 한국어와 영어 문서를 BM25 정수 점수로 랭킹합니다.".as_bytes(),
        );
        // Sensitive filename MUST be skipped by automatic indexer!
        fs.insert_file(
            "/home/my_secret_token.txt",
            b"DO_NOT_INDEX_SECRET_VALUE",
        );

        let mut st = HubState::new();
        assert_eq!(st.rag_docs.len(), 3); // 3 preloaded FreeModOS docs
        let added = st.index_home_fs(&fs);
        assert_eq!(added, 3);
        assert_eq!(st.rag_docs.len(), 6);
        assert!(!st
            .rag_docs
            .iter()
            .any(|d| d.path.contains("my_secret_token")));

        // English BM25 search ranks microkernel doc #1
        st.rag_query = String::from("capability ports shared memory compositor");
        st.run_rag_search();
        assert!(!st.rag_hits.is_empty());
        assert_eq!(st.rag_hits[0].doc_path, "/home/notes/kernel_guide.md");
        assert_eq!(
            st.rag_hits[0].citation,
            "[source:/home/notes/kernel_guide.md]"
        );

        // Korean BM25 search ranks Korean manual #1
        st.rag_query = String::from("한국어 BM25 정수 점수 검색");
        st.run_rag_search();
        assert!(!st.rag_hits.is_empty());
        assert_eq!(st.rag_hits[0].doc_path, "/home/docs/korean_manual.txt");

        // Sending Offline RAG prompt attaches explicit [source:path] citations
        st.attach_rag = true;
        assert!(st.send_offline_message(Some("capability ports shared memory")));
        let last = st.messages.last().unwrap();
        assert!(last.content.contains("[source:/home/notes/kernel_guide.md]"));
        assert!(last
            .citations
            .iter()
            .any(|c| c == "[source:/home/notes/kernel_guide.md]"));
    }

    #[test]
    fn test_agent_installation_discovery_and_launch_plans_on_memory_fs() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/apps-upstream/claude-code/claude", b"#!/bin/sh\n");
        fs.insert_file("/home/apps-upstream/ollama/ollama", b"ELF");
        fs.insert_file(
            "/home/apps-upstream/cherry-studio/cherry-studio.exe",
            b"MZ",
        );
        fs.insert_file("/home/apps/craftstudio/bin/craftstudio.elf", b"\x7fELF");
        fs.insert_file("/home/apps/modchat/bin/modchat.elf", b"\x7fELF");
        fs.insert_file("/home/apps/mdok/app/mdok-mcp.exe", b"MZ");

        let mut st = HubState::new();
        assert_eq!(st.agents.len(), 12);
        let found = st.scan_agents_and_mcp(&fs);
        assert_eq!(found, 5);

        // Verify installed statuses and launch plans
        let claude_idx = st.agents.iter().position(|a| a.id == "claude-code").unwrap();
        assert!(st.agents[claude_idx].installed);
        st.selected_agent_idx = claude_idx;
        let p_cli = st.build_launch_plan().unwrap();
        assert_eq!(p_cli.exec_path, "/bin/term.elf");
        assert!(!p_cli.is_install_fallback);

        let cherry_idx = st
            .agents
            .iter()
            .position(|a| a.id == "cherrystudio")
            .unwrap();
        assert!(st.agents[cherry_idx].installed);
        st.selected_agent_idx = cherry_idx;
        let p_pe = st.build_launch_plan().unwrap();
        assert_eq!(p_pe.exec_path, "/bin/peldr.elf");
        assert!(p_pe.args.ends_with("cherry-studio.exe"));

        let craft_idx = st.agents.iter().position(|a| a.id == "craftstudio").unwrap();
        assert!(st.agents[craft_idx].installed);
        st.selected_agent_idx = craft_idx;
        let p_elf = st.build_launch_plan().unwrap();
        assert_eq!(p_elf.exec_path, "/home/apps/craftstudio/bin/craftstudio.elf");

        // Uninstalled agent -> fallback plan with `pkg install up-aider`
        let aider_idx = st.agents.iter().position(|a| a.id == "aider").unwrap();
        assert!(!st.agents[aider_idx].installed);
        st.selected_agent_idx = aider_idx;
        let p_uninst = st.build_launch_plan().unwrap();
        assert!(p_uninst.is_install_fallback);
        assert_eq!(p_uninst.install_cmd, "pkg install up-aider");

        // Verify MCP servers detected mdok-mcp & upget-bridge
        assert!(st.mcp_servers.iter().find(|s| s.id == "mdok-mcp").unwrap().detected);
        assert!(st
            .mcp_servers
            .iter()
            .find(|s| s.id == "upget-bridge")
            .unwrap()
            .detected);
    }

    #[test]
    fn test_strict_zero_leak_secret_audit_all_four_tabs_and_exports() {
        const SECRET: &str = "sk-test-AGENTHUB999";
        let mut st = HubState::new();
        let lay = Layout::compute();

        // Set secret via semantic action on OpenAI and directly on Anthropic
        st.switch_tab(AppTab::Providers);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_PROV_CARD_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_PROV_API_KEY,
                SemanticAction::SetValue(SECRET)
            ),
            SemanticOutcome::Ok
        );
        st.profiles[ProviderKind::Anthropic.index()].set_api_key(SECRET);

        // Status text must NEVER contain the secret
        assert!(!st.status.contains(SECRET));
        assert!(!st.status.contains("AGENTHUB999"));

        // Audit ALL 4 tabs' semantic trees
        for tab in AppTab::ALL {
            st.switch_tab(tab);
            let tree = semantic::build_semantic_tree(&st, &lay);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            for node in tree.nodes() {
                assert!(
                    !node.label.contains(SECRET) && !node.label.contains("AGENTHUB999"),
                    "Secret leaked in label on tab {:?}: {:?}",
                    tab,
                    node
                );
                assert!(
                    !node.value.contains(SECRET) && !node.value.contains("AGENTHUB999"),
                    "Secret leaked in value on tab {:?}: {:?}",
                    tab,
                    node
                );
            }
            if tab == AppTab::Providers {
                let key_node = tree
                    .find(NODE_INPUT_PROV_API_KEY)
                    .expect("API key semantic node must exist on Providers tab");
                assert_eq!(key_node.role, Role::Password);
                assert_ne!(key_node.states & ST_SECRET, 0);
                assert_eq!(key_node.value, "");
            }
        }

        // Audit wire preview & ALL 3 export formats (MD, PDF, JSON)
        let preview =
            build_redacted_wire_preview(st.active_profile(), st.preset, st.temp_tenths, st.max_tokens);
        assert!(preview.contains(KEY_MASK_DISPLAY));
        assert!(!preview.contains(SECRET));
        assert!(!preview.contains("AGENTHUB999"));

        let md = export_chat_markdown(&st);
        let pdf = export_chat_pdf(&st);
        let pdf_lossy = String::from_utf8_lossy(&pdf);
        let json = export_workspace_json(&st);

        for (label, content) in [
            ("chat.md", md.as_str()),
            ("chat.pdf", pdf_lossy.as_ref()),
            ("workspace.agent.json", json.as_str()),
        ] {
            assert!(
                !content.contains(SECRET) && !content.contains("AGENTHUB999"),
                "ZERO-LEAK VIOLATION in {label}!"
            );
        }

        // Clear & volatile-zeroize key via semantic button
        st.switch_tab(AppTab::Providers);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_CLEAR_KEY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.active_profile().api_key.is_empty());
        assert!(!st.active_profile().has_key());
    }

    #[test]
    fn test_markdown_pdf_and_redacted_json_roundtrip() {
        let mut st = HubState::new();
        st.select_provider(ProviderKind::OpenRouter);
        st.active_profile_mut().model = String::from("deepseek/deepseek-r1");
        st.set_preset(SystemPreset::Architect);
        st.temp_tenths = 4;
        st.max_tokens = 4096;
        st.set_active_api_key("sk-test-AGENTHUB999");
        st.send_offline_message(Some("Design FreeModOS RAG architecture"));

        // Markdown check
        let md = export_chat_markdown(&st);
        assert!(md.contains("# AgentHub Workspace Transcript"));
        assert!(md.contains("deepseek/deepseek-r1"));
        assert!(md.contains("[source:"));
        assert!(!md.contains("sk-test-AGENTHUB999"));

        // PDF 1.4 check
        let pdf = export_chat_pdf(&st);
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        let pdf_str = String::from_utf8_lossy(&pdf);
        assert!(pdf_str.contains("/Count 2"));
        assert!(pdf_str.contains("%%EOF"));
        assert!(!pdf_str.contains("sk-test-AGENTHUB999"));

        // Redacted JSON round-trip check
        let json = export_workspace_json(&st);
        assert!(!json.contains("sk-test-AGENTHUB999"));
        let parsed = parse_json(&json).expect("workspace.agent.json parses cleanly");
        assert_eq!(parsed.get("zero_leak_redacted").unwrap().as_bool(), Some(true));

        let mut restored = HubState::new();
        import_workspace_json(&mut restored, &json).expect("import workspace JSON");
        assert_eq!(restored.active_provider, ProviderKind::OpenRouter);
        assert_eq!(restored.active_profile().model, "deepseek/deepseek-r1");
        assert_eq!(restored.preset, SystemPreset::Architect);
        assert_eq!(restored.temp_tenths, 4);
        assert_eq!(restored.max_tokens, 4096);
        assert!(restored.active_profile().api_key.is_empty());
        assert_eq!(restored.messages.len(), st.messages.len());
    }

    #[test]
    fn test_semantic_ui_invariants_and_control_count_across_all_tabs() {
        let mut st = HubState::new();
        let lay = Layout::compute();
        let mut unique_interactive: BTreeSet<u32> = BTreeSet::new();

        for tab in AppTab::ALL {
            st.switch_tab(tab);
            let tree = semantic::build_semantic_tree(&st, &lay);
            assert!(tree.len() <= MAX_NODES);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            for n in tree.nodes() {
                if (n.states & ST_INTERACTIVE) != 0 {
                    unique_interactive.insert(n.id);
                }
            }
        }
        assert!(
            unique_interactive.len() >= 45,
            "Expected >= 45 unique interactive controls across tabs, got {}",
            unique_interactive.len()
        );

        // Exercise interactive actions across all 4 tabs
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_TAB_CHAT, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_CHAT_PROV_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_provider, ProviderKind::OpenAi);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_MODEL_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_TEMP_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.preset, SystemPreset::Translator);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_CHK_ATTACH_RAG, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!st.attach_rag);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_CHK_ATTACH_RAG, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.attach_rag);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_CHAT_PROMPT,
                SemanticAction::SetValue("Translate FreeModOS semantic guide")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_SEND_OFFLINE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Tab 2 RAG
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_TAB_RAG, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_RAG_QUERY,
                SemanticAction::SetValue("UpGet agents")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_RAG_SEARCH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Tab 3 Agents & MCP
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_TAB_AGENTS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_AGENT_FILTER_BASE + 2,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_MCP_TOGGLE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!st.mcp_servers[0].enabled);

        // Tab 4 Providers
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_TAB_PROVIDERS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_PROV_URL,
                SemanticAction::SetValue("http://127.0.0.1:11434/api/chat")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_PROV_MODEL,
                SemanticAction::SetValue("llama3.2:3b")
            ),
            SemanticOutcome::Ok
        );
        let (out, fx) = semantic::handle_semantic_act_with_effect(
            &mut st,
            semantic::NODE_BTN_SAVE_REDACTED,
            SemanticAction::Invoke,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(fx, SemanticSideEffect::SaveWorkspace);
    }

    #[test]
    fn test_bilingual_chat_offline_assistant_and_token_estimator() {
        let mut st = HubState::new();
        assert!(estimate_tokens("Hello FreeModOS world") > 0);
        assert!(estimate_tokens("안녕하세요 프리모드OS") > 0);

        st.set_preset(SystemPreset::CodingAgent);
        assert!(st.send_offline_message(Some("FreeModOS 시멘틱 UI 체크리스트 알려줘")));
        let ko_reply = st.messages.last().unwrap().content.clone();
        assert!(ko_reply.contains("오프라인"));

        st.set_preset(SystemPreset::DocsWriter);
        assert!(st.send_offline_message(Some("Write MCP and BYOK security docs")));
        let en_reply = st.messages.last().unwrap().content.clone();
        assert!(en_reply.contains("Offline Docs Writer"));
        assert!(st.estimated_tokens > 40);
    }

    #[test]
    fn test_layout_hit_testing_and_utf8_keyboard_editing() {
        let mut st = HubState::new();
        let lay = Layout::compute();

        assert_eq!(
            lay.hit_test(lay.tabs[2].left + 6, lay.tabs[2].top + 6, AppTab::Chat),
            Some(Hit::Tab(AppTab::Agents))
        );
        assert_eq!(
            lay.hit_test(
                lay.btn_send_live.left + 6,
                lay.btn_send_live.top + 6,
                AppTab::Chat
            ),
            Some(Hit::SendLive)
        );
        assert_eq!(
            lay.hit_test(
                lay.in_prov_api_key.left + 8,
                lay.in_prov_api_key.top + 8,
                AppTab::Providers
            ),
            Some(Hit::Input(FocusField::ProviderApiKey))
        );

        st.focus_field(FocusField::ChatInput);
        assert!(st.paste_active("안녕 Agent"));
        assert!(st.insert_char_active('!'));
        assert_eq!(st.chat_input, "안녕 Agent!");
        assert!(st.backspace_active());
        assert_eq!(st.chat_input, "안녕 Agent");
        st.move_cursor(-6);
        assert!(st.delete_active());
        assert_eq!(st.chat_input, "안녕Agent");
    }

    #[test]
    fn test_persistence_save_load_and_exports_via_memory_fs() {
        let mut fs = MemoryFs::new();
        let mut st = HubState::new();
        st.select_provider(ProviderKind::Anthropic);
        st.set_active_api_key("sk-test-AGENTHUB999");
        st.set_preset(SystemPreset::DocsWriter);

        st.save_workspace_fs(&mut fs).expect("save workspace");
        st.export_md_fs(&mut fs).expect("export md");
        st.export_pdf_fs(&mut fs).expect("export pdf");
        st.export_json_fs(&mut fs).expect("export json");

        let saved_bytes = fs
            .read_file("/home/.appdata/agenthub/workspace.agent.json", 65536)
            .expect("read saved workspace");
        let saved_txt = String::from_utf8(saved_bytes).unwrap();
        assert!(!saved_txt.contains("sk-test-AGENTHUB999"));

        let mut loaded = HubState::new();
        loaded.load_workspace_fs(&fs);
        assert_eq!(loaded.active_provider, ProviderKind::Anthropic);
        assert_eq!(loaded.preset, SystemPreset::DocsWriter);
        assert!(loaded.active_profile().api_key.is_empty());
    }

    #[test]
    fn test_write_verified_v06_interop_artifacts() {
        let out_dir = std::path::Path::new("/tmp/fmos_interop_v06/agenthub");
        std::fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v06/agenthub");

        let mut fs = MemoryFs::new();
        fs.insert_file("/home/apps-upstream/claude-code/claude", b"#!/bin/sh\n");
        fs.insert_file("/home/apps-upstream/ollama/ollama", b"ELF");
        fs.insert_file("/home/apps/craftstudio/bin/craftstudio.elf", b"\x7fELF");
        fs.insert_file("/home/apps/modchat/bin/modchat.elf", b"\x7fELF");
        fs.insert_file(
            "/home/docs/release_notes.md",
            b"# FreeModOS Wave v0.6.0\n\nAgentHub brings unified multi-provider AI chat, local BM25 RAG, MCP tool inspection, and UpGet agent launching.",
        );

        let mut st = HubState::new();
        st.index_home_fs(&fs);
        st.scan_agents_and_mcp(&fs);
        st.profiles[ProviderKind::OpenAi.index()].set_api_key("sk-test-AGENTHUB999");
        st.attach_rag = true;
        st.send_offline_message(Some("Summarize Wave v0.6.0 AgentHub and zero-leak BYOK"));

        let md = export_chat_markdown(&st);
        let pdf = export_chat_pdf(&st);
        let json = export_workspace_json(&st);

        // Strict zero-leak check before writing to disk
        assert!(!md.contains("sk-test-AGENTHUB999"));
        assert!(!String::from_utf8_lossy(&pdf).contains("sk-test-AGENTHUB999"));
        assert!(!json.contains("sk-test-AGENTHUB999"));

        std::fs::write(out_dir.join("chat.md"), md.as_bytes()).expect("write chat.md");
        std::fs::write(out_dir.join("chat.pdf"), &pdf).expect("write chat.pdf");
        std::fs::write(out_dir.join("workspace.agent.json"), json.as_bytes())
            .expect("write workspace.agent.json");

        assert!(out_dir.join("chat.md").is_file());
        assert!(out_dir.join("chat.pdf").is_file());
        assert!(out_dir.join("workspace.agent.json").is_file());
    }
}
