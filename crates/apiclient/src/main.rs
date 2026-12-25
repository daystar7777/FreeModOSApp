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

    use gui_core::Font8x16;
    use uitk::{clipboard, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        build_curl_command, execute_mock_request, AppState, AuthKind, FocusField, RequestTab,
        ResponseTab, SidebarFilter,
    };
    use crate::layout::{self, HitTarget, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::{net_http, semantic, storage, ui};

    const VK_F5: u16 = 0x74;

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

        fn execute_send(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let (use_mock, resolved_url) = self.state.should_use_mock();
            if use_mock {
                let seq = self.state.mock_seq;
                self.state.mock_seq = self.state.mock_seq.saturating_add(1);
                let resp = execute_mock_request(self.state.current(), &resolved_url, self.state.env, seq);
                self.state.record_response(resolved_url, resp);
                return;
            }

            // Paint "Sending..." immediately so user sees live feedback before bounded 5s RPC
            self.state.sending = true;
            self.state.status_msg = format!("Sending {} {} ...", self.state.current().method.as_str(), resolved_url);
            self.draw(client, win);

            let resp = net_http::execute_http_request(self.state.current(), &resolved_url, self.state.env);
            self.state.sending = false;
            self.state.record_response(resolved_url, resp);
        }

        fn save_now(&mut self) {
            match storage::save_collections(&self.state.requests) {
                Ok(bytes) => {
                    self.state.dirty = false;
                    self.state.status_msg = format!(
                        "Saved {} requests ({bytes} B) to /home/.appdata/apiclient/collections.bru",
                        self.state.requests.len()
                    );
                }
                Err(e) => {
                    self.state.status_msg = format!("Save failed: {e}");
                }
            }
        }

        fn copy_to_clipboard(&mut self, text: &str, label: &str) {
            match clipboard::fs_set(clipboard::CF_UTF8, text.as_bytes()) {
                Ok(()) => {
                    self.state.status_msg = format!("Copied {label} ({} B) to clipboard", text.len());
                }
                Err(_) => {
                    self.state.status_msg = format!("Clipboard unavailable ({label})");
                }
            }
        }

        fn paste_from_clipboard(&mut self) -> bool {
            let Some(bytes) = clipboard::fs_get(clipboard::CF_UTF8) else {
                return false;
            };
            let text = String::from_utf8_lossy(&bytes);
            self.state.insert_str(&text)
        }

        fn handle_click(&mut self, target: HitTarget, client: &mut GuiClient, win: &mut ShmWindow) {
            match target {
                HitTarget::NewRequest => self.state.add_new_request(),
                HitTarget::FilterTab(i) => {
                    self.state.sidebar_filter = SidebarFilter::from_idx(i);
                    self.state.sidebar_scroll = 0;
                    if self.state.sidebar_filter == SidebarFilter::History && !self.state.history.is_empty() {
                        self.state.selected_history = Some(0);
                    } else {
                        self.state.selected_history = None;
                    }
                }
                HitTarget::SidebarItem(vis_i) => {
                    self.state.select_sidebar_visible(vis_i);
                }
                HitTarget::DuplicateRequest => self.state.duplicate_selected(),
                HitTarget::DeleteRequest => self.state.delete_selected(),
                HitTarget::SaveCollection => self.save_now(),
                HitTarget::CycleMethod => self.state.cycle_method(),
                HitTarget::UrlInput => {
                    self.state.focus = FocusField::Url;
                    self.state.cursor = self.state.current().url.len();
                }
                HitTarget::SendRequest => self.execute_send(client, win),
                HitTarget::ReqTab(i) => {
                    self.state.req_tab = RequestTab::from_idx(i);
                    self.state.kv_scroll = 0;
                    self.state.focus = FocusField::None;
                }
                HitTarget::CycleEnv => self.state.cycle_env(),
                HitTarget::KvAdd => self.state.kv_add_row(),
                HitTarget::KvToggle(vis_i) => {
                    let _ = self.state.kv_toggle_visible(vis_i);
                }
                HitTarget::KvKey(vis_i) => self.state.kv_focus_cell(vis_i, false),
                HitTarget::KvValue(vis_i) => self.state.kv_focus_cell(vis_i, true),
                HitTarget::KvDelete(vis_i) => {
                    let _ = self.state.kv_delete_visible(vis_i);
                }
                HitTarget::BodyFormat => self.state.format_body_json(),
                HitTarget::BodyMinify => self.state.minify_body_json(),
                HitTarget::BodyClear => self.state.clear_body(),
                HitTarget::BodyEditor => {
                    self.state.focus = FocusField::Body;
                    self.state.cursor = self.state.current().body.len();
                }
                HitTarget::AuthType(i) => {
                    self.state.set_auth_kind(AuthKind::from_idx(i));
                }
                HitTarget::AuthField1 => {
                    if self.state.current().auth.kind != AuthKind::None {
                        self.state.focus = FocusField::AuthPrimary;
                        self.state.cursor = self.state.current().auth.primary.len();
                    }
                }
                HitTarget::AuthField2 => {
                    if matches!(self.state.current().auth.kind, AuthKind::Basic | AuthKind::ApiKey) {
                        self.state.focus = FocusField::AuthSecondary;
                        self.state.cursor = self.state.current().auth.secondary.len();
                    }
                }
                HitTarget::CopyCurl => {
                    let cmd = build_curl_command(self.state.current(), self.state.env);
                    self.copy_to_clipboard(&cmd, "cURL");
                }
                HitTarget::RespTab(i) => {
                    self.state.resp_tab = ResponseTab::from_idx(i);
                    self.state.resp_scroll = 0;
                }
                HitTarget::CopyResponse => {
                    let text = self.current_response_copy_text();
                    self.copy_to_clipboard(&text, "response");
                }
                HitTarget::RespScrollUp => self.state.scroll_response(-3),
                HitTarget::RespScrollDown => self.state.scroll_response(3),
                HitTarget::RespBody => {
                    self.state.focus = FocusField::Response;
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
            // Returns (should_redraw, should_exit)
            if app_semantic::is_alt_f4(vk, mods) {
                return (false, true);
            }

            // Ctrl shortcuts
            if mods & MOD_CTRL != 0 {
                match vk {
                    VK_RETURN => {
                        self.execute_send(client, win);
                        return (true, false);
                    }
                    0x53 => {
                        // Ctrl+S: Save collections
                        self.save_now();
                        return (true, false);
                    }
                    0x4E => {
                        // Ctrl+N: New request
                        self.state.add_new_request();
                        return (true, false);
                    }
                    0x44 => {
                        // Ctrl+D: Duplicate request
                        self.state.duplicate_selected();
                        return (true, false);
                    }
                    0x46 | 0x4C => {
                        // Ctrl+F / Ctrl+L: Focus URL bar
                        self.state.focus = FocusField::Url;
                        self.state.cursor = self.state.current().url.len();
                        self.state.status_msg = String::from("Focused Request URL");
                        return (true, false);
                    }
                    0x43 => {
                        // Ctrl+C: Copy active field or response
                        if let Some(txt) = self.state.active_field_text() {
                            let s = String::from(txt);
                            self.copy_to_clipboard(&s, "field");
                        } else {
                            let s = self.current_response_copy_text();
                            self.copy_to_clipboard(&s, "response");
                        }
                        return (true, false);
                    }
                    0x56 => {
                        // Ctrl+V: Paste into active field
                        return (self.paste_from_clipboard(), false);
                    }
                    0x31..=0x35 => {
                        // Ctrl+1..5: switch request tab
                        self.state.req_tab = RequestTab::from_idx((vk - 0x31) as usize);
                        return (true, false);
                    }
                    _ => return (false, false),
                }
            }

            // Alt shortcuts
            if mods & MOD_ALT != 0 {
                match vk {
                    0x4D => {
                        // Alt+M: cycle HTTP method
                        self.state.cycle_method();
                        return (true, false);
                    }
                    0x45 => {
                        // Alt+E: cycle Environment
                        self.state.cycle_env();
                        return (true, false);
                    }
                    0x31..=0x34 => {
                        // Alt+1..4: switch response tab
                        self.state.resp_tab = ResponseTab::from_idx((vk - 0x31) as usize);
                        self.state.resp_scroll = 0;
                        return (true, false);
                    }
                    _ => return (false, false),
                }
            }

            if vk == VK_F5 {
                self.state.format_body_json();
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

            // Tab / Shift+Tab: full keyboard focus cycling across all active inputs & panes
            if vk == VK_TAB {
                self.state.cycle_focus((mods & MOD_SHIFT) != 0);
                return (true, false);
            }

            // Navigation & editing when a text field is focused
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
                            self.execute_send(client, win);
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
                                return (self.state.insert_char(b as char), false);
                            }
                        }
                        return (false, false);
                    }
                }
            }

            // Global list/response navigation when no text field is focused
            match vk {
                VK_UP => {
                    if self.state.focus == FocusField::Response {
                        self.state.scroll_response(-2);
                        (true, false)
                    } else {
                        (self.state.select_sidebar_step(-1), false)
                    }
                }
                VK_DOWN => {
                    if self.state.focus == FocusField::Response {
                        self.state.scroll_response(2);
                        (true, false)
                    } else {
                        (self.state.select_sidebar_step(1), false)
                    }
                }
                VK_PRIOR => {
                    self.state.scroll_response(-6);
                    (true, false)
                }
                VK_NEXT => {
                    self.state.scroll_response(6);
                    (true, false)
                }
                VK_RETURN => {
                    self.execute_send(client, win);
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
                        let mut effect = semantic::SemanticSideEffect::None;
                        let mutated = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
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
                        if mutated {
                            match effect {
                                semantic::SemanticSideEffect::None => {}
                                semantic::SemanticSideEffect::SendRequest => {
                                    rt.execute_send(&mut client, &mut win);
                                }
                                semantic::SemanticSideEffect::SaveCollection => {
                                    rt.save_now();
                                }
                                semantic::SemanticSideEffect::CopyCurl => {
                                    let cmd = build_curl_command(rt.state.current(), rt.state.env);
                                    rt.copy_to_clipboard(&cmd, "cURL");
                                }
                                semantic::SemanticSideEffect::CopyResponse => {
                                    let text = rt.current_response_copy_text();
                                    rt.copy_to_clipboard(&text, "response");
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
                            let step = if p.wheel > 0 { -2 } else { 2 };
                            if layout::SIDEBAR_LIST_RECT.contains_point(p.x, p.y) {
                                rt.state.scroll_sidebar(step);
                                redraw = true;
                            } else if layout::REQ_PANEL_RECT.contains_point(p.x, p.y) {
                                match rt.state.req_tab {
                                    RequestTab::Body => {
                                        rt.state.scroll_body(step);
                                        redraw = true;
                                    }
                                    RequestTab::Params | RequestTab::Headers => {
                                        rt.state.scroll_kv(if p.wheel > 0 { -1 } else { 1 });
                                        redraw = true;
                                    }
                                    _ => {}
                                }
                            } else if layout::RESP_PANEL_RECT.contains_point(p.x, p.y) {
                                rt.state.scroll_response(step);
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
