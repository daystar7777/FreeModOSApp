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

    use gui_core::Font8x16;
    use uitk::{clipboard, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_DOWN, VK_END, VK_HOME, VK_LEFT,
        VK_NEXT, VK_PRIOR, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{DiffMergeApp, FocusArea, Preset};
    use crate::layout::{HitTarget, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::semantic;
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

    fn perform_load_home(app: &mut DiffMergeApp) {
        if let Some((ln, ltxt, rn, rtxt)) = try_load_any_two_home_files() {
            let note = format!("Loaded {} vs {}", ln, rn);
            app.load_external_pair(&ln, &ltxt, &rn, &rtxt, Preset::HomeSamples, &note);
        } else {
            app.load_builtin_preset(Preset::HomeSamples);
            app.status_msg = String::from(
                "Loaded built-in /home samples (/home/sample.txt & sample2.txt absent)",
            );
        }
    }

    fn perform_save_merged(app: &mut DiffMergeApp) {
        let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
        let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
        let content = app.merged_right_text();
        let flags = abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC;
        let ok = match syscall::open(MERGED_OUT_PATH.as_bytes(), flags) {
            Ok(fd) => {
                let wr = userlib::io::write_all(fd, content.as_bytes()).is_ok();
                let _ = syscall::close(fd);
                wr
            }
            Err(_) => false,
        };
        app.mark_save_outcome(ok, content.len(), MERGED_OUT_PATH);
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
        }

        let mut hover: Option<HitTarget> = None;
        let mut pressed: Option<HitTarget> = None;
        let mut drag: Option<(i32, i32)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_frame(&mut client, &mut win, &font, &app, hover);
        semantic::build_semantic_tree(&app).commit_if_changed(&mut client, &win, &mut semantic_hash);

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
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            hover = None;
                            pressed = None;
                            drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mut do_load = false;
                        let mut do_save = false;
                        let mutated = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, a| {
                                let eff = semantic::handle_semantic_act(&mut app, nid, a);
                                do_load |= eff.load_home;
                                do_save |= eff.save_merged;
                                eff.outcome
                            },
                        );
                        if mutated {
                            if do_load {
                                perform_load_home(&mut app);
                            }
                            if do_save {
                                perform_save_merged(&mut app);
                            }
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let ctrl = (k.modifiers & MOD_CTRL) != 0;
                        match k.vk {
                            VK_UP => {
                                if app.scroll_by(-1) {
                                    redraw = true;
                                }
                            }
                            VK_DOWN => {
                                if app.scroll_by(1) {
                                    redraw = true;
                                }
                            }
                            VK_PRIOR => {
                                if app.scroll_by(-12) {
                                    redraw = true;
                                }
                            }
                            VK_NEXT => {
                                if app.scroll_by(12) {
                                    redraw = true;
                                }
                            }
                            VK_HOME => {
                                if app.scroll_home() {
                                    redraw = true;
                                }
                            }
                            VK_END => {
                                if app.scroll_end() {
                                    redraw = true;
                                }
                            }
                            VK_LEFT => {
                                if app.hscroll_by(-4) {
                                    redraw = true;
                                }
                            }
                            VK_RIGHT => {
                                if app.hscroll_by(4) {
                                    redraw = true;
                                }
                            }
                            VK_TAB => {
                                if app.toggle_view_mode() {
                                    redraw = true;
                                }
                            }
                            _ => {
                                if let Some(ch) = vk_to_ascii(k.vk, k.modifiers) {
                                    let eff = app.handle_ascii(ch, ctrl);
                                    if eff.load_home {
                                        perform_load_home(&mut app);
                                    }
                                    if eff.save_merged {
                                        perform_save_merged(&mut app);
                                    }
                                    if eff.copy_patch {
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
                                    }
                                    redraw |= eff.changed;
                                }
                            }
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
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
                                    let _ = app.handle_click(HitTarget::Minimap, p.y);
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
                                redraw |= eff.changed;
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
                                            perform_load_home(&mut app);
                                        }
                                        if eff.save_merged {
                                            perform_save_merged(&mut app);
                                        }
                                        redraw |= eff.changed;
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
