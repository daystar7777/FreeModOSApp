//! GitDesk — Native FreeModOS `uitk` Rust Git Workbench.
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
mod sha1;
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
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_DOWN, VK_ESCAPE, VK_LEFT,
        VK_NEXT, VK_PRIOR, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{now_ms, FocusField, Workbench};
    use crate::layout::{HitTarget, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::semantic;
    use crate::ui;

    const APPDATA_ROOT: &str = "/home/.appdata";
    const APPDATA_DIR: &str = "/home/.appdata/gitdesk";
    const STATE_FILE: &str = "/home/.appdata/gitdesk/state.gds";

    fn ensure_appdata_dir() {
        let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
        let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
    }

    fn load_state(wb: &mut Workbench) {
        let Ok(fd) = syscall::open(STATE_FILE.as_bytes(), abi::O_RDONLY) else {
            return;
        };
        let mut buf = Vec::new();
        let mut chunk = [0u8; 2048];
        loop {
            match syscall::read(fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if buf.len() + n > 256 * 1024 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                Err(_) => break,
            }
        }
        let _ = syscall::close(fd);
        if let Ok(text) = core::str::from_utf8(&buf) {
            if wb.apply_serialized_state(text) {
                wb.status_msg = String::from("Restored saved workspace state");
                wb.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "state.load",
                    STATE_FILE,
                    &format!("{} B", buf.len()),
                );
            }
        }
    }

    fn save_state(wb: &mut Workbench, actor: LogActor) {
        ensure_appdata_dir();
        let data = wb.serialize_state();
        let flags = abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC;
        let ts = now_ms();
        match syscall::open(STATE_FILE.as_bytes(), flags) {
            Ok(fd) => {
                let ok = userlib::io::write_all(fd, data.as_bytes()).is_ok();
                let _ = syscall::close(fd);
                if ok {
                    wb.sem_log.log_file(
                        ts,
                        actor,
                        "state.save",
                        STATE_FILE,
                        &format!("{} B", data.len()),
                    );
                } else {
                    wb.sem_log.log_error(
                        ts,
                        semantic::node_id::SAVE_STATE,
                        "state.save",
                        STATE_FILE,
                        "write failed",
                    );
                }
            }
            Err(_) => {
                wb.sem_log.log_error(
                    ts,
                    semantic::node_id::SAVE_STATE,
                    "state.save",
                    STATE_FILE,
                    "open failed",
                );
            }
        }
        wb.dirty_persist = false;
    }

    fn log_exit(wb: &mut Workbench, client: &mut GuiClient, wid: u32, reason: &str) {
        wb.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "gitdesk",
            reason,
        );
        let _ = wb.sem_log.flush_to_os(client, wid);
    }

    fn scan_home_dir() -> Vec<(String, String)> {
        let mut out = Vec::new();
        let Ok(fd) = syscall::open(b"/home", abi::O_RDONLY | abi::O_DIRECTORY) else {
            return out;
        };
        let mut ent = abi::DirEntryEx::EMPTY;
        while let Ok(true) = syscall::readdir_ex(fd, &mut ent) {
            let name_bytes = ent.name_bytes();
            let Ok(name) = core::str::from_utf8(name_bytes) else {
                continue;
            };
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            let full = format!("/home/{}", name);
            if ent.is_dir != 0 {
                out.push((format!("{}/", name), format!("# Directory {}\n", full)));
            } else {
                let preview = read_small_text_file(&full)
                    .unwrap_or_else(|| format!("# File {} ({} bytes)\n", full, ent.size));
                out.push((String::from(name), preview));
            }
            if out.len() >= 16 {
                break;
            }
        }
        let _ = syscall::close(fd);
        out
    }

    fn read_small_text_file(path: &str) -> Option<String> {
        let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
        let mut buf = [0u8; 1024];
        let n = syscall::read(fd, &mut buf).ok()?;
        let _ = syscall::close(fd);
        let s = core::str::from_utf8(&buf[..n]).ok()?;
        if s.bytes().any(|b| b == 0) {
            return None;
        }
        Some(String::from(s))
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        wb: &Workbench,
        hover: Option<HitTarget>,
    ) {
        {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, wb, win.active, hover);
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
            "GitDesk - freemodos-kernel (main)",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut wb = Workbench::new();
        load_state(&mut wb);

        let mut hover: Option<HitTarget> = None;
        let mut pressed: Option<HitTarget> = None;
        let mut drag: Option<(i32, i32)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        let mut last_title = wb.window_title();
        let _ = client.set_title(win.wid, &last_title);

        draw_frame(&mut client, &mut win, &font, &wb, hover);
        semantic::build_semantic_tree(&wb).commit_if_changed(&mut client, &win, &mut semantic_hash);
        let _ = wb.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        if wb.dirty_persist {
                            save_state(&mut wb, LogActor::App);
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if wb.dirty_persist {
                            save_state(&mut wb, LogActor::Human);
                        }
                        log_exit(&mut wb, &mut client, win.wid, "close_request");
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
                        let pre_tree = semantic::build_semantic_tree(&wb);
                        let act_id = act.act_id;
                        let ts = now_ms();
                        let mut do_scan = false;
                        let mut do_save = false;
                        let mut copy_sha: Option<String> = None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut wb.sem_log,
                            SemanticLogger::new("gitdesk"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, a| {
                                let eff = semantic::handle_semantic_act(&mut wb, nid, a);
                                do_scan |= eff.scan_home;
                                do_save |= eff.save_now;
                                if let Some(sha) = eff.copied_sha {
                                    copy_sha = Some(sha);
                                }
                                eff.outcome
                            },
                        );
                        let inner_logs = core::mem::replace(&mut wb.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            wb.sem_log.record(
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
                            if do_scan {
                                let entries = scan_home_dir();
                                wb.update_home_scan(entries);
                            }
                            if let Some(sha) = copy_sha {
                                let _ = clipboard::fs_set_text(&sha);
                            }
                            if do_save || wb.dirty_persist {
                                save_state(&mut wb, LogActor::Agent);
                            }
                            redraw = true;
                        }
                        let _ = wb.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            if wb.dirty_persist {
                                save_state(&mut wb, LogActor::Human);
                            }
                            log_exit(&mut wb, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let ts = now_ms();
                        let ctrl = (k.modifiers & MOD_CTRL) != 0;
                        let shift = (k.modifiers & MOD_SHIFT) != 0;
                        match k.vk {
                            VK_ESCAPE => {
                                if wb.handle_escape() {
                                    wb.sem_log.log_human(ts, NID_APP_CTL, "key.escape", "GitDesk", "ok");
                                    redraw = true;
                                }
                            }
                            VK_TAB => {
                                if wb.handle_tab_key(shift, ctrl) {
                                    wb.sem_log.log_human(ts, NID_APP_CTL, "key.tab", "GitDesk", "focus");
                                    redraw = true;
                                }
                            }
                            VK_UP => {
                                wb.move_selection(-1);
                                wb.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "GitDesk", "up");
                                redraw = true;
                            }
                            VK_DOWN => {
                                wb.move_selection(1);
                                wb.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "GitDesk", "down");
                                redraw = true;
                            }
                            VK_LEFT if wb.focus == FocusField::None => {
                                if wb.switch_pane_horizontal(-1) {
                                    wb.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "GitDesk", "left");
                                    redraw = true;
                                }
                            }
                            VK_RIGHT if wb.focus == FocusField::None => {
                                if wb.switch_pane_horizontal(1) {
                                    wb.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "GitDesk", "right");
                                    redraw = true;
                                }
                            }
                            VK_PRIOR => {
                                wb.scroll_diff(-6);
                                wb.sem_log.log_human(ts, semantic::node_id::DIFF_PREVIEW, "key.scroll", "Diff", "pgup");
                                redraw = true;
                            }
                            VK_NEXT => {
                                wb.scroll_diff(6);
                                wb.sem_log.log_human(ts, semantic::node_id::DIFF_PREVIEW, "key.scroll", "Diff", "pgdn");
                                redraw = true;
                            }
                            _ => {
                                if let Some(ch) = vk_to_ascii(k.vk, k.modifiers) {
                                    if wb.handle_ascii(ch, ctrl) {
                                        if ctrl || wb.focus == FocusField::None {
                                            let msg = wb.status_msg.clone();
                                            wb.sem_log.log_human(ts, NID_APP_CTL, "key.shortcut", "GitDesk", &msg);
                                        }
                                        redraw = true;
                                        if wb.dirty_persist {
                                            save_state(&mut wb, LogActor::Human);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if wb.dirty_persist {
                                    save_state(&mut wb, LogActor::Human);
                                }
                                log_exit(&mut wb, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                drag = Some((p.x, p.y));
                                pressed = None;
                            } else {
                                let target = wb.hit_test(p.x, p.y);
                                hover = target;
                                pressed = target;
                                if target.is_none() {
                                    wb.focus = FocusField::None;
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
                            } else {
                                let h = wb.hit_test(p.x, p.y);
                                if h != hover {
                                    hover = h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = pressed.take() {
                                let released = wb.hit_test(p.x, p.y);
                                hover = released;
                                if released == Some(target) {
                                    let ts = now_ms();
                                    let (changed, do_scan, do_save, copy_sha) =
                                        wb.handle_click(target);
                                    let msg = wb.status_msg.clone();
                                    wb.sem_log.log_human(
                                        ts,
                                        NID_APP_CTL,
                                        "ui.click",
                                        &format!("{target:?}"),
                                        &msg,
                                    );
                                    if do_scan {
                                        let entries = scan_home_dir();
                                        wb.update_home_scan(entries);
                                    }
                                    if let Some(sha) = copy_sha {
                                        let _ = clipboard::fs_set_text(&sha);
                                    }
                                    if do_save || wb.dirty_persist {
                                        save_state(&mut wb, LogActor::Human);
                                    }
                                    redraw |= changed;
                                } else {
                                    redraw = true;
                                }
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let step = if p.wheel > 0 { -3 } else { 3 };
                            wb.scroll_at(p.x, p.y, step);
                            wb.sem_log.log_human(
                                now_ms(),
                                semantic::node_id::DIFF_PREVIEW,
                                "wheel.scroll",
                                "Viewport",
                                &format!("delta={step}"),
                            );
                            redraw = true;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                let next_title = wb.window_title();
                if next_title != last_title {
                    let _ = client.set_title(win.wid, &next_title);
                    last_title = next_title;
                }
                draw_frame(&mut client, &mut win, &font, &wb, hover);
                semantic::build_semantic_tree(&wb).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                semantic::build_semantic_tree(&wb).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            }
            let _ = wb.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                if wb.dirty_persist {
                    save_state(&mut wb, LogActor::App);
                }
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let wb = engine::Workbench::new();
        println!("{}", semantic::schema_json(&wb));
    }
}
