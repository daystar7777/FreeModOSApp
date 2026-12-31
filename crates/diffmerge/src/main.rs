//! DiffMerge Studio — 100% original MIT-licensed native FreeModOS `uitk` Visual Diff & Merge Tool.
//! Compiles on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod diff;
mod engine;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
    use gui_core::Font8x16;
    use uitk::{clipboard, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_DOWN, VK_END, VK_HOME, VK_LEFT,
        VK_NEXT, VK_PRIOR, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{now_ms, DiffMergeApp, FocusArea, Preset};
    use crate::layout::{HitTarget, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::semantic::{self, node_id};
    use crate::ui;

    const SAMPLE_LEFT_PATH: &str = "/home/sample.txt";
    const SAMPLE_RIGHT_PATH: &str = "/home/sample2.txt";
    const APPDATA_ROOT: &str = "/home/.appdata";
    const APPDATA_DIR: &str = "/home/.appdata/diffmerge";
    const MERGED_OUT_PATH: &str = "/home/.appdata/diffmerge/merged.txt";
    const MAX_FILE_BYTES: usize = 256 * 1024;

    fn read_utf8_file(path: &str) -> Option<String> {
        let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 2048];
        loop {
            match syscall::read(fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if buf.len().saturating_add(n) > MAX_FILE_BYTES {
                        let _ = syscall::close(fd);
                        return None;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        if buf.iter().any(|&b| b == 0) {
            return None;
        }
        String::from_utf8(buf).ok()
    }

    fn try_load_home_pair_strict() -> Option<(String, String, String, String)> {
        let left = read_utf8_file(SAMPLE_LEFT_PATH)?;
        let right = read_utf8_file(SAMPLE_RIGHT_PATH)?;
        Some((
            String::from(SAMPLE_LEFT_PATH),
            left,
            String::from(SAMPLE_RIGHT_PATH),
            right,
        ))
    }

    fn try_load_any_two_home_files() -> Option<(String, String, String, String)> {
        if let Some(pair) = try_load_home_pair_strict() {
            return Some(pair);
        }
        let fd = syscall::open(b"/home", abi::O_RDONLY | abi::O_DIRECTORY).ok()?;
        let mut names: Vec<String> = Vec::new();
        let mut ent = abi::DirEntryEx::EMPTY;
        while let Ok(true) = syscall::readdir_ex(fd, &mut ent) {
            if ent.is_dir != 0 {
                continue;
            }
            let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                continue;
            };
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            names.push(format!("/home/{}", name));
            if names.len() >= 16 {
                break;
            }
        }
        let _ = syscall::close(fd);
        names.sort();

        let mut loaded: Vec<(String, String)> = Vec::new();
        for p in names {
            if let Some(txt) = read_utf8_file(&p) {
                loaded.push((p, txt));
                if loaded.len() == 2 {
                    break;
                }
            }
        }
        if loaded.len() == 2 {
            let (p2, t2) = loaded.pop()?;
            let (p1, t1) = loaded.pop()?;
            Some((p1, t1, p2, t2))
        } else {
            None
        }
    }

    fn perform_load_home(app: &mut DiffMergeApp, actor: LogActor) {
        let ts = now_ms();
        if let Some((ln, ltxt, rn, rtxt)) = try_load_any_two_home_files() {
            let note = format!("Loaded {} vs {}", ln, rn);
            app.load_external_pair(&ln, &ltxt, &rn, &rtxt, Preset::HomeSamples, &note);
            app.sem_log.log_file(
                ts,
                actor,
                "file.load",
                &ln,
                &format!("vs {} ({} hunks)", rn, app.diff.hunks.len()),
            );
        } else {
            app.load_builtin_preset(Preset::HomeSamples);
            app.status_msg = String::from(
                "Loaded built-in /home samples (/home/sample.txt & sample2.txt absent)",
            );
            app.sem_log.log_file(
                ts,
                actor,
                "file.load_fallback",
                "/home",
                "built-in samples",
            );
        }
    }

    fn perform_load_paths(app: &mut DiffMergeApp, left_path: &str, right_path: &str, actor: LogActor) {
        let ts = now_ms();
        let Some(ltxt) = read_utf8_file(left_path) else {
            app.status_msg = format!("Load failed: cannot read {}", left_path);
            app.sem_log
                .log_error(ts, node_id::BTN_LOAD_HOME, "file.load", left_path, "read failed");
            return;
        };
        let Some(rtxt) = read_utf8_file(right_path) else {
            app.status_msg = format!("Load failed: cannot read {}", right_path);
            app.sem_log
                .log_error(ts, node_id::BTN_LOAD_HOME, "file.load", right_path, "read failed");
            return;
        };
        let note = format!("Loaded {} vs {}", left_path, right_path);
        app.load_external_pair(left_path, &ltxt, right_path, &rtxt, Preset::HomeSamples, &note);
        app.sem_log.log_file(
            ts,
            actor,
            "file.load",
            left_path,
            &format!("vs {} ({} hunks)", right_path, app.diff.hunks.len()),
        );
    }

    fn perform_save_merged(app: &mut DiffMergeApp, custom_path: Option<&str>, actor: LogActor) {
        let ts = now_ms();
        let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
        let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
        let out_path = custom_path.unwrap_or(MERGED_OUT_PATH);
        let content = app.merged_right_text();
        let flags = abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC;
        let ok = match syscall::open(out_path.as_bytes(), flags) {
            Ok(fd) => {
                let wr = userlib::io::write_all(fd, content.as_bytes()).is_ok();
                let _ = syscall::close(fd);
                wr
            }
            Err(_) => false,
        };
        app.mark_save_outcome(ok, content.len(), out_path);
        if ok {
            app.sem_log.log_file(
                ts,
                actor,
                "file.save",
                out_path,
                &format!("{}B {} lines", content.len(), app.right_lines.len()),
            );
        } else {
            app.sem_log
                .log_error(ts, node_id::BTN_SAVE_RIGHT, "file.save", out_path, "write failed");
        }
    }

    fn perform_copy_patch(app: &mut DiffMergeApp, actor: LogActor) {
        let ts = now_ms();
        let patch = app.unified_patch_text();
        if patch.is_empty() {
            app.status_msg = String::from("No diff patch to copy (files identical)");
        } else {
            let _ = clipboard::fs_set_text(&patch);
            app.status_msg = format!(
                "Copied unified patch ({} bytes) to clipboard",
                patch.len()
            );
        }
        app.sem_log.log_file(
            ts,
            actor,
            "patch.copy",
            "clipboard",
            &format!("{}B", patch.len()),
        );
    }

    fn log_exit(app: &mut DiffMergeApp, client: &mut GuiClient, wid: u32, reason: &str) {
        app.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "diffmerge",
            reason,
        );
        let _ = app.sem_log.flush_to_os(client, wid);
    }

    fn log_click_human(app: &mut DiffMergeApp, target: HitTarget) {
        let ts = now_ms();
        let (nid, verb, tgt) = match target {
            HitTarget::TabSideBySide => (node_id::TAB_SIDE_BY_SIDE, "view", "Side-by-Side"),
            HitTarget::TabUnified => (node_id::TAB_UNIFIED, "view", "Unified Patch"),
            HitTarget::PrevHunk => (node_id::BTN_PREV_HUNK, "hunk.prev", "Prev Hunk"),
            HitTarget::NextHunk => (node_id::BTN_NEXT_HUNK, "hunk.next", "Next Hunk"),
            HitTarget::CopyLeftToRight => (node_id::BTN_COPY_L2R, "merge.l2r", "Copy L->R"),
            HitTarget::CopyRightToLeft => (node_id::BTN_COPY_R2L, "merge.r2l", "Copy R->L"),
            HitTarget::SwapSides => (node_id::BTN_SWAP, "swap", "Swap Sides"),
            HitTarget::ToggleIgnoreSpace => {
                (node_id::CHK_IGNORE_WS, "ignore_ws", "Ignore Whitespace")
            }
            HitTarget::LoadHome => (node_id::BTN_LOAD_HOME, "load", "Load /home"),
            HitTarget::SaveRight => (node_id::BTN_SAVE_RIGHT, "save", "Save Right"),
            HitTarget::PresetRust => (node_id::PRESET_RUST, "preset", "Rust Refactor"),
            HitTarget::PresetConfig => (node_id::PRESET_CONFIG, "preset", "Config Diff"),
            HitTarget::PresetHome => (node_id::PRESET_HOME, "preset", "/home Samples"),
            HitTarget::UndoMerge => (node_id::BTN_UNDO, "undo", "Undo"),
            HitTarget::CenterMergeL2R(_) => (node_id::DIFF_VIEWPORT, "merge.l2r", "Gutter Merge"),
            HitTarget::SideRow(_) => (node_id::DOC_LEFT, "row.select", "Side Row"),
            HitTarget::UnifiedRow(_) => (node_id::DOC_UNIFIED, "row.select", "Unified Row"),
            HitTarget::Minimap => (node_id::MINIMAP_SLIDER, "scroll", "Minimap"),
            HitTarget::HunkCard(slot) => (
                node_id::HUNK_ITEM_BASE + slot as u32,
                "hunk.select",
                "Hunk Card",
            ),
        };
        let detail = app.status_msg.clone();
        app.sem_log.log_human(ts, nid, verb, tgt, &detail);
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        app: &DiffMergeApp,
        hover: Option<HitTarget>,
    ) {
        {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, app, win.active, hover);
        }
        let _ = client.commit_full(win);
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
            "DiffMerge Studio",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut app = DiffMergeApp::new();

        // On launch: load /home/sample.txt vs /home/sample2.txt if BOTH exist on disk;
        // otherwise keep the rich built-in multi-hunk Rust Refactor comparison preset.
        if let Some((ln, ltxt, rn, rtxt)) = try_load_home_pair_strict() {
            app.load_external_pair(
                &ln,
                &ltxt,
                &rn,
                &rtxt,
                Preset::HomeSamples,
                "Loaded /home/sample.txt vs /home/sample2.txt",
            );
            app.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "file.load",
                &ln,
                &format!("vs {} ({} hunks)", rn, app.diff.hunks.len()),
            );
        }

        let mut hover: Option<HitTarget> = None;
        let mut pressed: Option<HitTarget> = None;
        let mut drag: Option<(i32, i32)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_frame(&mut client, &mut win, &font, &app, hover);
        semantic::build_semantic_tree(&app).commit_if_changed(&mut client, &win, &mut semantic_hash);
        let _ = app.sem_log.flush_to_os(&mut client, win.wid);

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
                        log_exit(&mut app, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            hover = None;
                            pressed = None;
                            drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app);
                        let mut do_load = false;
                        let mut load_paths: Option<(String, String)> = None;
                        let mut do_save = false;
                        let mut save_path: Option<String> = None;
                        let mut do_copy_patch = false;
                        let mut log =
                            core::mem::replace(&mut app.sem_log, SemanticLogger::new("diffmerge"));
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, a| {
                                let eff = semantic::handle_semantic_act(&mut app, nid, a);
                                do_load |= eff.load_home;
                                if eff.load_paths.is_some() {
                                    load_paths = eff.load_paths;
                                }
                                do_save |= eff.save_merged;
                                if eff.save_path.is_some() {
                                    save_path = eff.save_path;
                                }
                                do_copy_patch |= eff.copy_patch;
                                eff.outcome
                            },
                        );
                        let domain_log = core::mem::replace(&mut app.sem_log, log);
                        semantic::merge_semantic_log(&mut app.sem_log, &domain_log);
                        if mutated {
                            if do_load {
                                perform_load_home(&mut app, LogActor::Agent);
                            }
                            if let Some((lp, rp)) = load_paths {
                                perform_load_paths(&mut app, &lp, &rp, LogActor::Agent);
                            }
                            if do_save {
                                perform_save_merged(
                                    &mut app,
                                    save_path.as_deref(),
                                    LogActor::Agent,
                                );
                            }
                            if do_copy_patch {
                                perform_copy_patch(&mut app, LogActor::Agent);
                            }
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut app, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let ctrl = (k.modifiers & MOD_CTRL) != 0;
                        let ts = now_ms();
                        match k.vk {
                            VK_UP => {
                                if app.scroll_by(-1) {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "scroll",
                                        "viewport",
                                        &format!("row={}", app.scroll_row),
                                    );
                                    redraw = true;
                                }
                            }
                            VK_DOWN => {
                                if app.scroll_by(1) {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "scroll",
                                        "viewport",
                                        &format!("row={}", app.scroll_row),
                                    );
                                    redraw = true;
                                }
                            }
                            VK_PRIOR => {
                                if app.scroll_by(-12) {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "scroll",
                                        "viewport",
                                        &format!("row={}", app.scroll_row),
                                    );
                                    redraw = true;
                                }
                            }
                            VK_NEXT => {
                                if app.scroll_by(12) {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "scroll",
                                        "viewport",
                                        &format!("row={}", app.scroll_row),
                                    );
                                    redraw = true;
                                }
                            }
                            VK_HOME => {
                                if app.scroll_home() {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "scroll",
                                        "viewport",
                                        "top",
                                    );
                                    redraw = true;
                                }
                            }
                            VK_END => {
                                if app.scroll_end() {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "scroll",
                                        "viewport",
                                        "bottom",
                                    );
                                    redraw = true;
                                }
                            }
                            VK_LEFT => {
                                if app.hscroll_by(-4) {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "hscroll",
                                        "viewport",
                                        &format!("col={}", app.hscroll_chars),
                                    );
                                    redraw = true;
                                }
                            }
                            VK_RIGHT => {
                                if app.hscroll_by(4) {
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::DIFF_VIEWPORT,
                                        "hscroll",
                                        "viewport",
                                        &format!("col={}", app.hscroll_chars),
                                    );
                                    redraw = true;
                                }
                            }
                            VK_TAB => {
                                if app.toggle_view_mode() {
                                    let detail = app.status_msg.clone();
                                    app.sem_log.log_human(
                                        ts,
                                        node_id::TAB_SIDE_BY_SIDE,
                                        "key.view",
                                        "View Mode",
                                        &detail,
                                    );
                                    redraw = true;
                                }
                            }
                            _ => {
                                if let Some(ch) = vk_to_ascii(k.vk, k.modifiers) {
                                    let eff = app.handle_ascii(ch, ctrl);
                                    if eff.load_home {
                                        perform_load_home(&mut app, LogActor::Human);
                                    }
                                    if eff.save_merged {
                                        perform_save_merged(&mut app, None, LogActor::Human);
                                    }
                                    if eff.copy_patch {
                                        perform_copy_patch(&mut app, LogActor::Human);
                                    }
                                    if eff.changed {
                                        let detail = app.status_msg.clone();
                                        app.sem_log.log_human(
                                            ts,
                                            NID_APP_CTL,
                                            "key.shortcut",
                                            "DiffMerge",
                                            &detail,
                                        );
                                        redraw = true;
                                    }
                                }
                            }
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut app, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                drag = Some((p.x, p.y));
                                pressed = None;
                            } else {
                                let target = app.hit_test(p.x, p.y);
                                hover = target;
                                pressed = target;
                                if target.is_none() {
                                    app.focus = FocusArea::None;
                                } else if target == Some(HitTarget::Minimap) {
                                    let eff = app.handle_click(HitTarget::Minimap, p.y);
                                    if eff.changed {
                                        log_click_human(&mut app, HitTarget::Minimap);
                                    }
                                }
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = drag {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else if pressed == Some(HitTarget::Minimap)
                                && (p.buttons & MK_LBUTTON) != 0
                            {
                                let eff = app.handle_click(HitTarget::Minimap, p.y);
                                if eff.changed {
                                    log_click_human(&mut app, HitTarget::Minimap);
                                    redraw = true;
                                }
                            } else {
                                let h = app.hit_test(p.x, p.y);
                                if h != hover {
                                    hover = h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = pressed.take() {
                                if target != HitTarget::Minimap {
                                    let released = app.hit_test(p.x, p.y);
                                    hover = released;
                                    if released == Some(target) {
                                        let eff = app.handle_click(target, p.y);
                                        if eff.load_home {
                                            perform_load_home(&mut app, LogActor::Human);
                                        }
                                        if eff.save_merged {
                                            perform_save_merged(&mut app, None, LogActor::Human);
                                        }
                                        if eff.changed {
                                            log_click_human(&mut app, target);
                                            redraw = true;
                                        }
                                    } else {
                                        redraw = true;
                                    }
                                }
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let step = if p.wheel > 0 { -3 } else { 3 };
                            if app.scroll_by(step) {
                                app.sem_log.log_human(
                                    now_ms(),
                                    node_id::DIFF_VIEWPORT,
                                    "wheel.scroll",
                                    "viewport",
                                    &format!("row={}", app.scroll_row),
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
                draw_frame(&mut client, &mut win, &font, &app, hover);
                semantic::build_semantic_tree(&app).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                semantic::build_semantic_tree(&app).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            }
            let _ = app.sem_log.flush_to_os(&mut client, win.wid);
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
        let app = engine::DiffMergeApp::new();
        println!("{}", semantic::schema_json(&app));
    }
}
