//! CodePad Editor — 100% original MIT-licensed native FreeModOS `uitk` multi-tab source code editor.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod highlight;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
        MOD_ALT, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
        POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
        VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        CodePadState, DiskFileEntry, FocusTarget, HitTarget, Layout, ToolbarId, MAX_DOC_BYTES,
        WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{self, SemanticEffects, SemanticEnv};
    use crate::ui::{self, PointerUi};

    const HOME_DIR: &str = "/home";
    const SAMPLE_PATH: &str = "/home/sample.txt";
    const VK_F3: u16 = 0x72;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn read_file_text(path: &str) -> Option<String> {
        let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let room = MAX_DOC_BYTES.saturating_sub(out.len());
                    if room == 0 {
                        break;
                    }
                    let take = n.min(room);
                    out.extend_from_slice(&buf[..take]);
                    if take < n {
                        break;
                    }
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        Some(match String::from_utf8(out) {
            Ok(s) => s,
            Err(e) => String::from(String::from_utf8_lossy(e.as_bytes()).as_ref()),
        })
    }

    fn write_file_text(path: &str, text: &str) -> Result<usize, ()> {
        let fd = syscall::open(
            path.as_bytes(),
            abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC,
        )
        .map_err(|_| ())?;
        let data = text.as_bytes();
        let res = userlib::io::write_all(fd, data);
        let _ = syscall::close(fd);
        res.map(|()| data.len()).map_err(|_| ())
    }

    fn list_home_files() -> Vec<DiskFileEntry> {
        let mut entries = Vec::new();
        let Ok(fd) = syscall::open(HOME_DIR.as_bytes(), abi::O_RDONLY | abi::O_DIRECTORY) else {
            return entries;
        };
        let mut ent = abi::DirEntryEx::EMPTY;
        for _ in 0..128 {
            if syscall::readdir_ex(fd, &mut ent) != Ok(true) {
                break;
            }
            if ent.is_dir != 0 {
                continue;
            }
            let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                continue;
            };
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            entries.push(DiskFileEntry {
                name: String::from(name),
                path: format!("{HOME_DIR}/{name}"),
                size: ent.size,
            });
            if entries.len() >= 64 {
                break;
            }
        }
        let _ = syscall::close(fd);
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }

    fn copy_to_clipboard(client: &mut GuiClient, text: &str) {
        if client.clipboard_set_text(text).is_err() {
            let _ = uitk::clipboard::fs_set_text(text);
        }
    }

    fn paste_from_clipboard(client: &mut GuiClient) -> Option<String> {
        client
            .clipboard_get_text()
            .or_else(uitk::clipboard::fs_get_text)
    }

    fn save_active_tab(state: &mut CodePadState, actor: LogActor) {
        let ts = now_ms();
        let target = state.save_target_path();
        let payload = state.doc().text.clone();
        match write_file_text(&target, &payload) {
            Ok(bytes) => {
                state.mark_saved(target.clone(), bytes);
                state.home_files = list_home_files();
                state
                    .sem_log
                    .log_file(ts, actor, "file.save", &target, &format!("{bytes}B"));
            }
            Err(()) => {
                state.set_status(format!("Failed to save {target}"), true);
                state
                    .sem_log
                    .log_error(ts, semantic::ID_BTN_SAVE, "file.save", &target, "write failed");
            }
        }
    }

    fn open_path_from_disk(state: &mut CodePadState, path: &str, actor: LogActor) {
        let ts = now_ms();
        match read_file_text(path) {
            Some(content) => {
                let bytes = content.len();
                state.open_disk_file(path, &content);
                state.open_drawer_open = false;
                state
                    .sem_log
                    .log_file(ts, actor, "file.open", path, &format!("{bytes}B"));
            }
            None => {
                state.set_status(format!("Could not read {path}"), true);
                state
                    .sem_log
                    .log_error(ts, semantic::ID_BTN_OPEN, "file.open", path, "read failed");
            }
        }
    }

    fn log_exit(state: &mut CodePadState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.sem_log.record(
            now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "codepad",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn decode_printable(vk: u16, mods: u32, input: u32) -> Option<char> {
        if let Some(ch) = key_char(vk, mods, input) {
            if !ch.is_control() {
                return Some(ch);
            }
        }
        let b = vk_to_ascii(vk, mods)?;
        if (0x20..=0x7E).contains(&b) {
            Some(b as char)
        } else {
            None
        }
    }

    fn cursor_for_hit(hit: Option<HitTarget>) -> u32 {
        match hit {
            Some(HitTarget::EditorArea | HitTarget::FindInput | HitTarget::ReplaceInput) => {
                CURSOR_IBEAM
            }
            Some(
                HitTarget::Tab(_)
                | HitTarget::TabClose(_)
                | HitTarget::TabNew
                | HitTarget::Toolbar(_)
                | HitTarget::FindNext
                | HitTarget::ReplaceOne
                | HitTarget::ReplaceAll
                | HitTarget::FindClose
                | HitTarget::DrawerRefresh
                | HitTarget::DrawerClose
                | HitTarget::DrawerFile(_),
            ) => CURSOR_HAND,
            _ => CURSOR_ARROW,
        }
    }

    fn handle_toolbar_click(client: &mut GuiClient, state: &mut CodePadState, id: ToolbarId) {
        let ts = now_ms();
        match id {
            ToolbarId::New => {
                state.new_tab();
                let title = state.doc().title.clone();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_NEW, "tab.new", &title, "created");
            }
            ToolbarId::OpenHome => {
                state.toggle_open_drawer();
                if state.open_drawer_open {
                    state.home_files = list_home_files();
                    let n = state.home_files.len();
                    state.set_status(format!("/home browser ({n} file(s))"), false);
                }
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_OPEN,
                    "file.drawer",
                    "/home",
                    if state.open_drawer_open { "open" } else { "closed" },
                );
            }
            ToolbarId::Save => save_active_tab(state, LogActor::Human),
            ToolbarId::Undo => {
                state.undo();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_UNDO, "undo", "Editor", "undid");
            }
            ToolbarId::Redo => {
                state.redo();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_REDO, "redo", "Editor", "redid");
            }
            ToolbarId::Find => {
                state.toggle_find_bar();
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_FIND,
                    "find.bar",
                    "Find",
                    if state.find_bar_open { "open" } else { "closed" },
                );
            }
            ToolbarId::WordWrap => {
                state.toggle_word_wrap();
                state.sem_log.log_human(
                    ts,
                    semantic::ID_CHK_WRAP,
                    "wrap",
                    "Word Wrap",
                    if state.word_wrap { "on" } else { "off" },
                );
            }
            ToolbarId::Language => {
                state.cycle_language();
                let lang = state.doc().language.label();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_LANG, "lang", "Syntax", lang);
            }
            ToolbarId::Copy => {
                let txt = state.copy_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied {} byte(s) to clipboard", txt.len()), false);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_COPY,
                    "copy",
                    "Editor",
                    &format!("{}B", txt.len()),
                );
            }
            ToolbarId::Paste => {
                if let Some(clip) = paste_from_clipboard(client) {
                    state.paste_text(&clip);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_PASTE,
                        "paste",
                        "Editor",
                        &format!("{}B", clip.len()),
                    );
                } else {
                    state.set_status("Clipboard is empty", true);
                }
            }
        }
    }

    fn handle_click(client: &mut GuiClient, state: &mut CodePadState, target: HitTarget) {
        let ts = now_ms();
        match target {
            HitTarget::Tab(idx) => {
                if state.select_tab(idx) {
                    let title = state.doc().title.clone();
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_TAB_BASE,
                        "tab.select",
                        &title,
                        &format!("idx={idx}"),
                    );
                }
            }
            HitTarget::TabClose(idx) => {
                if state.close_tab(idx) {
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_TAB_CLOSE_BASE,
                        "tab.close",
                        "Tab",
                        &format!("idx={idx}"),
                    );
                }
            }
            HitTarget::TabNew => {
                state.new_tab();
                let title = state.doc().title.clone();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_TAB_NEW, "tab.new", &title, "created");
            }
            HitTarget::Toolbar(id) => handle_toolbar_click(client, state, id),
            HitTarget::FindInput => {
                state.focus = FocusTarget::FindInput;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_INPUT_FIND, "focus", "Find", "focused");
            }
            HitTarget::ReplaceInput => {
                state.focus = FocusTarget::ReplaceInput;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_INPUT_REPLACE, "focus", "Replace", "focused");
            }
            HitTarget::FindNext => {
                state.find_next();
                let cnt = state.match_counter_text();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_FIND_NEXT, "find.next", "Find", &cnt);
            }
            HitTarget::ReplaceOne => {
                state.replace_current();
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_REPLACE,
                    "replace",
                    "Editor",
                    "replaced 1",
                );
            }
            HitTarget::ReplaceAll => {
                let n = state.replace_all();
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_REPLACE_ALL,
                    "replace.all",
                    "Editor",
                    &format!("count={n}"),
                );
            }
            HitTarget::FindClose => {
                state.close_find_bar();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_FIND_CLOSE, "find.close", "Find", "closed");
            }
            HitTarget::DrawerRefresh => {
                state.home_files = list_home_files();
                let n = state.home_files.len();
                state.set_status(format!("Refreshed /home ({n} file(s))"), false);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_DRAWER_REFRESH,
                    "drawer.refresh",
                    "/home",
                    &format!("{n} files"),
                );
            }
            HitTarget::DrawerClose => {
                state.open_drawer_open = false;
                state.ensure_cursor_visible();
                state.sem_log.log_human(
                    ts,
                    semantic::ID_DRAWER_CLOSE,
                    "drawer.close",
                    "/home",
                    "closed",
                );
            }
            HitTarget::DrawerFile(idx) => {
                if let Some(entry) = state.home_files.get(idx) {
                    let path = entry.path.clone();
                    open_path_from_disk(state, &path, LogActor::Human);
                }
            }
            HitTarget::EditorArea | HitTarget::Scrollbar => {}
        }
    }

    fn handle_key(
        client: &mut GuiClient,
        state: &mut CodePadState,
        vk: u16,
        mods: u32,
        input: u32,
    ) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        if alt {
            if vk == 0x5A {
                // Alt+Z: toggle word wrap
                state.toggle_word_wrap();
                state.sem_log.log_human(
                    now_ms(),
                    semantic::ID_CHK_WRAP,
                    "key.wrap",
                    "Word Wrap",
                    if state.word_wrap { "on" } else { "off" },
                );
                return true;
            }
            return false;
        }

        if ctrl {
            let ts = now_ms();
            match vk {
                0x4E => {
                    // Ctrl+N: New Tab
                    state.new_tab();
                    let title = state.doc().title.clone();
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_NEW, "key.new", &title, "created");
                    return true;
                }
                0x57 => {
                    // Ctrl+W: Close active tab
                    let idx = state.active_tab;
                    state.close_tab(idx);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_TAB_CLOSE_BASE,
                        "key.close",
                        "Tab",
                        &format!("idx={idx}"),
                    );
                    return true;
                }
                0x53 => {
                    // Ctrl+S: Save to /home
                    save_active_tab(state, LogActor::Human);
                    return true;
                }
                0x4F => {
                    // Ctrl+O: Toggle /home drawer
                    handle_toolbar_click(client, state, ToolbarId::OpenHome);
                    return true;
                }
                0x46 => {
                    // Ctrl+F: Open Find bar
                    state.open_find_bar(false);
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_FIND, "key.find", "Find", "open");
                    return true;
                }
                0x48 => {
                    // Ctrl+H: Open Find & Replace bar focused on Replace
                    state.open_find_bar(true);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_INPUT_REPLACE,
                        "key.replace",
                        "Replace",
                        "open",
                    );
                    return true;
                }
                0x5A if shift => {
                    // Ctrl+Shift+Z: Redo
                    state.redo();
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_REDO, "key.redo", "Editor", "redid");
                    return true;
                }
                0x5A => {
                    // Ctrl+Z: Undo
                    state.undo();
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_UNDO, "key.undo", "Editor", "undid");
                    return true;
                }
                0x59 => {
                    // Ctrl+Y: Redo
                    state.redo();
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_REDO, "key.redo", "Editor", "redid");
                    return true;
                }
                0x43 => {
                    // Ctrl+C: Copy
                    let txt = state.copy_text();
                    copy_to_clipboard(client, &txt);
                    state.set_status(format!("Copied {} byte(s)", txt.len()), false);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_COPY,
                        "key.copy",
                        "Editor",
                        &format!("{}B", txt.len()),
                    );
                    return true;
                }
                0x58 => {
                    // Ctrl+X: Cut
                    if let Some(txt) = state.cut_text() {
                        copy_to_clipboard(client, &txt);
                        state.sem_log.log_human(
                            ts,
                            semantic::ID_EDITOR_DOC,
                            "key.cut",
                            "Editor",
                            &format!("{}B", txt.len()),
                        );
                        return true;
                    }
                    return false;
                }
                0x56 => {
                    // Ctrl+V: Paste
                    if let Some(clip) = paste_from_clipboard(client) {
                        let ok = state.paste_text(&clip);
                        if ok {
                            state.sem_log.log_human(
                                ts,
                                semantic::ID_BTN_PASTE,
                                "key.paste",
                                "Editor",
                                &format!("{}B", clip.len()),
                            );
                        }
                        return ok;
                    }
                    state.set_status("Clipboard is empty", true);
                    return true;
                }
                0x41 => {
                    // Ctrl+A: Select all
                    state.select_all();
                    return true;
                }
                VK_TAB => {
                    // Ctrl+Tab: Next tab
                    state.next_tab();
                    return true;
                }
                VK_HOME => {
                    state.move_doc_start(shift);
                    return true;
                }
                VK_END => {
                    state.move_doc_end(shift);
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_F3 => {
                if !state.find_bar_open {
                    state.open_find_bar(false);
                }
                state.find_next();
                return true;
            }
            VK_ESCAPE => {
                if state.find_bar_open {
                    state.close_find_bar();
                    return true;
                }
                if state.open_drawer_open {
                    state.open_drawer_open = false;
                    state.ensure_cursor_visible();
                    return true;
                }
                if state.doc().selection_range().is_some() {
                    state.doc_mut().clear_selection();
                    return true;
                }
                return false;
            }
            VK_TAB => match state.focus {
                FocusTarget::FindInput => {
                    state.focus = FocusTarget::ReplaceInput;
                    return true;
                }
                FocusTarget::ReplaceInput => {
                    state.focus = FocusTarget::Editor;
                    return true;
                }
                FocusTarget::Editor => return state.insert_tab(),
            },
            VK_RETURN => match state.focus {
                FocusTarget::FindInput => {
                    state.find_next();
                    return true;
                }
                FocusTarget::ReplaceInput => {
                    state.replace_current();
                    return true;
                }
                FocusTarget::Editor => return state.insert_newline_auto_indent(),
            },
            VK_BACK => return state.backspace(),
            VK_DELETE => return state.delete_forward(),
            VK_LEFT => {
                state.move_left(shift);
                return true;
            }
            VK_RIGHT => {
                state.move_right(shift);
                return true;
            }
            VK_UP => {
                state.move_vertical(-1, shift);
                return true;
            }
            VK_DOWN => {
                state.move_vertical(1, shift);
                return true;
            }
            VK_HOME => {
                state.move_home(shift);
                return true;
            }
            VK_END => {
                state.move_end(shift);
                return true;
            }
            VK_PRIOR => {
                state.page_move(true, shift);
                return true;
            }
            VK_NEXT => {
                state.page_move(false, shift);
                return true;
            }
            _ => {}
        }

        if let Some(ch) = decode_printable(vk, mods, input) {
            return state.insert_char(ch);
        }
        false
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &CodePadState,
        ptr: PointerUi,
    ) {
        let mut surf = client.surface_mut(win);
        ui::render(&mut surf, font, win.active, state, ptr);
        drop(surf);
        let _ = client.commit_full(win);
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "CodePad Editor")
        else {
            return 2;
        };

        // Auto-load /home/sample.txt if present on disk
        let ts_start = now_ms();
        let sample_content = read_file_text(SAMPLE_PATH);
        let sample_len = sample_content.as_ref().map(|s| s.len());
        let mut state = CodePadState::new(
            sample_content
                .as_deref()
                .map(|txt| (SAMPLE_PATH, txt)),
        );
        state.home_files = list_home_files();
        if let Some(n) = sample_len {
            state.sem_log.log_file(
                ts_start,
                LogActor::App,
                "file.autoload",
                SAMPLE_PATH,
                &format!("{n}B"),
            );
        }
        state.sem_log.record(
            ts_start,
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "codepad",
            &format!("tabs={} home_files={}", state.tabs.len(), state.home_files.len()),
        );

        let font = Font8x16::embedded();
        let mut ptr = PointerUi::default();
        let mut drag_win: Option<(i32, i32)> = None;
        let mut selecting_editor = false;
        let mut shift_down = false;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_frame(&mut client, &mut win, &font, &state, ptr);
        semantic::build_semantic_tree(&state).commit_if_changed(
            &mut client,
            &win,
            &mut semantic_hash,
        );
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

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
                        log_exit(&mut state, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let paste_clip = if act.node_id == semantic::ID_BTN_PASTE
                            || act.node_id == semantic::NID_APP_CTL
                        {
                            paste_from_clipboard(&mut client)
                        } else {
                            None
                        };
                        let env = SemanticEnv {
                            clipboard_text: paste_clip.as_deref(),
                        };
                        let pre_tree = semantic::build_semantic_tree_for_dispatch(
                            &state,
                            act.node_id,
                            arg_str,
                        );
                        let mut effects = SemanticEffects::default();
                        let mut logger = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("codepad"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut logger,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut state,
                                    nid,
                                    action,
                                    &env,
                                    &mut effects,
                                )
                            },
                        );
                        let inner = core::mem::replace(&mut state.sem_log, logger);
                        for e in inner.entries() {
                            let entry_ts = if e.ts_ms == 0 { ts } else { e.ts_ms };
                            state.sem_log.record(
                                entry_ts,
                                e.node_id,
                                e.act_id,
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
                        if let Some(copy_txt) = effects.copy_text {
                            copy_to_clipboard(&mut client, &copy_txt);
                        }
                        if effects.refresh_home {
                            state.home_files = list_home_files();
                        }
                        if effects.save_active {
                            save_active_tab(&mut state, LogActor::Agent);
                        }
                        if let Some(open_p) = effects.open_path {
                            open_path_from_disk(&mut state, &open_p, LogActor::Agent);
                        }
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ptr = PointerUi::default();
                            drag_win = None;
                            selecting_editor = false;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) => {
                        shift_down = (k.modifiers & MOD_SHIFT) != 0;
                        if k.flags & KEY_FLAG_DOWN != 0 {
                            if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                                log_exit(&mut state, &mut client, win.wid, "alt_f4");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            redraw |= handle_key(&mut client, &mut state, k.vk, k.modifiers, k.input);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = state.hit_test(p.x, p.y);
                            ptr.hover = hit;
                            ptr.pressed = hit;
                            match hit {
                                Some(HitTarget::EditorArea) => {
                                    state.focus = FocusTarget::Editor;
                                    state.place_cursor_from_pixel(p.x, p.y, shift_down);
                                    selecting_editor = true;
                                }
                                Some(HitTarget::FindInput) => {
                                    state.focus = FocusTarget::FindInput;
                                }
                                Some(HitTarget::ReplaceInput) => {
                                    state.focus = FocusTarget::ReplaceInput;
                                }
                                Some(HitTarget::Scrollbar) => {
                                    let sb = Layout::scrollbar_rect(
                                        state.find_bar_open,
                                        state.open_drawer_open,
                                    );
                                    let rows = state.visual_rows_for_active().len();
                                    let vis = Layout::visible_rows(state.find_bar_open);
                                    let max_s = rows.saturating_sub(vis);
                                    let h = sb.height().max(1);
                                    let rel = (p.y - sb.top).clamp(0, h) as usize;
                                    state.doc_mut().scroll_y = (rel * max_s) / (h as usize);
                                }
                                None if win.is_in_titlebar(p.x, p.y) => {
                                    drag_win = Some((p.x, p.y));
                                }
                                _ => {}
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = drag_win {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else if selecting_editor && (p.buttons & MK_LBUTTON != 0) {
                                state.place_cursor_from_pixel(p.x, p.y, true);
                                state.ensure_cursor_visible();
                                redraw = true;
                            } else {
                                let hit = state.hit_test(p.x, p.y);
                                if ptr.hover != hit {
                                    ptr.hover = hit;
                                    let _ = client.set_cursor(cursor_for_hit(hit));
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = ptr.pressed.take() {
                                let hit = state.hit_test(p.x, p.y);
                                ptr.hover = hit;
                                if hit == Some(target) {
                                    handle_click(&mut client, &mut state, target);
                                }
                                redraw = true;
                            }
                            drag_win = None;
                            selecting_editor = false;
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            let step = if p.wheel > 0 {
                                -3
                            } else if p.wheel < 0 {
                                3
                            } else {
                                0
                            };
                            if step != 0 {
                                if Layout::tabbar_rect().contains_point(p.x, p.y) {
                                    if step < 0 {
                                        state.tab_scroll = state.tab_scroll.saturating_sub(1);
                                    } else {
                                        let max_ts = state
                                            .tabs
                                            .len()
                                            .saturating_sub(crate::engine::MAX_VISIBLE_TABS);
                                        state.tab_scroll = (state.tab_scroll + 1).min(max_ts);
                                    }
                                    state.sem_log.log_human(
                                        ts,
                                        semantic::ID_TAB_BASE,
                                        "wheel.tabs",
                                        "Tab Bar",
                                        &format!("scroll={}", state.tab_scroll),
                                    );
                                } else if state.open_drawer_open
                                    && Layout::drawer_rect(state.find_bar_open)
                                        .contains_point(p.x, p.y)
                                {
                                    state.scroll_drawer(if step < 0 { -1 } else { 1 });
                                    state.sem_log.log_human(
                                        ts,
                                        semantic::ID_DRAWER_SCROLL,
                                        "wheel.drawer",
                                        "Home Files List",
                                        &format!("scroll={}", state.drawer_scroll),
                                    );
                                } else {
                                    state.scroll_editor(step);
                                    let sy = state.doc().scroll_y;
                                    state.sem_log.log_human(
                                        ts,
                                        semantic::ID_EDITOR_DOC,
                                        "wheel.scroll",
                                        "Editor",
                                        &format!("line={}", sy + 1),
                                    );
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
                draw_frame(&mut client, &mut win, &font, &state, ptr);
            }
            if redraw || (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                semantic::build_semantic_tree(&state).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
            }
            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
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
        let st = engine::CodePadState::new(None);
        println!("{}", semantic::schema_json(&st));
    }
}
