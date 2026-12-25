//! ArcBox Archive Manager — 100% original MIT-licensed native FreeModOS `uitk` Rust app.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod archive;
mod engine;
mod semantic;
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String, vec::Vec};

    use abi::{DirEntryEx, Errno, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::{errno_name, io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_END,
        VK_ESCAPE, VK_F1, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_UP, WS_VISIBLE,
    };

    const VK_F5: u16 = VK_F1 + 4;

    use crate::{
        engine::{ArcBoxEngine, DiskFile, FsBackend, PreviewTab, SourceKind, StatusKind},
        semantic,
        ui::{
            paint, AppLayout, HitTarget, ToolbarBtn, HEIGHT, VISIBLE_TABLE_ROWS, WIDTH, WIN_X,
            WIN_Y,
        },
    };

    struct NativeFs;

    impl NativeFs {
        const fn new() -> Self {
            Self
        }

        fn map_err(op: &str, err: Errno) -> String {
            let detail = match err {
                Errno::ENOENT => "Not found",
                Errno::EEXIST => "Already exists",
                Errno::EACCES | Errno::EPERM => "Permission denied",
                Errno::ENOTDIR => "Not a directory",
                Errno::EISDIR => "Is a directory",
                Errno::ENOSPC => "No space left",
                Errno::EROFS => "Read-only volume",
                _ => errno_name(err),
            };
            format!("{op}: {detail}")
        }
    }

    impl FsBackend for NativeFs {
        fn list_dir(&self, path: &str) -> Result<Vec<DiskFile>, String> {
            let fd = syscall::open(path.as_bytes(), O_RDONLY | O_DIRECTORY)
                .map_err(|e| Self::map_err("opendir", e))?;
            let mut out = Vec::new();
            let mut ent = DirEntryEx::EMPTY;
            for _ in 0..1024 {
                match syscall::readdir_ex(fd, &mut ent) {
                    Ok(true) => {
                        let nb = ent.name_bytes();
                        if nb.is_empty() || nb == b"." || nb == b".." {
                            continue;
                        }
                        if let Ok(name) = core::str::from_utf8(nb) {
                            out.push(DiskFile {
                                name: String::from(name),
                                is_dir: ent.is_dir != 0,
                                size: ent.size,
                            });
                        }
                    }
                    Ok(false) => break,
                    Err(_) => break,
                }
            }
            let _ = syscall::close(fd);
            Ok(out)
        }

        fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
            let fd =
                syscall::open(path.as_bytes(), O_RDONLY).map_err(|e| Self::map_err("open", e))?;
            let mut out = Vec::new();
            let mut buf = [0u8; 4096];
            let mut err_out = None;
            while out.len() < max_bytes {
                let want = (max_bytes - out.len()).min(buf.len());
                match syscall::read(fd, &mut buf[..want]) {
                    Ok(0) => break,
                    Ok(n) => out.extend_from_slice(&buf[..n]),
                    Err(e) => {
                        err_out = Some(e);
                        break;
                    }
                }
            }
            let _ = syscall::close(fd);
            if let Some(e) = err_out {
                return Err(Self::map_err("read", e));
            }
            Ok(out)
        }

        fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
            let fd = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)
                .map_err(|e| Self::map_err("create", e))?;
            let w = io::write_all(fd, data).map_err(|e| Self::map_err("write", e));
            let c = syscall::close(fd).map_err(|e| Self::map_err("close", e));
            w?;
            c
        }

        fn mkdir(&mut self, path: &str) -> Result<(), String> {
            match syscall::mkdir(path.as_bytes()) {
                Ok(()) | Err(Errno::EEXIST) => Ok(()),
                Err(e) => Err(Self::map_err("mkdir", e)),
            }
        }
    }

    struct App {
        fs: NativeFs,
        engine: ArcBoxEngine,
        layout: AppLayout,
        hover: Option<HitTarget>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl App {
        fn new() -> Self {
            let fs = NativeFs::new();
            let mut engine = ArcBoxEngine::new();
            engine.init(&fs);
            Self {
                fs,
                engine,
                layout: AppLayout::compute(),
                hover: None,
                drag: None,
                semantic_hash: 0,
                last_win_pos: (WIN_X, WIN_Y),
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            self.last_win_pos = (win.x, win.y);
            let tree = semantic::build_semantic_tree(&self.engine, &self.layout);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            paint::draw(&mut surf, font, &self.engine, &self.layout, win.active, self.hover);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn handle_toolbar(&mut self, btn: ToolbarBtn) {
            match btn {
                ToolbarBtn::NewZip => self.engine.action_new_zip(&mut self.fs),
                ToolbarBtn::AddSample => self.engine.action_add_sample_txt(&mut self.fs),
                ToolbarBtn::ExtractSelected => self.engine.action_extract_selected(&mut self.fs),
                ToolbarBtn::ExtractAll => self.engine.action_extract_all(&mut self.fs),
                ToolbarBtn::VerifyIntegrity => self.engine.action_verify_integrity(),
                ToolbarBtn::CreateTar => self.engine.action_create_tar(&mut self.fs),
                ToolbarBtn::RefreshHome => self.engine.action_refresh_home(&self.fs),
            }
        }

        fn handle_click(&mut self, x: i32, y: i32) -> bool {
            let has_filter = !self.engine.filter.is_empty();
            let Some(hit) = self.layout.hit_test(x, y, has_filter) else {
                if self.engine.filter_focused {
                    self.engine.filter_focused = false;
                    return true;
                }
                return false;
            };

            match hit {
                HitTarget::Toolbar(btn) => {
                    self.handle_toolbar(btn);
                    true
                }
                HitTarget::SourceTab(src) => {
                    self.engine.select_source(&self.fs, src);
                    true
                }
                HitTarget::DiskArchive(idx) => {
                    self.engine.filter_focused = false;
                    self.engine.open_discovered_archive(&self.fs, idx)
                }
                HitTarget::SearchBox => {
                    self.engine.filter_focused = true;
                    self.engine.set_status(
                        "Type to filter archive entries (Esc to clear)",
                        StatusKind::Info,
                    );
                    true
                }
                HitTarget::SearchClear => {
                    self.engine.clear_filter();
                    true
                }
                HitTarget::TableRow(row_i) => {
                    self.engine.filter_focused = false;
                    if self.engine.select_visible_row(row_i, VISIBLE_TABLE_ROWS) {
                        self.engine.activate_selected();
                        true
                    } else {
                        false
                    }
                }
                HitTarget::PreviewTabContent => {
                    self.engine.filter_focused = false;
                    self.engine.preview_tab = PreviewTab::Content;
                    self.engine.preview_scroll = 0;
                    true
                }
                HitTarget::PreviewTabLog => {
                    self.engine.filter_focused = false;
                    self.engine.preview_tab = PreviewTab::Log;
                    self.engine.preview_scroll = 0;
                    true
                }
                HitTarget::PreviewBody => {
                    if self.engine.filter_focused {
                        self.engine.filter_focused = false;
                        return true;
                    }
                    false
                }
            }
        }

        fn handle_wheel(&mut self, x: i32, y: i32, wheel: i32) -> bool {
            let step: isize = if wheel > 0 { -2 } else { 2 };
            if self.layout.table_body.contains_point(x, y) {
                self.engine.move_selection(step, VISIBLE_TABLE_ROWS);
                return true;
            }
            if self.layout.preview_body.contains_point(x, y) {
                self.engine.scroll_preview(step);
                return true;
            }
            false
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let alt = (mods & app_semantic::MOD_ALT_BIT) != 0;

            if self.engine.filter_focused {
                if ctrl && vk == 0x55 {
                    self.engine.set_filter(String::new());
                    return true;
                }
                match vk {
                    VK_ESCAPE => {
                        self.engine.clear_filter();
                        return true;
                    }
                    VK_RETURN => {
                        self.engine.filter_focused = false;
                        self.engine.activate_selected();
                        return true;
                    }
                    VK_BACK => {
                        self.engine.filter_backspace();
                        return true;
                    }
                    VK_UP => {
                        self.engine.filter_focused = false;
                        self.engine.move_selection(-1, VISIBLE_TABLE_ROWS);
                        return true;
                    }
                    VK_DOWN => {
                        self.engine.filter_focused = false;
                        self.engine.move_selection(1, VISIBLE_TABLE_ROWS);
                        return true;
                    }
                    _ => {
                        if !ctrl && !alt {
                            if let Some(b) = vk_to_ascii(vk, mods) {
                                if (0x20..=0x7E).contains(&b) {
                                    self.engine.filter_push_char(b as char);
                                    return true;
                                }
                            }
                        }
                        return false;
                    }
                }
            }

            if ctrl {
                match vk {
                    0x46 => {
                        // Ctrl+F -> focus filter
                        self.engine.filter_focused = true;
                        self.engine.set_status(
                            "Type to filter archive entries (Esc to clear)",
                            StatusKind::Info,
                        );
                    }
                    0x4E => self.engine.action_new_zip(&mut self.fs),
                    0x54 => self.engine.action_create_tar(&mut self.fs),
                    0x45 => {
                        if shift {
                            self.engine.action_extract_all(&mut self.fs);
                        } else {
                            self.engine.action_extract_selected(&mut self.fs);
                        }
                    }
                    0x52 => self.engine.action_refresh_home(&self.fs),
                    _ => return false,
                }
                return true;
            }

            match vk {
                VK_UP => self.engine.move_selection(-1, VISIBLE_TABLE_ROWS),
                VK_DOWN => self.engine.move_selection(1, VISIBLE_TABLE_ROWS),
                VK_PRIOR => {
                    self.engine
                        .move_selection(-(VISIBLE_TABLE_ROWS as isize), VISIBLE_TABLE_ROWS)
                }
                VK_NEXT => {
                    self.engine
                        .move_selection(VISIBLE_TABLE_ROWS as isize, VISIBLE_TABLE_ROWS)
                }
                VK_HOME => self.engine.jump_selection(false, VISIBLE_TABLE_ROWS),
                VK_END => self.engine.jump_selection(true, VISIBLE_TABLE_ROWS),
                VK_RETURN => self.engine.activate_selected(),
                VK_ESCAPE => self.engine.clear_filter(),
                VK_F5 => self.engine.action_refresh_home(&self.fs),
                0xBF => {
                    // '/' focuses filter
                    self.engine.filter_focused = true;
                    self.engine.set_status(
                        "Type to filter archive entries (Esc to clear)",
                        StatusKind::Info,
                    );
                }
                0x31 => self.engine.select_source(&self.fs, SourceKind::DemoZip),
                0x32 => self.engine.select_source(&self.fs, SourceKind::DemoTar),
                0x33 => self.engine.select_source(&self.fs, SourceKind::HomeFiles),
                0x34 => self.engine.select_source(&self.fs, SourceKind::RepoFmp),
                _ => return false,
            }
            true
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIDTH,
            HEIGHT,
            WS_VISIBLE,
            0,
            "ArcBox Archive Manager",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = App::new();
        app.draw(&mut client, &mut win, &font);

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
                    UiEvent::ThemeChanged(_)
                    | UiEvent::Activate { .. }
                    | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.drag = None;
                            app.hover = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let handled = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut app.engine,
                                    &mut app.fs,
                                    nid,
                                    action,
                                )
                            },
                        );
                        if handled {
                            app.hover = None;
                            redraw = true;
                        }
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
                                app.drag = Some((p.x, p.y));
                            } else {
                                redraw |= app.handle_click(p.x, p.y);
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                    app.publish_semantic(&mut client, &win);
                                }
                            } else {
                                let has_filter = !app.engine.filter.is_empty();
                                let next_hover = app.layout.hit_test(p.x, p.y, has_filter);
                                if next_hover != app.hover {
                                    app.hover = next_hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel != 0 {
                                redraw |= app.handle_wheel(p.x, p.y, p.wheel);
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
            } else if (win.x, win.y) != app.last_win_pos {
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
