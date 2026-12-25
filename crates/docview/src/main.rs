//! DocView Reader — Native MIT-licensed FreeModOS PDF, Markdown & Text Document Reader.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod doc_parse;
mod engine;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{
        format,
        string::{String, ToString},
        vec::Vec,
    };
    use abi::{DirEntryEx, O_DIRECTORY, O_RDONLY};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
        VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        doc_parse::is_supported_doc_name,
        engine::{HitTarget, PendingIo, ReaderEngine, StatusKind, WIN_H, WIN_W, WIN_X, WIN_Y},
        semantic, ui,
    };

    const VK_F3: u16 = 0x72;
    const MAX_SCAN_ENTRIES: usize = 64;
    const MAX_FILE_READ_BYTES: usize = 2 * 1024 * 1024;

    fn scan_dir_docs(dir: &str, out: &mut Vec<(String, String, u64)>) {
        let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) else {
            return;
        };
        let mut ent = DirEntryEx::EMPTY;
        for _ in 0..128 {
            if out.len() >= MAX_SCAN_ENTRIES {
                break;
            }
            match syscall::readdir_ex(fd, &mut ent) {
                Ok(true) => {
                    if ent.is_dir != 0 {
                        continue;
                    }
                    if let Ok(name) = core::str::from_utf8(ent.name_bytes()) {
                        if is_supported_doc_name(name) {
                            let full_path = format!("{}/{}", dir.trim_end_matches('/'), name);
                            if !out.iter().any(|(_, p, _)| *p == full_path) {
                                out.push((name.to_string(), full_path, ent.size));
                            }
                        }
                    }
                }
                _ => break,
            }
        }
        let _ = syscall::close(fd);
    }

    fn discover_home_documents() -> Vec<(String, String, u64)> {
        let mut out = Vec::new();
        scan_dir_docs("/home", &mut out);
        scan_dir_docs("/home/Documents", &mut out);
        scan_dir_docs("/home/.appdata/pdfcraft", &mut out);
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    fn read_file_bounded(path: &str) -> Option<Vec<u8>> {
        if path.is_empty() || !path.starts_with('/') || path.contains("..") {
            return None;
        }
        let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            if out.len() >= MAX_FILE_READ_BYTES {
                break;
            }
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let take = n.min(MAX_FILE_READ_BYTES - out.len());
                    out.extend_from_slice(&buf[..take]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        Some(out)
    }

    struct App {
        eng: ReaderEngine,
        win_drag: Option<(i32, i32)>,
    }

    impl App {
        fn new(args: &[u8]) -> Self {
            let mut eng = ReaderEngine::new();
            let discovered = discover_home_documents();
            eng.refresh_home_files(&discovered);

            // Optional CLI path argument (e.g. opened from file association)
            if let Ok(arg_str) = core::str::from_utf8(args) {
                for tok in arg_str.split(|c: char| c.is_ascii_whitespace() || c == '\0') {
                    if tok.starts_with('/') && is_supported_doc_name(tok) {
                        if let Some(bytes) = read_file_bounded(tok) {
                            let name = tok.rsplit('/').next().unwrap_or(tok);
                            eng.load_bytes(name, tok, &bytes);
                            break;
                        }
                    }
                }
            }

            Self {
                eng,
                win_drag: None,
            }
        }

        fn execute_io(&mut self, op: PendingIo) {
            match op {
                PendingIo::RefreshFiles => {
                    let discovered = discover_home_documents();
                    let n = discovered.len();
                    self.eng.refresh_home_files(&discovered);
                    self.eng.set_status(
                        StatusKind::Success,
                        format!("Found {} document(s) in /home", n),
                    );
                }
                PendingIo::LoadFile { name, path } => {
                    if let Some(bytes) = read_file_bounded(&path) {
                        self.eng.load_bytes(&name, &path, &bytes);
                    } else {
                        self.eng.set_status(
                            StatusKind::Warning,
                            format!("Could not read {}", path),
                        );
                    }
                }
            }
        }

        fn hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            let lay = self.eng.layout();
            let remaining = self
                .eng
                .sidebar_item_count()
                .saturating_sub(self.eng.sidebar_scroll);
            lay.hit_test(x, y, self.eng.sidebar_open, self.eng.sidebar_tab, remaining)
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let alt = (mods & MOD_ALT) != 0;

            if alt {
                return false;
            }

            // Global Ctrl+F focuses search even if already focused
            if ctrl {
                if let Some(ch) = vk_to_ascii(vk, mods) {
                    if ch.to_ascii_lowercase() == b'f' {
                        self.eng.search_focused = true;
                        self.eng.set_status(StatusKind::Info, "Search focused");
                        return true;
                    }
                }
            }

            if vk == VK_F3 {
                return if shift {
                    self.eng.prev_search_hit()
                } else {
                    self.eng.next_search_hit()
                };
            }

            if self.eng.search_focused {
                match vk {
                    VK_ESCAPE => {
                        self.eng.search_focused = false;
                        return true;
                    }
                    VK_TAB => {
                        self.eng.search_focused = false;
                        return true;
                    }
                    VK_BACK => return self.eng.handle_search_char(0x7F),
                    VK_RETURN => {
                        return if shift {
                            self.eng.prev_search_hit()
                        } else {
                            self.eng.next_search_hit()
                        };
                    }
                    _ => {
                        if !ctrl {
                            if let Some(ch) = vk_to_ascii(vk, mods) {
                                return self.eng.handle_search_char(ch);
                            }
                        }
                        return false;
                    }
                }
            }

            match vk {
                VK_PRIOR | VK_LEFT => return self.eng.prev_page(),
                VK_NEXT | VK_RIGHT => return self.eng.next_page(),
                VK_UP => return self.eng.scroll_by(-36),
                VK_DOWN => return self.eng.scroll_by(36),
                VK_HOME => return self.eng.goto_page(0),
                VK_END => {
                    let last = self.eng.page_count().saturating_sub(1);
                    return self.eng.goto_page(last);
                }
                VK_ESCAPE => {
                    if !self.eng.search_query.is_empty() {
                        self.eng.set_search_query("");
                        self.eng.set_status(StatusKind::Info, "Search cleared");
                        return true;
                    }
                    return false;
                }
                VK_RETURN => {
                    return if shift {
                        self.eng.prev_search_hit()
                    } else {
                        self.eng.next_search_hit()
                    };
                }
                _ => {}
            }

            if let Some(ch) = vk_to_ascii(vk, mods) {
                let (changed, op) = self.eng.handle_shortcut_ascii(ch, ctrl);
                if let Some(io) = op {
                    self.execute_io(io);
                    return true;
                }
                return changed;
            }
            false
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, win.active, &self.eng);
            drop(surf);
            let _ = client.commit_full(win);
        }

        fn publish_semantic(
            &self,
            client: &mut GuiClient,
            win: &ShmWindow,
            semantic_hash: &mut u64,
        ) {
            semantic::build_semantic_tree(&self.eng).commit_if_changed(client, win, semantic_hash);
        }
    }

    pub fn main(args: &[u8]) -> i32 {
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
            "DocView Reader",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut app = App::new(args);
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win, &mut semantic_hash);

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
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::SemanticAct(act) => {
                        if app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, action| {
                                let (outcome, op) =
                                    semantic::handle_semantic_act(&mut app.eng, nid, action);
                                if let Some(io) = op {
                                    app.execute_io(io);
                                }
                                outcome
                            },
                        ) {
                            redraw = true;
                        }
                    }
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.eng.hover = None;
                            app.eng.pressed = None;
                            app.win_drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let target = app.hit(p.x, p.y);
                            app.eng.hover = target;
                            app.eng.pressed = target;
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.win_drag {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let h = app.hit(p.x, p.y);
                                if h != app.eng.hover {
                                    app.eng.hover = h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.win_drag = None;
                            if let Some(target) = app.eng.pressed.take() {
                                let release_hit = app.hit(p.x, p.y);
                                app.eng.hover = release_hit;
                                if release_hit == Some(target) {
                                    if let Some(op) = app.eng.handle_click(target) {
                                        app.execute_io(op);
                                    }
                                }
                                redraw = true;
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            let lay = app.eng.layout();
                            if app.eng.sidebar_open && lay.sidebar.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    redraw |= app.eng.scroll_sidebar(-2);
                                } else if p.wheel < 0 {
                                    redraw |= app.eng.scroll_sidebar(2);
                                }
                            } else if p.wheel > 0 {
                                redraw |= app.eng.scroll_by(-48);
                            } else if p.wheel < 0 {
                                redraw |= app.eng.scroll_by(48);
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
                app.publish_semantic(&mut client, &win, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                app.publish_semantic(&mut client, &win, &mut semantic_hash);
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
