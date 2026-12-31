//! ArcBox Archive Manager — 100% original MIT-licensed native FreeModOS `uitk` Rust app.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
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
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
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
        semantic::{
            self, NID_APP_CTL, NODE_BTN_ADD_SAMPLE, NODE_BTN_CREATE_TAR, NODE_BTN_EXTRACT_ALL,
            NODE_BTN_EXTRACT_SEL, NODE_BTN_NEW_ZIP, NODE_BTN_REFRESH, NODE_BTN_VERIFY,
            NODE_DISK_BASE, NODE_PREVIEW_PANEL, NODE_ROW_BASE, NODE_SEARCH_BOX, NODE_SEARCH_CLEAR,
            NODE_TABLE_LIST, NODE_TAB_DEMO_TAR, NODE_TAB_DEMO_ZIP, NODE_TAB_HOME_FILES,
            NODE_TAB_LOG, NODE_TAB_PREVIEW, NODE_TAB_REPO_FMP,
        },
        ui::{
            paint, AppLayout, HitTarget, ToolbarBtn, HEIGHT, VISIBLE_TABLE_ROWS, WIDTH, WIN_X,
            WIN_Y,
        },
    };

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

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

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.engine.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "arcbox",
                reason,
            );
            let _ = self.engine.sem_log.flush_to_os(client, wid);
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
            let ts = now_ms();
            let (nid, verb) = match btn {
                ToolbarBtn::NewZip => {
                    self.engine.action_new_zip(&mut self.fs);
                    (NODE_BTN_NEW_ZIP, "new_zip")
                }
                ToolbarBtn::AddSample => {
                    self.engine.action_add_sample_txt(&mut self.fs);
                    (NODE_BTN_ADD_SAMPLE, "add_sample")
                }
                ToolbarBtn::ExtractSelected => {
                    self.engine.action_extract_selected(&mut self.fs);
                    (NODE_BTN_EXTRACT_SEL, "extract.selected")
                }
                ToolbarBtn::ExtractAll => {
                    self.engine.action_extract_all(&mut self.fs);
                    (NODE_BTN_EXTRACT_ALL, "extract.all")
                }
                ToolbarBtn::VerifyIntegrity => {
                    self.engine.action_verify_integrity();
                    (NODE_BTN_VERIFY, "verify")
                }
                ToolbarBtn::CreateTar => {
                    self.engine.action_create_tar(&mut self.fs);
                    (NODE_BTN_CREATE_TAR, "create_tar")
                }
                ToolbarBtn::RefreshHome => {
                    self.engine.action_refresh_home(&self.fs);
                    (NODE_BTN_REFRESH, "refresh")
                }
            };
            let aname = self.engine.archive.name.clone();
            self.engine
                .sem_log
                .log_human(ts, nid, verb, &aname, "toolbar");
        }

        fn handle_click(&mut self, x: i32, y: i32) -> bool {
            let ts = now_ms();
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
                    let nid = match src {
                        SourceKind::DemoZip => NODE_TAB_DEMO_ZIP,
                        SourceKind::DemoTar => NODE_TAB_DEMO_TAR,
                        SourceKind::HomeFiles => NODE_TAB_HOME_FILES,
                        SourceKind::RepoFmp => NODE_TAB_REPO_FMP,
                    };
                    self.engine
                        .sem_log
                        .log_human(ts, nid, "source", src.label(), "tab");
                    true
                }
                HitTarget::DiskArchive(idx) => {
                    self.engine.filter_focused = false;
                    let ok = self.engine.open_discovered_archive(&self.fs, idx);
                    if ok {
                        let name = self.engine.archive.name.clone();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_DISK_BASE + idx as u32,
                            "open",
                            &name,
                            "click",
                        );
                    }
                    ok
                }
                HitTarget::SearchBox => {
                    self.engine.filter_focused = true;
                    self.engine.set_status(
                        "Type to filter archive entries (Esc to clear)",
                        StatusKind::Info,
                    );
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_SEARCH_BOX, "focus", "Filter Entries", "click");
                    true
                }
                HitTarget::SearchClear => {
                    self.engine.clear_filter();
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_SEARCH_CLEAR, "filter.clear", "Filter Entries", "click");
                    true
                }
                HitTarget::TableRow(row_i) => {
                    self.engine.filter_focused = false;
                    if self.engine.select_visible_row(row_i, VISIBLE_TABLE_ROWS) {
                        self.engine.activate_selected();
                        let ename = self
                            .engine
                            .selected_entry()
                            .map(|e| e.name.clone())
                            .unwrap_or_default();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_ROW_BASE + row_i as u32,
                            "entry.select",
                            &ename,
                            "click",
                        );
                        true
                    } else {
                        false
                    }
                }
                HitTarget::PreviewTabContent => {
                    self.engine.filter_focused = false;
                    self.engine.preview_tab = PreviewTab::Content;
                    self.engine.preview_scroll = 0;
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_TAB_PREVIEW, "preview.tab", "content", "click");
                    true
                }
                HitTarget::PreviewTabLog => {
                    self.engine.filter_focused = false;
                    self.engine.preview_tab = PreviewTab::Log;
                    self.engine.preview_scroll = 0;
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_TAB_LOG, "preview.tab", "log", "click");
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
            let ts = now_ms();
            let step: isize = if wheel > 0 { -2 } else { 2 };
            if self.layout.table_body.contains_point(x, y) {
                self.engine.move_selection(step, VISIBLE_TABLE_ROWS);
                self.engine.sem_log.log_human(
                    ts,
                    NODE_TABLE_LIST,
                    "wheel.scroll",
                    "Archive Entries",
                    &format!("row={}", self.engine.selected_row),
                );
                return true;
            }
            if self.layout.preview_body.contains_point(x, y) {
                self.engine.scroll_preview(step);
                self.engine.sem_log.log_human(
                    ts,
                    NODE_PREVIEW_PANEL,
                    "wheel.scroll",
                    "Preview Panel",
                    &format!("offset={}", self.engine.preview_scroll),
                );
                return true;
            }
            false
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ts = now_ms();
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
                        self.engine.filter_focused = true;
                        self.engine.set_status(
                            "Type to filter archive entries (Esc to clear)",
                            StatusKind::Info,
                        );
                        self.engine
                            .sem_log
                            .log_human(ts, NODE_SEARCH_BOX, "shortcut", "Ctrl+F", "filter");
                    }
                    0x4E => {
                        self.engine.action_new_zip(&mut self.fs);
                        self.engine
                            .sem_log
                            .log_human(ts, NODE_BTN_NEW_ZIP, "shortcut", "Ctrl+N", "new_zip");
                    }
                    0x54 => {
                        self.engine.action_create_tar(&mut self.fs);
                        self.engine
                            .sem_log
                            .log_human(ts, NODE_BTN_CREATE_TAR, "shortcut", "Ctrl+T", "create_tar");
                    }
                    0x45 => {
                        if shift {
                            self.engine.action_extract_all(&mut self.fs);
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_BTN_EXTRACT_ALL,
                                "shortcut",
                                "Ctrl+Shift+E",
                                "extract.all",
                            );
                        } else {
                            self.engine.action_extract_selected(&mut self.fs);
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_BTN_EXTRACT_SEL,
                                "shortcut",
                                "Ctrl+E",
                                "extract.selected",
                            );
                        }
                    }
                    0x52 => {
                        self.engine.action_refresh_home(&self.fs);
                        self.engine
                            .sem_log
                            .log_human(ts, NODE_BTN_REFRESH, "shortcut", "Ctrl+R", "refresh");
                    }
                    _ => return false,
                }
                return true;
            }

            match vk {
                VK_UP => {
                    self.engine.move_selection(-1, VISIBLE_TABLE_ROWS);
                    self.engine.sem_log.log_human(
                        ts,
                        NODE_TABLE_LIST,
                        "entry.scroll",
                        "up",
                        &format!("row={}", self.engine.selected_row),
                    );
                }
                VK_DOWN => {
                    self.engine.move_selection(1, VISIBLE_TABLE_ROWS);
                    self.engine.sem_log.log_human(
                        ts,
                        NODE_TABLE_LIST,
                        "entry.scroll",
                        "down",
                        &format!("row={}", self.engine.selected_row),
                    );
                }
                VK_PRIOR => {
                    self.engine
                        .move_selection(-(VISIBLE_TABLE_ROWS as isize), VISIBLE_TABLE_ROWS);
                    self.engine.sem_log.log_human(
                        ts,
                        NODE_TABLE_LIST,
                        "entry.scroll",
                        "page_up",
                        &format!("row={}", self.engine.selected_row),
                    );
                }
                VK_NEXT => {
                    self.engine
                        .move_selection(VISIBLE_TABLE_ROWS as isize, VISIBLE_TABLE_ROWS);
                    self.engine.sem_log.log_human(
                        ts,
                        NODE_TABLE_LIST,
                        "entry.scroll",
                        "page_down",
                        &format!("row={}", self.engine.selected_row),
                    );
                }
                VK_HOME => self.engine.jump_selection(false, VISIBLE_TABLE_ROWS),
                VK_END => self.engine.jump_selection(true, VISIBLE_TABLE_ROWS),
                VK_RETURN => {
                    self.engine.activate_selected();
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_TABLE_LIST, "entry.preview", "Enter", "key");
                }
                VK_ESCAPE => self.engine.clear_filter(),
                VK_F5 => {
                    self.engine.action_refresh_home(&self.fs);
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_BTN_REFRESH, "shortcut", "F5", "refresh");
                }
                0xBF => {
                    self.engine.filter_focused = true;
                    self.engine.set_status(
                        "Type to filter archive entries (Esc to clear)",
                        StatusKind::Info,
                    );
                }
                0x31 => {
                    self.engine.select_source(&self.fs, SourceKind::DemoZip);
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_TAB_DEMO_ZIP, "source", "demo_zip", "key 1");
                }
                0x32 => {
                    self.engine.select_source(&self.fs, SourceKind::DemoTar);
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_TAB_DEMO_TAR, "source", "demo_tar", "key 2");
                }
                0x33 => {
                    self.engine.select_source(&self.fs, SourceKind::HomeFiles);
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_TAB_HOME_FILES, "source", "home", "key 3");
                }
                0x34 => {
                    self.engine.select_source(&self.fs, SourceKind::RepoFmp);
                    self.engine
                        .sem_log
                        .log_human(ts, NODE_TAB_REPO_FMP, "source", "repo", "key 4");
                }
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
        let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);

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
                        app.log_exit(&mut client, win.wid, "close_request");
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
                        let ts = now_ms();
                        let pre_tree = semantic::build_semantic_tree(&app.engine, &app.layout);
                        let act_id = act.act_id;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.engine.sem_log,
                            SemanticLogger::new("arcbox"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut app.engine,
                                    &mut app.fs,
                                    nid,
                                    action,
                                )
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.engine.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            app.engine.sem_log.record(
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
                        if handled {
                            app.hover = None;
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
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

            let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);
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
        let fs = engine::MemoryFs::new();
        let layout = ui::AppLayout::compute();
        let mut eng = engine::ArcBoxEngine::new();
        eng.init(&fs);
        println!("{}", semantic::schema_json(&eng, &layout));
    }
}
