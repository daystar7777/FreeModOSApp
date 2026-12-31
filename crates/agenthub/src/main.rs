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
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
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
        now_ms, quick_prompt_text, AppTab, FocusField, Hit, HubState, Layout, APPDATA_WORKSPACE_PATH,
        EXPORT_JSON_PATH, EXPORT_MD_PATH, EXPORT_PDF_PATH, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::model::{AgentFilter, ProviderKind, SendMode, SystemPreset};
    use crate::net;
    use crate::protocol::{build_redacted_wire_preview, extract_assistant_reply};
    use crate::semantic::{
        self, SemanticSideEffect, NID_APP_CTL, NODE_AGENT_FILTER_BASE, NODE_AGENT_ROW_BASE,
        NODE_BTN_AGENTS_RESCAN, NODE_BTN_AGENT_COPY_CMD, NODE_BTN_AGENT_LAUNCH,
        NODE_BTN_AGENT_NEXT, NODE_BTN_AGENT_PREV, NODE_BTN_CHAT_DOWN, NODE_BTN_CHAT_UP,
        NODE_BTN_CLEAR_CHAT, NODE_BTN_CLEAR_KEY, NODE_BTN_EXPORT_JSON, NODE_BTN_EXPORT_MD,
        NODE_BTN_EXPORT_PDF, NODE_BTN_MAXTOK_DEC, NODE_BTN_MAXTOK_INC, NODE_BTN_MCP_TOGGLE,
        NODE_BTN_MODEL_NEXT, NODE_BTN_MODEL_PREV, NODE_BTN_MODE_TOGGLE, NODE_BTN_NEW_CHAT,
        NODE_BTN_RAG_CLEAR, NODE_BTN_RAG_DOC_NEXT, NODE_BTN_RAG_DOC_PREV, NODE_BTN_RAG_INDEX,
        NODE_BTN_RAG_RESET, NODE_BTN_RAG_SEARCH, NODE_BTN_RAG_USE_CHAT, NODE_BTN_RESET_PROV,
        NODE_BTN_SAVE, NODE_BTN_SEND_LIVE, NODE_BTN_SEND_OFFLINE, NODE_BTN_TEMP_DEC,
        NODE_BTN_TEMP_INC, NODE_BTN_TEST_ENDPOINT, NODE_BTN_TIMEOUT_DEC, NODE_BTN_TIMEOUT_INC,
        NODE_CHAT_PROV_BASE, NODE_CHK_ATTACH_RAG, NODE_CHK_VERIFY_TLS, NODE_DOC_CHAT_TRANSCRIPT,
        NODE_INPUT_CHAT_PROMPT, NODE_INPUT_PROV_API_KEY, NODE_INPUT_PROV_MODEL,
        NODE_INPUT_PROV_URL, NODE_INPUT_RAG_QUERY, NODE_MCP_ROW_BASE, NODE_PRESET_BASE,
        NODE_QUICK_PROMPT_BASE, NODE_RAG_DOC_BASE, NODE_RAG_HIT_BASE, NODE_TAB_CHAT,
    };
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
                "agenthub",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn run_live_send(&mut self, actor: LogActor) {
            let ts = now_ms();
            let (json_body, citations) = match self.state.prepare_live_request() {
                Ok(v) => v,
                Err(msg) => {
                    self.state.set_status(msg.clone(), true);
                    self.state
                        .sem_log
                        .log_error(ts, NODE_BTN_SEND_LIVE, "live.prep", "chat", &msg);
                    return;
                }
            };
            let prof = self.state.active_profile().clone();
            self.state.sem_log.log_net(
                ts,
                "live.chat.req",
                prof.kind.id(),
                &format!("{} ({})", prof.endpoint_url, prof.model),
            );
            let outcome = net::send_live_chat(&prof, &json_body);
            let done_ts = now_ms();
            if let Some(err) = outcome.transport_err {
                self.state.last_live_summary = format!("Live err: {err}");
                self.state.set_status(
                    format!("Live HTTP failed ({err}) — Offline RAG remains available"),
                    true,
                );
                self.state
                    .sem_log
                    .log_error(done_ts, NODE_BTN_SEND_LIVE, "live.chat.err", prof.kind.id(), &err);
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
                        self.state.sem_log.log_net(
                            done_ts,
                            "live.chat.ok",
                            prof.kind.id(),
                            &format!(
                                "HTTP {} {}ms actor={}",
                                outcome.status_code, outcome.rtt_ms, actor as u8
                            ),
                        );
                    }
                    Err(e) => {
                        self.state.last_live_summary = format!("HTTP {} parse err", outcome.status_code);
                        self.state.set_status(format!("Live response parse error: {e}"), true);
                        self.state.sem_log.log_error(
                            done_ts,
                            NODE_BTN_SEND_LIVE,
                            "live.chat.parse",
                            prof.kind.id(),
                            &e,
                        );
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
                self.state.sem_log.log_error(
                    done_ts,
                    NODE_BTN_SEND_LIVE,
                    "live.chat.http",
                    prof.kind.id(),
                    &format!("HTTP {} ({}ms)", outcome.status_code, outcome.rtt_ms),
                );
            }
        }

        fn run_test_endpoint(&mut self) {
            let ts = now_ms();
            let prof = self.state.active_profile().clone();
            self.state
                .sem_log
                .log_net(ts, "probe.req", prof.kind.id(), &prof.endpoint_url);
            let outcome = net::probe_endpoint(&prof);
            let done_ts = now_ms();
            if let Some(err) = outcome.transport_err {
                self.state.last_live_summary = format!("Probe err: {err}");
                self.state.set_status(format!("Endpoint probe failed: {err}"), true);
                self.state.sem_log.log_error(
                    done_ts,
                    NODE_BTN_TEST_ENDPOINT,
                    "probe.err",
                    prof.kind.id(),
                    &err,
                );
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
                self.state.sem_log.log_net(
                    done_ts,
                    "probe.ok",
                    prof.kind.id(),
                    &format!("HTTP {} ({}ms)", outcome.status_code, outcome.rtt_ms),
                );
            }
        }

        fn launch_selected_agent(&mut self, actor: LogActor, client: &mut GuiClient) {
            let ts = now_ms();
            let Some(plan) = self.state.build_launch_plan() else {
                self.state
                    .set_status(String::from("No agent selected"), true);
                self.state.sem_log.log_error(
                    ts,
                    NODE_BTN_AGENT_LAUNCH,
                    "agent.launch",
                    "none",
                    "no agent selected",
                );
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
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "agent.launch",
                        &plan.agent_name,
                        &format!("pid={pid} exec={}", plan.exec_path),
                    );
                }
                Err(e) => {
                    let _ = clipboard::fs_set_text(&plan.install_cmd);
                    let ename = userlib::errno_name(e);
                    self.state.set_status(
                        format!(
                            "Launch {} unavailable ({ename}); copied `{}`",
                            plan.agent_name, plan.install_cmd
                        ),
                        true,
                    );
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_AGENT_LAUNCH,
                        "agent.launch.fail",
                        &plan.agent_name,
                        ename,
                    );
                }
            }
        }

        fn apply_side_effect(
            &mut self,
            fx: SemanticSideEffect,
            actor: LogActor,
            client: &mut GuiClient,
        ) {
            let ts = now_ms();
            match fx {
                SemanticSideEffect::None => {}
                SemanticSideEffect::SaveWorkspace => {
                    match self.state.save_workspace_fs(&mut self.fs) {
                        Ok(()) => self.state.sem_log.log_file(
                            ts,
                            actor,
                            "workspace.save",
                            APPDATA_WORKSPACE_PATH,
                            "redacted ok",
                        ),
                        Err(e) => {
                            self.state.set_status(format!("Save failed: {e}"), true);
                            self.state.sem_log.log_error(
                                ts,
                                NODE_BTN_SAVE,
                                "workspace.save",
                                APPDATA_WORKSPACE_PATH,
                                &e,
                            );
                        }
                    }
                }
                SemanticSideEffect::ExportMd => match self.state.export_md_fs(&mut self.fs) {
                    Ok(()) => self.state.sem_log.log_file(
                        ts,
                        actor,
                        "export.md",
                        EXPORT_MD_PATH,
                        "redacted ok",
                    ),
                    Err(e) => {
                        self.state.set_status(format!("Export MD failed: {e}"), true);
                        self.state.sem_log.log_error(
                            ts,
                            NODE_BTN_EXPORT_MD,
                            "export.md",
                            EXPORT_MD_PATH,
                            &e,
                        );
                    }
                },
                SemanticSideEffect::ExportPdf => match self.state.export_pdf_fs(&mut self.fs) {
                    Ok(()) => self.state.sem_log.log_file(
                        ts,
                        actor,
                        "export.pdf",
                        EXPORT_PDF_PATH,
                        "redacted ok",
                    ),
                    Err(e) => {
                        self.state.set_status(format!("Export PDF failed: {e}"), true);
                        self.state.sem_log.log_error(
                            ts,
                            NODE_BTN_EXPORT_PDF,
                            "export.pdf",
                            EXPORT_PDF_PATH,
                            &e,
                        );
                    }
                },
                SemanticSideEffect::ExportJson => match self.state.export_json_fs(&mut self.fs) {
                    Ok(()) => self.state.sem_log.log_file(
                        ts,
                        actor,
                        "export.json",
                        EXPORT_JSON_PATH,
                        "redacted ok",
                    ),
                    Err(e) => {
                        self.state.set_status(format!("Export JSON failed: {e}"), true);
                        self.state.sem_log.log_error(
                            ts,
                            NODE_BTN_EXPORT_JSON,
                            "export.json",
                            EXPORT_JSON_PATH,
                            &e,
                        );
                    }
                },
                SemanticSideEffect::SendLive => self.run_live_send(actor),
                SemanticSideEffect::IndexHome => {
                    let added = self.state.index_home_fs(&self.fs);
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "rag.index",
                        "/home",
                        &format!("+{added} files"),
                    );
                }
                SemanticSideEffect::RescanAgents => {
                    let found = self.state.scan_agents_and_mcp(&self.fs);
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "agents.scan",
                        "/home/apps-upstream",
                        &format!("{found} installed"),
                    );
                }
                SemanticSideEffect::LaunchSelectedAgent => self.launch_selected_agent(actor, client),
                SemanticSideEffect::CopyAgentInstallCmd => {
                    if let Some(ag) = self.state.selected_agent() {
                        let cmd = ag.install_cmd();
                        self.copy_text(client, &cmd, "install command");
                        self.state
                            .sem_log
                            .log_state(ts, "agent.copy_cmd", "clipboard", &cmd);
                    }
                }
                SemanticSideEffect::TestEndpointLive => self.run_test_endpoint(),
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient) {
            let ts = now_ms();
            match hit {
                Hit::Tab(t) => {
                    self.state.switch_tab(t);
                    let idx = AppTab::ALL.iter().position(|x| *x == t).unwrap_or(0);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_TAB_CHAT + idx as u32,
                        "tab",
                        t.id(),
                        "select",
                    );
                }
                Hit::SaveWorkspace | Hit::SaveRedactedConfig => {
                    self.apply_side_effect(SemanticSideEffect::SaveWorkspace, LogActor::Human, client);
                }
                Hit::ExportMd => {
                    self.apply_side_effect(SemanticSideEffect::ExportMd, LogActor::Human, client);
                }
                Hit::ExportPdf => {
                    self.apply_side_effect(SemanticSideEffect::ExportPdf, LogActor::Human, client);
                }
                Hit::ExportJson => {
                    self.apply_side_effect(SemanticSideEffect::ExportJson, LogActor::Human, client);
                }
                Hit::ChatProvider(i) | Hit::ProvCard(i) => {
                    let kind = ProviderKind::from_index(i);
                    self.state.select_provider(kind);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_CHAT_PROV_BASE + i as u32,
                        "provider",
                        kind.id(),
                        "select",
                    );
                }
                Hit::ModelPrev => {
                    self.state.cycle_active_model(-1);
                    let m = self.state.active_profile().model.clone();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_MODEL_PREV, "model.prev", "model", &m);
                }
                Hit::ModelNext | Hit::ProvModelCycle => {
                    self.state.cycle_active_model(1);
                    let m = self.state.active_profile().model.clone();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_MODEL_NEXT, "model.next", "model", &m);
                }
                Hit::TempDec => {
                    self.state.step_temp(-1);
                    let v = format!("{}.{}", self.state.temp_tenths / 10, self.state.temp_tenths % 10);
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_TEMP_DEC, "temp.dec", "Temperature", &v);
                }
                Hit::TempInc => {
                    self.state.step_temp(1);
                    let v = format!("{}.{}", self.state.temp_tenths / 10, self.state.temp_tenths % 10);
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_TEMP_INC, "temp.inc", "Temperature", &v);
                }
                Hit::MaxTokDec => {
                    self.state.step_max_tokens(false);
                    let v = format!("{}", self.state.max_tokens);
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_MAXTOK_DEC, "max_tokens.dec", "Max Tokens", &v);
                }
                Hit::MaxTokInc => {
                    self.state.step_max_tokens(true);
                    let v = format!("{}", self.state.max_tokens);
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_MAXTOK_INC, "max_tokens.inc", "Max Tokens", &v);
                }
                Hit::Preset(i) => {
                    let p = SystemPreset::from_index(i);
                    self.state.set_preset(p);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_PRESET_BASE + i as u32,
                        "preset",
                        p.name(),
                        "select",
                    );
                }
                Hit::ToggleAttachRag => {
                    self.state.attach_rag = !self.state.attach_rag;
                    self.state.recompute_tokens();
                    let on = if self.state.attach_rag { "on" } else { "off" };
                    self.state.set_status(
                        format!(
                            "Attach Top-3 RAG Context: {}",
                            if self.state.attach_rag { "ON" } else { "OFF" }
                        ),
                        false,
                    );
                    self.state
                        .sem_log
                        .log_human(ts, NODE_CHK_ATTACH_RAG, "rag.attach", "RAG Context", on);
                }
                Hit::ToggleSendMode => {
                    self.state.send_mode = match self.state.send_mode {
                        SendMode::OfflineRag => SendMode::LiveApi,
                        SendMode::LiveApi => SendMode::OfflineRag,
                    };
                    let lbl = self.state.send_mode.label();
                    self.state.set_status(format!("Send mode: {lbl}"), false);
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_MODE_TOGGLE, "mode", "Send Mode", lbl);
                }
                Hit::NewChat => {
                    self.state.new_chat();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_NEW_CHAT, "chat.new", "Chat", "click");
                }
                Hit::ClearChat => {
                    self.state.clear_chat();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_CLEAR_CHAT, "chat.clear", "Chat", "click");
                }
                Hit::ChatScrollUp => {
                    self.state.chat_scroll = self.state.chat_scroll.saturating_sub(1);
                    let pos = format!("{}", self.state.chat_scroll);
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_CHAT_UP, "chat.scroll", "Chat Transcript", &pos);
                }
                Hit::ChatScrollDown => {
                    if !self.state.messages.is_empty() {
                        self.state.chat_scroll =
                            (self.state.chat_scroll + 1).min(self.state.messages.len() - 1);
                    }
                    let pos = format!("{}", self.state.chat_scroll);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_CHAT_DOWN,
                        "chat.scroll",
                        "Chat Transcript",
                        &pos,
                    );
                }
                Hit::QuickPrompt(i) => {
                    self.state.send_offline_message(Some(quick_prompt_text(i)));
                    self.state.sem_log.log_human(
                        ts,
                        NODE_QUICK_PROMPT_BASE + i as u32,
                        "chat.quick",
                        "Quick Prompt",
                        &format!("idx={i}"),
                    );
                }
                Hit::SendOffline => {
                    self.state.send_offline_message(None);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_SEND_OFFLINE,
                        "chat.send",
                        "Offline RAG",
                        &format!("msgs={}", self.state.messages.len()),
                    );
                }
                Hit::SendLive => self.run_live_send(LogActor::Human),
                Hit::RagIndexHome => {
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_RAG_INDEX, "rag.index", "/home", "click");
                    self.apply_side_effect(SemanticSideEffect::IndexHome, LogActor::Human, client);
                }
                Hit::RagResetDocs => {
                    self.state.reset_rag_docs();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_RAG_RESET, "rag.reset", "RAG", "click");
                }
                Hit::RagDocRow(slot) => {
                    let idx = self.state.rag_doc_page * 6 + slot;
                    if idx < self.state.rag_docs.len() {
                        self.state.rag_selected_doc = idx;
                        let path = self.state.rag_docs[idx].path.clone();
                        self.state.sem_log.log_human(
                            ts,
                            NODE_RAG_DOC_BASE + slot as u32,
                            "rag.doc",
                            &path,
                            "select",
                        );
                    }
                }
                Hit::RagDocPrev => {
                    self.state.rag_doc_page = self.state.rag_doc_page.saturating_sub(1);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_RAG_DOC_PREV,
                        "rag.page",
                        "RAG Docs",
                        &format!("page={}", self.state.rag_doc_page),
                    );
                }
                Hit::RagDocNext => {
                    if (self.state.rag_doc_page + 1) * 6 < self.state.rag_docs.len() {
                        self.state.rag_doc_page += 1;
                    }
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_RAG_DOC_NEXT,
                        "rag.page",
                        "RAG Docs",
                        &format!("page={}", self.state.rag_doc_page),
                    );
                }
                Hit::RagSearch => {
                    self.state.run_rag_search();
                    let q = self.state.rag_query.clone();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_RAG_SEARCH, "rag.search", "BM25", &q);
                }
                Hit::RagClearQuery => {
                    self.state.rag_query.clear();
                    self.state.rag_hits.clear();
                    self.state.recompute_tokens();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_RAG_CLEAR, "rag.clear", "BM25", "click");
                }
                Hit::RagHitRow(slot) => {
                    if let Some(hit) = self.state.rag_hits.get(slot) {
                        self.state.rag_selected_hit = slot;
                        if hit.doc_idx < self.state.rag_docs.len() {
                            self.state.rag_selected_doc = hit.doc_idx;
                        }
                        self.state.sem_log.log_human(
                            ts,
                            NODE_RAG_HIT_BASE + slot as u32,
                            "rag.hit",
                            "RAG Hit",
                            &format!("slot={slot}"),
                        );
                    }
                }
                Hit::RagUseInChat => {
                    self.state.use_rag_query_in_chat();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_RAG_USE_CHAT,
                        "rag.use_chat",
                        "Chat",
                        "click",
                    );
                }
                Hit::AgentFilter(i) => {
                    let f = AgentFilter::ALL[i % 4];
                    self.state.agent_filter = f;
                    self.state.agent_page = 0;
                    let filtered = self.state.filtered_agent_indices();
                    if let Some(&first) = filtered.first() {
                        self.state.selected_agent_idx = first;
                    }
                    self.state.sem_log.log_human(
                        ts,
                        NODE_AGENT_FILTER_BASE + (i % 4) as u32,
                        "agent.filter",
                        f.label(),
                        "select",
                    );
                }
                Hit::AgentsRescan | Hit::McpProbe => {
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_AGENTS_RESCAN,
                        "agent.rescan",
                        "Agents",
                        "click",
                    );
                    self.apply_side_effect(
                        SemanticSideEffect::RescanAgents,
                        LogActor::Human,
                        client,
                    );
                }
                Hit::AgentRow(slot) => {
                    let filtered = self.state.filtered_agent_indices();
                    if let Some(&ag_idx) = filtered.get(self.state.agent_page * 6 + slot) {
                        self.state.selected_agent_idx = ag_idx;
                        let name = self.state.agents[ag_idx].id;
                        self.state.sem_log.log_human(
                            ts,
                            NODE_AGENT_ROW_BASE + slot as u32,
                            "agent.select",
                            name,
                            "row",
                        );
                    }
                }
                Hit::AgentPagePrev => {
                    self.state.agent_page = self.state.agent_page.saturating_sub(1);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_AGENT_PREV,
                        "agent.page",
                        "Agents",
                        &format!("page={}", self.state.agent_page),
                    );
                }
                Hit::AgentPageNext => {
                    let filtered = self.state.filtered_agent_indices();
                    if (self.state.agent_page + 1) * 6 < filtered.len() {
                        self.state.agent_page += 1;
                    }
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_AGENT_NEXT,
                        "agent.page",
                        "Agents",
                        &format!("page={}", self.state.agent_page),
                    );
                }
                Hit::AgentLaunch => self.launch_selected_agent(LogActor::Human, client),
                Hit::AgentCopyCmd => {
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_AGENT_COPY_CMD,
                        "agent.copy_cmd",
                        "Clipboard",
                        "click",
                    );
                    self.apply_side_effect(
                        SemanticSideEffect::CopyAgentInstallCmd,
                        LogActor::Human,
                        client,
                    );
                }
                Hit::McpRow(i) => {
                    if i < self.state.mcp_servers.len() {
                        self.state.selected_mcp_idx = i;
                        let name = self.state.mcp_servers[i].id;
                        self.state.sem_log.log_human(
                            ts,
                            NODE_MCP_ROW_BASE + i as u32,
                            "mcp.select",
                            name,
                            "row",
                        );
                    }
                }
                Hit::McpToggle => {
                    if let Some(srv) = self.state.mcp_servers.get_mut(self.state.selected_mcp_idx) {
                        srv.enabled = !srv.enabled;
                        let name = srv.name;
                        let en = srv.enabled;
                        let msg = format!(
                            "MCP server '{}' {}",
                            name,
                            if en { "enabled" } else { "disabled" }
                        );
                        self.state.set_status(msg, false);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_MCP_TOGGLE,
                            "mcp.toggle",
                            name,
                            if en { "on" } else { "off" },
                        );
                    }
                }
                Hit::ClearApiKey => {
                    self.state.clear_active_api_key();
                    self.state.sem_log.log_secret(
                        ts,
                        LogActor::Human,
                        NODE_BTN_CLEAR_KEY,
                        "api_key.clear",
                        self.state.active_provider.id(),
                    );
                }
                Hit::TimeoutDec => {
                    self.state.step_timeout(-1);
                    let v = format!("{}s", self.state.active_profile().timeout_sec);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_TIMEOUT_DEC,
                        "timeout.dec",
                        "HTTP Timeout",
                        &v,
                    );
                }
                Hit::TimeoutInc => {
                    self.state.step_timeout(1);
                    let v = format!("{}s", self.state.active_profile().timeout_sec);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_TIMEOUT_INC,
                        "timeout.inc",
                        "HTTP Timeout",
                        &v,
                    );
                }
                Hit::ToggleVerifyTls => {
                    let p = self.state.active_profile_mut();
                    p.verify_tls = !p.verify_tls;
                    let on = if p.verify_tls { "on" } else { "off" };
                    self.state
                        .sem_log
                        .log_human(ts, NODE_CHK_VERIFY_TLS, "tls.toggle", "Verify TLS", on);
                }
                Hit::TestEndpoint => self.run_test_endpoint(),
                Hit::ResetProvider => {
                    self.state.reset_active_provider();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_RESET_PROV,
                        "provider.reset",
                        self.state.active_provider.id(),
                        "defaults",
                    );
                }
                Hit::Input(f) => {
                    self.state.focus_field(f);
                    let nid = match f {
                        FocusField::ChatInput => NODE_INPUT_CHAT_PROMPT,
                        FocusField::RagQuery => NODE_INPUT_RAG_QUERY,
                        FocusField::ProviderUrl => NODE_INPUT_PROV_URL,
                        FocusField::ProviderModel => NODE_INPUT_PROV_MODEL,
                        FocusField::ProviderApiKey => NODE_INPUT_PROV_API_KEY,
                        FocusField::None => NID_APP_CTL,
                    };
                    if f == FocusField::ProviderApiKey {
                        self.state.sem_log.log_secret(
                            ts,
                            LogActor::Human,
                            nid,
                            "focus",
                            "API Key",
                        );
                    } else {
                        self.state.sem_log.log_human(ts, nid, "focus", "input", "click");
                    }
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32, client: &mut GuiClient) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let ts = now_ms();

            if ctrl {
                match vk {
                    0x31 => {
                        self.state.switch_tab(AppTab::Chat);
                        self.state
                            .sem_log
                            .log_human(ts, NODE_TAB_CHAT, "key.tab", "chat", "Ctrl+1");
                        return true;
                    }
                    0x32 => {
                        self.state.switch_tab(AppTab::Rag);
                        self.state
                            .sem_log
                            .log_human(ts, NODE_TAB_CHAT + 1, "key.tab", "rag", "Ctrl+2");
                        return true;
                    }
                    0x33 => {
                        self.state.switch_tab(AppTab::Agents);
                        self.state
                            .sem_log
                            .log_human(ts, NODE_TAB_CHAT + 2, "key.tab", "agents", "Ctrl+3");
                        return true;
                    }
                    0x34 => {
                        self.state.switch_tab(AppTab::Providers);
                        self.state
                            .sem_log
                            .log_human(ts, NODE_TAB_CHAT + 3, "key.tab", "providers", "Ctrl+4");
                        return true;
                    }
                    0x53 => {
                        self.apply_side_effect(
                            SemanticSideEffect::SaveWorkspace,
                            LogActor::Human,
                            client,
                        );
                        return true;
                    }
                    0x45 => {
                        self.apply_side_effect(
                            SemanticSideEffect::ExportJson,
                            LogActor::Human,
                            client,
                        );
                        return true;
                    }
                    0x4D => {
                        self.apply_side_effect(
                            SemanticSideEffect::ExportMd,
                            LogActor::Human,
                            client,
                        );
                        return true;
                    }
                    0x50 => {
                        self.apply_side_effect(
                            SemanticSideEffect::ExportPdf,
                            LogActor::Human,
                            client,
                        );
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
                        self.state
                            .sem_log
                            .log_human(ts, NID_APP_CTL, "key.copy", self.state.tab.id(), "Ctrl+C");
                        return true;
                    }
                    0x56 => {
                        if let Some(clip) = self.paste_text(client) {
                            let ok = self.state.paste_active(&clip);
                            if ok {
                                if self.state.focus == FocusField::ProviderApiKey {
                                    self.state.sem_log.log_secret(
                                        ts,
                                        LogActor::Human,
                                        NODE_INPUT_PROV_API_KEY,
                                        "api_key.paste",
                                        self.state.active_provider.id(),
                                    );
                                } else {
                                    self.state.sem_log.log_human(
                                        ts,
                                        NID_APP_CTL,
                                        "key.paste",
                                        self.state.tab.id(),
                                        "Ctrl+V",
                                    );
                                }
                            }
                            return ok;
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
                                self.run_live_send(LogActor::Human);
                            } else {
                                self.state.send_offline_message(None);
                                self.state.sem_log.log_human(
                                    ts,
                                    NODE_BTN_SEND_OFFLINE,
                                    "key.send",
                                    "Chat",
                                    "Enter",
                                );
                            }
                        }
                        AppTab::Rag => {
                            self.state.run_rag_search();
                            self.state
                                .sem_log
                                .log_human(ts, NODE_BTN_RAG_SEARCH, "key.search", "RAG", "Enter");
                        }
                        AppTab::Agents => self.launch_selected_agent(LogActor::Human, client),
                        AppTab::Providers => {
                            self.apply_side_effect(
                                SemanticSideEffect::SaveWorkspace,
                                LogActor::Human,
                                client,
                            );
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
                    self.state.sem_log.log_human(
                        ts,
                        NODE_DOC_CHAT_TRANSCRIPT,
                        "key.scroll",
                        "Chat Transcript",
                        "Up",
                    );
                    return true;
                }
                VK_DOWN if self.state.tab == AppTab::Chat => {
                    if !self.state.messages.is_empty() {
                        self.state.chat_scroll =
                            (self.state.chat_scroll + 1).min(self.state.messages.len() - 1);
                    }
                    self.state.sem_log.log_human(
                        ts,
                        NODE_DOC_CHAT_TRANSCRIPT,
                        "key.scroll",
                        "Chat Transcript",
                        "Down",
                    );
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
                        let _ = app.state.save_workspace_fs(&mut app.fs);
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
                        let ts_ms = now_ms();
                        let tree = semantic::build_semantic_tree(&app.state, &app.lay);
                        let mut log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("agenthub"),
                        );
                        let mut fx = SemanticSideEffect::None;
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts_ms,
                            Some(&tree),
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
                        let domain_log = core::mem::replace(&mut app.state.sem_log, log);
                        semantic::merge_semantic_log(&mut app.state.sem_log, &domain_log);
                        if handled {
                            app.apply_side_effect(fx, LogActor::Agent, &mut client);
                            redraw = true;
                        }
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = app.state.save_workspace_fs(&mut app.fs);
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input, &mut client);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = app.state.save_workspace_fs(&mut app.fs);
                                app.log_exit(&mut client, win.wid, "close_btn");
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
                                app.state.sem_log.log_human(
                                    now_ms(),
                                    NODE_DOC_CHAT_TRANSCRIPT,
                                    "wheel.scroll",
                                    "Chat Transcript",
                                    &format!("pos={}", app.state.chat_scroll),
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
                app.draw(&mut client, &mut win);
                let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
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
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::HubState::new();
        let lay = engine::Layout::compute();
        println!("{}", semantic::schema_json(&st, &lay));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::string::String;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, MAX_NODES, SCHEMA_JSON_MAX,
        ST_INTERACTIVE, ST_SECRET,
    };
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

    #[test]
    fn test_semantic_v3_commands_sliders_scroll_and_set_value_fallback() {
        let mut st = HubState::new();
        let lay = Layout::compute();

        // Validate v3 invariants across ALL 4 tabs
        for tab in AppTab::ALL {
            st.switch_tab(tab);
            let tree = semantic::build_semantic_tree(&st, &lay);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            let ctl = tree.find(semantic::NID_APP_CTL).expect("NID_APP_CTL");
            assert_eq!(ctl.role, Role::Command);
            assert_ne!(ctl.states & CAP_COMMAND, 0);
        }

        // Verify sliders expose Role::Slider + CAP_ADJUST
        st.switch_tab(AppTab::Chat);
        let chat_tree = semantic::build_semantic_tree(&st, &lay);
        let temp_node = chat_tree.find(semantic::NODE_LBL_TEMP_VAL).unwrap();
        assert_eq!(temp_node.role, Role::Slider);
        assert_ne!(temp_node.states & CAP_ADJUST, 0);
        let maxtok_node = chat_tree.find(semantic::NODE_LBL_MAXTOK_VAL).unwrap();
        assert_eq!(maxtok_node.role, Role::Slider);
        assert_ne!(maxtok_node.states & CAP_ADJUST, 0);

        // Slider Adjust & SetValue
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NODE_LBL_TEMP_VAL,
                SemanticAction::Adjust("+3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.temp_tenths, 10);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NODE_LBL_TEMP_VAL,
                SemanticAction::SetValue("0.4")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.temp_tenths, 4);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NODE_LBL_MAXTOK_VAL,
                SemanticAction::Adjust("inc")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.max_tokens, 2048);

        // Chat Scroll on Document
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NODE_DOC_CHAT_TRANSCRIPT,
                SemanticAction::Scroll("bottom")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.chat_scroll, st.messages.len() - 1);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NODE_DOC_CHAT_TRANSCRIPT,
                SemanticAction::Scroll("top")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.chat_scroll, 0);

        // NID_APP_CTL Command + SetValue fallback across all 4 tabs
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("provider openai")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_provider, ProviderKind::OpenAi);

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::SetValue("model gpt-4.1")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().model, "gpt-4.1");

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("temp 1.2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.temp_tenths, 12);

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("preset architect")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.preset, SystemPreset::Architect);

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("chat.send Hello semantic v3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("tab rag")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Rag);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("rag.search BYOK")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("tab agents")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Agents);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("agent.filter cli")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NODE_MCP_LIST_SCROLL,
                SemanticAction::Scroll("down")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_mcp_idx, 1);

        // Providers tab slider + commands
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("tab providers")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NODE_LBL_TIMEOUT_VAL,
                SemanticAction::Adjust("=12")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().timeout_sec, 12);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("provider.tls off")
            ),
            SemanticOutcome::Ok
        );
        assert!(!st.active_profile().verify_tls);

        // Side-effect commands + help, schema, status
        assert_eq!(
            semantic::handle_semantic_act_with_effect(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("save")
            ),
            (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace)
        );
        assert_eq!(
            semantic::handle_semantic_act_with_effect(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("export pdf")
            ),
            (SemanticOutcome::Ok, SemanticSideEffect::ExportPdf)
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("help")
            ),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("AgentHub Commands"));
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("schema")
            ),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("Schema v3"));
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::Command("status")
            ),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("AgentHub"));

        for bad in ["", "unknown_cmd", "tab bogus", "provider bogus", "export docx", "provider.url ftp://x"] {
            assert_eq!(
                semantic::handle_semantic_act(
                    &mut st,
                    semantic::NID_APP_CTL,
                    SemanticAction::Command(bad)
                ),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn test_semantic_logger_bounded_and_zero_leak_password_redaction() {
        let mut st = HubState::new();
        let lay = Layout::compute();
        assert!(!st.sem_log.is_empty());
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        // SetValue on NID_APP_CTL maps to Command and logs as LogKind::Cmd.
        st.switch_tab(AppTab::Providers);
        let tree = semantic::build_semantic_tree(&st, &lay);
        let mut logger = SemanticLogger::new("agenthub");
        let out = dispatch_action_logged(
            semantic::NID_APP_CTL,
            10,
            Some(SemanticAction::SetValue("provider openai")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "AgentHub Control");

        // Setting an opaque API key on NODE_INPUT_PROV_API_KEY MUST redact via Role::Password + ST_SECRET!
        let out_key = dispatch_action_logged(
            NODE_INPUT_PROV_API_KEY,
            11,
            Some(SemanticAction::SetValue("opaque-key-AGENTHUB777")),
            &mut logger,
            1100,
            Some(&tree),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out_key, SemanticOutcome::Ok);
        let last = logger.last().unwrap();
        assert!(last.sensitive);
        assert_eq!(last.detail, "[REDACTED]");
        assert!(!last.detail.contains("AGENTHUB777"));

        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn test_semantic_schema_json_valid_bounded_and_synced() {
        let st = HubState::new();
        let lay = Layout::compute();
        let json = semantic::schema_json(&st, &lay);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "agenthub schema_json exceeded 8 KiB: {}B",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"agenthub\""));
        for cmd in semantic::COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in agenthub/semantic.schema.json must match schema_json(&HubState::new(), &Layout::compute())"
        );
    }
}
