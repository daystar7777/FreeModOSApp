//! API Client — Native FreeModOS `uitk` HTTP/HTTPS REST Workbench inspired by Bruno.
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
mod net_http;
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
    use uitk::{clipboard, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        build_curl_command, execute_mock_request, is_sensitive_header_key, short_url_subtitle,
        AppState, AuthKind, FocusField, RequestTab, ResponseTab, SidebarFilter,
    };
    use crate::layout::{self, HitTarget, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::semantic::{
        self, NID_APP_CTL, NID_AUTH_NONE, NID_BTN_BODY_CLEAR, NID_BTN_BODY_FORMAT,
        NID_BTN_BODY_MINIFY, NID_BTN_CURL_COPY, NID_BTN_DEL, NID_BTN_DUP, NID_BTN_ENV,
        NID_BTN_KV_ADD, NID_BTN_METHOD, NID_BTN_NEW, NID_BTN_RESP_COPY, NID_BTN_RESP_SCROLL_DN,
        NID_BTN_RESP_SCROLL_UP, NID_BTN_SAVE, NID_BTN_SEND, NID_DOC_BODY, NID_DOC_RESPONSE,
        NID_FILTER_ALL, NID_INPUT_AUTH1, NID_INPUT_AUTH2, NID_INPUT_URL, NID_KV_LIST,
        NID_KV_ROW_BASE, NID_REQ_TAB_PARAMS, NID_RESP_TAB_PRETTY, NID_SIDEBAR_ITEM_BASE,
        NID_SIDEBAR_LIST,
    };
    use crate::{net_http, storage, ui};

    const VK_F5: u16 = 0x74;
    const COLLECTIONS_PATH: &str = "/home/.appdata/apiclient/collections.bru";

    #[inline]
    fn now_ms() -> u64 {
        userlib::syscall::clock_ns() / 1_000_000
    }

    struct Runtime {
        state: AppState,
        hover: Option<HitTarget>,
        pressed: Option<HitTarget>,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl Runtime {
        fn new(win_x: i32, win_y: i32) -> Self {
            let loaded = storage::load_collections();
            let mut state = AppState::new(loaded);
            if state.requests.is_empty() {
                state = AppState::new(None);
            }
            Self {
                state,
                hover: None,
                pressed: None,
                drag: None,
                font: Font8x16::embedded(),
                semantic_hash: 0,
                last_win_pos: (win_x, win_y),
            }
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
                "apiclient",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
            self.last_win_pos = (win.x, win.y);
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, &self.font, win.active, &self.state, self.hover);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn current_response_copy_text(&self) -> String {
            match self.state.resp_tab {
                ResponseTab::Pretty => self.state.active_response().pretty_body.clone(),
                ResponseTab::Raw => self.state.active_response().raw_body.clone(),
                ResponseTab::Headers => self.state.response_display_lines().join("\n"),
                ResponseTab::Wire => self.state.active_response().wire_trace.clone(),
            }
        }

        fn current_hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            let sb_total = self.state.visible_sidebar_indices().len();
            let sb_vis = sb_total.saturating_sub(self.state.sidebar_scroll);
            let kv_total = self.state.kv_rows().len();
            let kv_vis = kv_total.saturating_sub(self.state.kv_scroll);
            layout::hit_test(x, y, self.state.req_tab.to_idx(), sb_vis, kv_vis)
        }

        fn is_focus_secret(&self) -> bool {
            match self.state.focus {
                FocusField::AuthPrimary => {
                    matches!(self.state.current().auth.kind, AuthKind::Bearer | AuthKind::ApiKey)
                }
                FocusField::AuthSecondary => self.state.current().auth.kind == AuthKind::Basic,
                FocusField::KvValue(idx) if self.state.req_tab == RequestTab::Headers => self
                    .state
                    .current()
                    .headers
                    .get(idx)
                    .is_some_and(|h| is_sensitive_header_key(&h.key)),
                _ => false,
            }
        }

        fn execute_send(&mut self, client: &mut GuiClient, win: &mut ShmWindow, actor: LogActor) {
            let ts = now_ms();
            let method = self.state.current().method.as_str();
            let (use_mock, resolved_url) = self.state.should_use_mock();
            let safe_target = short_url_subtitle(&resolved_url);
            if use_mock {
                let seq = self.state.mock_seq;
                self.state.mock_seq = self.state.mock_seq.saturating_add(1);
                let resp = execute_mock_request(self.state.current(), &resolved_url, self.state.env, seq);
                let st = resp.status;
                let ms = resp.elapsed_ms;
                self.state.record_response(resolved_url, resp);
                self.state.sem_log.log_net(
                    ts,
                    "http.mock",
                    method,
                    &format!("{safe_target} -> {st} ({ms}ms)"),
                );
                let _ = actor;
                return;
            }

            // Paint "Sending..." immediately so user sees live feedback before bounded 5s RPC
            self.state.sending = true;
            self.state.status_msg = format!("Sending {} {} ...", method, resolved_url);
            self.draw(client, win);

            let resp = net_http::execute_http_request(self.state.current(), &resolved_url, self.state.env);
            let st = resp.status;
            let ms = resp.elapsed_ms;
            let reason = resp.reason.clone();
            self.state.sending = false;
            self.state.record_response(resolved_url, resp);
            if st == 0 || st >= 400 {
                self.state.sem_log.log_error(
                    now_ms(),
                    NID_BTN_SEND,
                    "http.send",
                    method,
                    &format!("{safe_target} -> {st} {reason} ({ms}ms)"),
                );
            } else {
                self.state.sem_log.log_net(
                    now_ms(),
                    "http.send",
                    method,
                    &format!("{safe_target} -> {st} ({ms}ms)"),
                );
            }
        }

        fn save_now(&mut self, actor: LogActor) {
            let ts = now_ms();
            match storage::save_collections(&self.state.requests) {
                Ok(bytes) => {
                    self.state.dirty = false;
                    self.state.status_msg = format!(
                        "Saved {} requests ({bytes} B) to {COLLECTIONS_PATH}",
                        self.state.requests.len()
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "collection.save",
                        COLLECTIONS_PATH,
                        &format!("{} reqs {}B", self.state.requests.len(), bytes),
                    );
                }
                Err(e) => {
                    self.state.status_msg = format!("Save failed: {e}");
                    self.state.sem_log.log_error(
                        ts,
                        NID_BTN_SAVE,
                        "collection.save",
                        COLLECTIONS_PATH,
                        e,
                    );
                }
            }
        }

        fn copy_to_clipboard(
            &mut self,
            node_id: u32,
            text: &str,
            label: &str,
            sensitive: bool,
            actor: LogActor,
        ) {
            let ts = now_ms();
            match clipboard::fs_set(clipboard::CF_UTF8, text.as_bytes()) {
                Ok(()) => {
                    self.state.status_msg = format!("Copied {label} ({} B) to clipboard", text.len());
                    if sensitive {
                        self.state.sem_log.log_secret(
                            ts,
                            actor,
                            node_id,
                            "clipboard.copy",
                            label,
                        );
                    } else {
                        self.state.sem_log.log_human(
                            ts,
                            node_id,
                            "clipboard.copy",
                            label,
                            &format!("{}B", text.len()),
                        );
                    }
                }
                Err(_) => {
                    self.state.status_msg = format!("Clipboard unavailable ({label})");
                    self.state.sem_log.log_error(
                        ts,
                        node_id,
                        "clipboard.copy",
                        label,
                        "clipboard unavailable",
                    );
                }
            }
        }

        fn paste_from_clipboard(&mut self) -> bool {
            let Some(bytes) = clipboard::fs_get(clipboard::CF_UTF8) else {
                return false;
            };
            let text = String::from_utf8_lossy(&bytes);
            let changed = self.state.insert_str(&text);
            if changed {
                let ts = now_ms();
                if self.is_focus_secret() {
                    self.state.sem_log.log_secret(
                        ts,
                        LogActor::Human,
                        NID_INPUT_AUTH1,
                        "clipboard.paste",
                        "Secret Field",
                    );
                } else {
                    self.state.sem_log.log_human(
                        ts,
                        NID_INPUT_URL,
                        "clipboard.paste",
                        "input",
                        &format!("{}B", text.len()),
                    );
                }
            }
            changed
        }

        fn handle_click(&mut self, target: HitTarget, client: &mut GuiClient, win: &mut ShmWindow) {
            let ts = now_ms();
            match target {
                HitTarget::NewRequest => {
                    self.state.add_new_request();
                    self.state.sem_log.log_human(
                        ts,
                        NID_BTN_NEW,
                        "request.new",
                        &self.state.current().name.clone(),
                        "created",
                    );
                }
                HitTarget::FilterTab(i) => {
                    self.state.sidebar_filter = SidebarFilter::from_idx(i);
                    self.state.sidebar_scroll = 0;
                    if self.state.sidebar_filter == SidebarFilter::History && !self.state.history.is_empty() {
                        self.state.selected_history = Some(0);
                    } else {
                        self.state.selected_history = None;
                    }
                    let lbl = match self.state.sidebar_filter {
                        SidebarFilter::All => "all",
                        SidebarFilter::Saved => "saved",
                        SidebarFilter::History => "history",
                    };
                    self.state.sem_log.log_human(
                        ts,
                        NID_FILTER_ALL + i as u32,
                        "filter",
                        lbl,
                        "selected",
                    );
                }
                HitTarget::SidebarItem(vis_i) => {
                    if self.state.select_sidebar_visible(vis_i) {
                        let name = self.state.current().name.clone();
                        self.state.sem_log.log_human(
                            ts,
                            NID_SIDEBAR_ITEM_BASE + vis_i as u32,
                            "request.select",
                            &name,
                            "clicked",
                        );
                    }
                }
                HitTarget::DuplicateRequest => {
                    self.state.duplicate_selected();
                    let name = self.state.current().name.clone();
                    self.state
                        .sem_log
                        .log_human(ts, NID_BTN_DUP, "request.dup", &name, "duplicated");
                }
                HitTarget::DeleteRequest => {
                    let prev_len = self.state.requests.len();
                    self.state.delete_selected();
                    if self.state.requests.len() < prev_len {
                        self.state.sem_log.log_human(
                            ts,
                            NID_BTN_DEL,
                            "request.del",
                            "collection",
                            &format!("remaining={}", self.state.requests.len()),
                        );
                    }
                }
                HitTarget::SaveCollection => self.save_now(LogActor::Human),
                HitTarget::CycleMethod => {
                    self.state.cycle_method();
                    let m = self.state.current().method.as_str();
                    self.state
                        .sem_log
                        .log_human(ts, NID_BTN_METHOD, "method", m, "cycled");
                }
                HitTarget::UrlInput => {
                    self.state.focus = FocusField::Url;
                    self.state.cursor = self.state.current().url.len();
                    self.state
                        .sem_log
                        .log_human(ts, NID_INPUT_URL, "focus", "Request URL", "editing");
                }
                HitTarget::SendRequest => self.execute_send(client, win, LogActor::Human),
                HitTarget::ReqTab(i) => {
                    self.state.req_tab = RequestTab::from_idx(i);
                    self.state.kv_scroll = 0;
                    self.state.focus = FocusField::None;
                    let tab_name = match self.state.req_tab {
                        RequestTab::Params => "params",
                        RequestTab::Headers => "headers",
                        RequestTab::Body => "body",
                        RequestTab::Auth => "auth",
                        RequestTab::Curl => "curl",
                    };
                    self.state.sem_log.log_human(
                        ts,
                        NID_REQ_TAB_PARAMS + i as u32,
                        "tab",
                        tab_name,
                        "selected",
                    );
                }
                HitTarget::CycleEnv => {
                    self.state.cycle_env();
                    let env_name = self.state.env.name();
                    self.state
                        .sem_log
                        .log_human(ts, NID_BTN_ENV, "env", env_name, "cycled");
                }
                HitTarget::KvAdd => {
                    self.state.kv_add_row();
                    self.state
                        .sem_log
                        .log_human(ts, NID_BTN_KV_ADD, "kv.add", "table", "added row");
                }
                HitTarget::KvToggle(vis_i) => {
                    if self.state.kv_toggle_visible(vis_i) {
                        self.state.sem_log.log_human(
                            ts,
                            NID_KV_ROW_BASE + (vis_i as u32) * 4,
                            "kv.toggle",
                            "row",
                            &format!("vis={vis_i}"),
                        );
                    }
                }
                HitTarget::KvKey(vis_i) => {
                    self.state.kv_focus_cell(vis_i, false);
                    self.state.sem_log.log_human(
                        ts,
                        NID_KV_ROW_BASE + (vis_i as u32) * 4 + 1,
                        "focus",
                        "kv_key",
                        &format!("vis={vis_i}"),
                    );
                }
                HitTarget::KvValue(vis_i) => {
                    self.state.kv_focus_cell(vis_i, true);
                    let nid = NID_KV_ROW_BASE + (vis_i as u32) * 4 + 2;
                    if self.is_focus_secret() {
                        self.state
                            .sem_log
                            .log_secret(ts, LogActor::Human, nid, "focus", "Sensitive Header");
                    } else {
                        self.state.sem_log.log_human(
                            ts,
                            nid,
                            "focus",
                            "kv_val",
                            &format!("vis={vis_i}"),
                        );
                    }
                }
                HitTarget::KvDelete(vis_i) => {
                    if self.state.kv_delete_visible(vis_i) {
                        self.state.sem_log.log_human(
                            ts,
                            NID_KV_ROW_BASE + (vis_i as u32) * 4 + 3,
                            "kv.delete",
                            "row",
                            &format!("vis={vis_i}"),
                        );
                    }
                }
                HitTarget::BodyFormat => {
                    self.state.format_body_json();
                    self.state.sem_log.log_human(
                        ts,
                        NID_BTN_BODY_FORMAT,
                        "body.format",
                        "Request JSON Body",
                        "formatted",
                    );
                }
                HitTarget::BodyMinify => {
                    self.state.minify_body_json();
                    self.state.sem_log.log_human(
                        ts,
                        NID_BTN_BODY_MINIFY,
                        "body.minify",
                        "Request JSON Body",
                        "minified",
                    );
                }
                HitTarget::BodyClear => {
                    self.state.clear_body();
                    self.state.sem_log.log_human(
                        ts,
                        NID_BTN_BODY_CLEAR,
                        "body.clear",
                        "Request JSON Body",
                        "cleared",
                    );
                }
                HitTarget::BodyEditor => {
                    self.state.focus = FocusField::Body;
                    self.state.cursor = self.state.current().body.len();
                    self.state
                        .sem_log
                        .log_human(ts, NID_DOC_BODY, "focus", "Request JSON Body", "editing");
                }
                HitTarget::AuthType(i) => {
                    let kind = AuthKind::from_idx(i);
                    self.state.set_auth_kind(kind);
                    self.state.sem_log.log_human(
                        ts,
                        NID_AUTH_NONE + i as u32,
                        "auth.mode",
                        kind.label(),
                        "selected",
                    );
                }
                HitTarget::AuthField1 => {
                    if self.state.current().auth.kind != AuthKind::None {
                        self.state.focus = FocusField::AuthPrimary;
                        self.state.cursor = self.state.current().auth.primary.len();
                        if self.is_focus_secret() {
                            self.state.sem_log.log_secret(
                                ts,
                                LogActor::Human,
                                NID_INPUT_AUTH1,
                                "focus",
                                "Auth Secret",
                            );
                        } else {
                            self.state.sem_log.log_human(
                                ts,
                                NID_INPUT_AUTH1,
                                "focus",
                                "Auth Username",
                                "editing",
                            );
                        }
                    }
                }
                HitTarget::AuthField2 => {
                    if matches!(self.state.current().auth.kind, AuthKind::Basic | AuthKind::ApiKey) {
                        self.state.focus = FocusField::AuthSecondary;
                        self.state.cursor = self.state.current().auth.secondary.len();
                        if self.is_focus_secret() {
                            self.state.sem_log.log_secret(
                                ts,
                                LogActor::Human,
                                NID_INPUT_AUTH2,
                                "focus",
                                "Basic Password",
                            );
                        } else {
                            self.state.sem_log.log_human(
                                ts,
                                NID_INPUT_AUTH2,
                                "focus",
                                "API Key Header",
                                "editing",
                            );
                        }
                    }
                }
                HitTarget::CopyCurl => {
                    let cmd = build_curl_command(self.state.current(), self.state.env);
                    let sensitive = self.state.current().auth.kind != AuthKind::None;
                    self.copy_to_clipboard(NID_BTN_CURL_COPY, &cmd, "cURL", sensitive, LogActor::Human);
                }
                HitTarget::RespTab(i) => {
                    self.state.resp_tab = ResponseTab::from_idx(i);
                    self.state.resp_scroll = 0;
                    let tab_name = match self.state.resp_tab {
                        ResponseTab::Pretty => "pretty",
                        ResponseTab::Raw => "raw",
                        ResponseTab::Headers => "headers",
                        ResponseTab::Wire => "wire",
                    };
                    self.state.sem_log.log_human(
                        ts,
                        NID_RESP_TAB_PRETTY + i as u32,
                        "resp.tab",
                        tab_name,
                        "selected",
                    );
                }
                HitTarget::CopyResponse => {
                    let text = self.current_response_copy_text();
                    let sensitive = matches!(self.state.resp_tab, ResponseTab::Headers | ResponseTab::Wire);
                    self.copy_to_clipboard(NID_BTN_RESP_COPY, &text, "response", sensitive, LogActor::Human);
                }
                HitTarget::RespScrollUp => {
                    self.state.scroll_response(-3);
                    self.state.sem_log.log_human(
                        ts,
                        NID_BTN_RESP_SCROLL_UP,
                        "scroll",
                        "Response",
                        &format!("offset={}", self.state.resp_scroll),
                    );
                }
                HitTarget::RespScrollDown => {
                    self.state.scroll_response(3);
                    self.state.sem_log.log_human(
                        ts,
                        NID_BTN_RESP_SCROLL_DN,
                        "scroll",
                        "Response",
                        &format!("offset={}", self.state.resp_scroll),
                    );
                }
                HitTarget::RespBody => {
                    self.state.focus = FocusField::Response;
                    self.state.sem_log.log_human(
                        ts,
                        NID_DOC_RESPONSE,
                        "focus",
                        "Response Viewer",
                        "focused",
                    );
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
            let ts = now_ms();
            if app_semantic::is_alt_f4(vk, mods) {
                return (false, true);
            }

            // Ctrl shortcuts
            if mods & MOD_CTRL != 0 {
                match vk {
                    VK_RETURN => {
                        self.execute_send(client, win, LogActor::Human);
                        return (true, false);
                    }
                    0x53 => {
                        self.save_now(LogActor::Human);
                        return (true, false);
                    }
                    0x4E => {
                        self.state.add_new_request();
                        self.state.sem_log.log_human(ts, NID_BTN_NEW, "shortcut", "Ctrl+N", "new request");
                        return (true, false);
                    }
                    0x44 => {
                        self.state.duplicate_selected();
                        self.state.sem_log.log_human(ts, NID_BTN_DUP, "shortcut", "Ctrl+D", "duplicate");
                        return (true, false);
                    }
                    0x46 | 0x4C => {
                        self.state.focus = FocusField::Url;
                        self.state.cursor = self.state.current().url.len();
                        self.state.status_msg = String::from("Focused Request URL");
                        self.state.sem_log.log_human(ts, NID_INPUT_URL, "shortcut", "Ctrl+L", "focus url");
                        return (true, false);
                    }
                    0x43 => {
                        if let Some(txt) = self.state.active_field_text() {
                            let s = String::from(txt);
                            let sec = self.is_focus_secret();
                            self.copy_to_clipboard(NID_INPUT_URL, &s, "field", sec, LogActor::Human);
                        } else {
                            let s = self.current_response_copy_text();
                            let sec = matches!(self.state.resp_tab, ResponseTab::Headers | ResponseTab::Wire);
                            self.copy_to_clipboard(NID_BTN_RESP_COPY, &s, "response", sec, LogActor::Human);
                        }
                        return (true, false);
                    }
                    0x56 => {
                        return (self.paste_from_clipboard(), false);
                    }
                    0x31..=0x35 => {
                        let idx = (vk - 0x31) as usize;
                        self.state.req_tab = RequestTab::from_idx(idx);
                        self.state.sem_log.log_human(
                            ts,
                            NID_REQ_TAB_PARAMS + idx as u32,
                            "shortcut",
                            "req_tab",
                            &format!("idx={idx}"),
                        );
                        return (true, false);
                    }
                    _ => return (false, false),
                }
            }

            // Alt shortcuts
            if mods & MOD_ALT != 0 {
                match vk {
                    0x4D => {
                        self.state.cycle_method();
                        let m = self.state.current().method.as_str();
                        self.state.sem_log.log_human(ts, NID_BTN_METHOD, "shortcut", "Alt+M", m);
                        return (true, false);
                    }
                    0x45 => {
                        self.state.cycle_env();
                        let e = self.state.env.name();
                        self.state.sem_log.log_human(ts, NID_BTN_ENV, "shortcut", "Alt+E", e);
                        return (true, false);
                    }
                    0x31..=0x34 => {
                        let idx = (vk - 0x31) as usize;
                        self.state.resp_tab = ResponseTab::from_idx(idx);
                        self.state.resp_scroll = 0;
                        self.state.sem_log.log_human(
                            ts,
                            NID_RESP_TAB_PRETTY + idx as u32,
                            "shortcut",
                            "resp_tab",
                            &format!("idx={idx}"),
                        );
                        return (true, false);
                    }
                    _ => return (false, false),
                }
            }

            if vk == VK_F5 {
                self.state.format_body_json();
                self.state.sem_log.log_human(ts, NID_BTN_BODY_FORMAT, "shortcut", "F5", "format json");
                return (true, false);
            }

            if vk == VK_ESCAPE {
                if self.state.focus != FocusField::None {
                    self.state.focus = FocusField::None;
                    self.state.status_msg = String::from("Cleared input focus");
                    return (true, false);
                }
                return (false, false);
            }

            if vk == VK_TAB {
                self.state.cycle_focus((mods & MOD_SHIFT) != 0);
                return (true, false);
            }

            if self.state.active_field_text().is_some() {
                match vk {
                    VK_BACK => return (self.state.backspace(), false),
                    VK_DELETE => return (self.state.delete_forward(), false),
                    VK_LEFT => return (self.state.move_cursor_left(), false),
                    VK_RIGHT => return (self.state.move_cursor_right(), false),
                    VK_HOME => return (self.state.move_cursor_home(), false),
                    VK_END => return (self.state.move_cursor_end(), false),
                    VK_UP if self.state.focus == FocusField::Body => {
                        self.state.scroll_body(-1);
                        return (true, false);
                    }
                    VK_DOWN if self.state.focus == FocusField::Body => {
                        self.state.scroll_body(1);
                        return (true, false);
                    }
                    VK_RETURN => {
                        if self.state.focus == FocusField::Url {
                            self.execute_send(client, win, LogActor::Human);
                            return (true, false);
                        } else if self.state.focus == FocusField::Body {
                            return (self.state.insert_char('\n'), false);
                        } else {
                            return (self.state.advance_field_on_enter(), false);
                        }
                    }
                    _ => {
                        if let Some(b) = vk_to_ascii(vk, mods) {
                            if (0x20..=0x7E).contains(&b) {
                                let ok = self.state.insert_char(b as char);
                                if ok && self.is_focus_secret() {
                                    self.state.sem_log.log_secret(
                                        ts,
                                        LogActor::Human,
                                        NID_INPUT_AUTH1,
                                        "key.secret",
                                        "Secret Field",
                                    );
                                }
                                return (ok, false);
                            }
                        }
                        return (false, false);
                    }
                }
            }

            match vk {
                VK_UP => {
                    if self.state.focus == FocusField::Response {
                        self.state.scroll_response(-2);
                        self.state.sem_log.log_human(
                            ts,
                            NID_DOC_RESPONSE,
                            "scroll",
                            "Response",
                            &format!("offset={}", self.state.resp_scroll),
                        );
                        (true, false)
                    } else {
                        let moved = self.state.select_sidebar_step(-1);
                        if moved {
                            let name = self.state.current().name.clone();
                            self.state
                                .sem_log
                                .log_human(ts, NID_SIDEBAR_LIST, "select", &name, "up");
                        }
                        (moved, false)
                    }
                }
                VK_DOWN => {
                    if self.state.focus == FocusField::Response {
                        self.state.scroll_response(2);
                        self.state.sem_log.log_human(
                            ts,
                            NID_DOC_RESPONSE,
                            "scroll",
                            "Response",
                            &format!("offset={}", self.state.resp_scroll),
                        );
                        (true, false)
                    } else {
                        let moved = self.state.select_sidebar_step(1);
                        if moved {
                            let name = self.state.current().name.clone();
                            self.state
                                .sem_log
                                .log_human(ts, NID_SIDEBAR_LIST, "select", &name, "down");
                        }
                        (moved, false)
                    }
                }
                VK_PRIOR => {
                    self.state.scroll_response(-6);
                    self.state.sem_log.log_human(
                        ts,
                        NID_DOC_RESPONSE,
                        "scroll",
                        "Response",
                        &format!("page_up offset={}", self.state.resp_scroll),
                    );
                    (true, false)
                }
                VK_NEXT => {
                    self.state.scroll_response(6);
                    self.state.sem_log.log_human(
                        ts,
                        NID_DOC_RESPONSE,
                        "scroll",
                        "Response",
                        &format!("page_down offset={}", self.state.resp_scroll),
                    );
                    (true, false)
                }
                VK_RETURN => {
                    self.execute_send(client, win, LogActor::Human);
                    (true, false)
                }
                _ => (false, false),
            }
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };

        // Allow compositor theme handshake to settle and let launching terminal flush cleanly
        // before mapping the top-level window.
        let ready_ns = userlib::syscall::clock_ns().saturating_add(1_800_000_000);
        while userlib::syscall::clock_ns() < ready_ns {
            for ev in client.drain_events() {
                if matches!(ev, UiEvent::Disconnected) {
                    return 0;
                }
            }
            client.maybe_send_idle_ack(false);
            let rem = ready_ns.saturating_sub(userlib::syscall::clock_ns());
            if rem == 0 {
                break;
            }
            let _ = client.wait_next(&[], rem.min(200_000_000));
        }

        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIDTH, HEIGHT, WS_VISIBLE, 0, "API Client")
        else {
            return 2;
        };

        let mut rt = Runtime::new(win.x, win.y);
        rt.draw(&mut client, &mut win);
        let _ = rt.state.sem_log.flush_to_os(&mut client, win.wid);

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
                        if rt.state.dirty {
                            let _ = storage::save_collections(&rt.state.requests);
                        }
                        rt.log_exit(&mut client, win.wid, "close_request");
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
                        let ts = now_ms();
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let tree_snap =
                            semantic::build_semantic_tree_for_dispatch(&rt.state, act.node_id, arg_str);
                        let act_id = act.act_id;
                        let mut effect = semantic::SemanticSideEffect::None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut rt.state.sem_log,
                            SemanticLogger::new("apiclient"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&tree_snap),
                            |nid, action| {
                                let (outcome, eff) = semantic::handle_semantic_act_with_effect(
                                    &mut rt.state,
                                    nid,
                                    action,
                                );
                                effect = eff;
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
                        if mutated {
                            match effect {
                                semantic::SemanticSideEffect::None => {}
                                semantic::SemanticSideEffect::SendRequest => {
                                    rt.execute_send(&mut client, &mut win, LogActor::Agent);
                                }
                                semantic::SemanticSideEffect::SaveCollection => {
                                    rt.save_now(LogActor::Agent);
                                }
                                semantic::SemanticSideEffect::CopyCurl => {
                                    let cmd = build_curl_command(rt.state.current(), rt.state.env);
                                    let sensitive = rt.state.current().auth.kind != AuthKind::None;
                                    rt.copy_to_clipboard(
                                        NID_BTN_CURL_COPY,
                                        &cmd,
                                        "cURL",
                                        sensitive,
                                        LogActor::Agent,
                                    );
                                }
                                semantic::SemanticSideEffect::CopyResponse => {
                                    let text = rt.current_response_copy_text();
                                    let sensitive = matches!(
                                        rt.state.resp_tab,
                                        ResponseTab::Headers | ResponseTab::Wire
                                    );
                                    rt.copy_to_clipboard(
                                        NID_BTN_RESP_COPY,
                                        &text,
                                        "response",
                                        sensitive,
                                        LogActor::Agent,
                                    );
                                }
                            }
                            if rt.state.dirty {
                                if storage::save_collections(&rt.state.requests).is_ok() {
                                    rt.state.dirty = false;
                                }
                            }
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        let (r, exit) = rt.handle_key(k.vk, k.modifiers, &mut client, &mut win);
                        if exit {
                            if rt.state.dirty {
                                let _ = storage::save_collections(&rt.state.requests);
                            }
                            rt.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= r;
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if rt.state.dirty {
                                    let _ = storage::save_collections(&rt.state.requests);
                                }
                                rt.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let target = rt.current_hit(p.x, p.y);
                            rt.hover = target;
                            rt.pressed = target;
                            if target.is_none() && win.is_in_titlebar(p.x, p.y) {
                                rt.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = rt.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hov = rt.current_hit(p.x, p.y);
                                if rt.hover != hov {
                                    rt.hover = hov;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = rt.pressed.take() {
                                let cur = rt.current_hit(p.x, p.y);
                                rt.hover = cur;
                                if cur == Some(target) {
                                    rt.handle_click(target, &mut client, &mut win);
                                }
                                redraw = true;
                            }
                            rt.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            let step = if p.wheel > 0 { -2 } else { 2 };
                            if layout::SIDEBAR_LIST_RECT.contains_point(p.x, p.y) {
                                rt.state.scroll_sidebar(step);
                                rt.state.sem_log.log_human(
                                    ts,
                                    NID_SIDEBAR_LIST,
                                    "wheel.scroll",
                                    "Collections List",
                                    &format!("offset={}", rt.state.sidebar_scroll),
                                );
                                redraw = true;
                            } else if layout::REQ_PANEL_RECT.contains_point(p.x, p.y) {
                                match rt.state.req_tab {
                                    RequestTab::Body => {
                                        rt.state.scroll_body(step);
                                        rt.state.sem_log.log_human(
                                            ts,
                                            NID_DOC_BODY,
                                            "wheel.scroll",
                                            "Request JSON Body",
                                            &format!("offset={}", rt.state.body_scroll),
                                        );
                                        redraw = true;
                                    }
                                    RequestTab::Params | RequestTab::Headers => {
                                        rt.state.scroll_kv(if p.wheel > 0 { -1 } else { 1 });
                                        rt.state.sem_log.log_human(
                                            ts,
                                            NID_KV_LIST,
                                            "wheel.scroll",
                                            "KV Table",
                                            &format!("offset={}", rt.state.kv_scroll),
                                        );
                                        redraw = true;
                                    }
                                    _ => {}
                                }
                            } else if layout::RESP_PANEL_RECT.contains_point(p.x, p.y) {
                                rt.state.scroll_response(step);
                                rt.state.sem_log.log_human(
                                    ts,
                                    NID_DOC_RESPONSE,
                                    "wheel.scroll",
                                    "Response Viewer",
                                    &format!("offset={}", rt.state.resp_scroll),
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
            } else if (win.x, win.y) != rt.last_win_pos {
                rt.publish_semantic(&mut client, &win);
            }
            let _ = rt.state.sem_log.flush_to_os(&mut client, win.wid);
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
        let state = engine::AppState::new(None);
        println!("{}", semantic::schema_json(&state));
    }
}
