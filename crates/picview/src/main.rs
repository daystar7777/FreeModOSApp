//! PicView Image Viewer — 100% original MIT-licensed native FreeModOS `uitk` image viewer.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod decode;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use app_semantic::{dispatch_semantic_act, is_alt_f4, SemanticOutcome};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_DOWN, VK_END, VK_ESCAPE,
        VK_HOME, VK_LEFT, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::decode::{decode_image, ImageFormat};
    use crate::engine::{
        hit_test, layout, AppState, FocusArea, Hit, Layout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{build_semantic_tree, handle_semantic_act_with_effect, SemanticEffect};
    use crate::ui::draw_app;

    const MAX_SCAN_FILE_BYTES: usize = 2 * 1024 * 1024;
    const MAX_SCAN_PER_RUN: usize = 24;

    fn read_file_capped(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
        let mut st = abi::FileStat::EMPTY;
        if syscall::fstat(fd, &mut st).is_ok() {
            if st.is_dir != 0 || (st.size as usize) > max_bytes {
                let _ = syscall::close(fd);
                return None;
            }
        }
        let mut out = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match syscall::read(fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len().saturating_add(n) > max_bytes {
                        let _ = syscall::close(fd);
                        return None;
                    }
                    out.extend_from_slice(&chunk[..n]);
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

    fn scan_dir_images(
        dir: &str,
        label_prefix: Option<&str>,
        state: &mut AppState,
        added: &mut usize,
        recurse_apps: bool,
    ) {
        if *added >= MAX_SCAN_PER_RUN {
            return;
        }
        let Ok(fd) = syscall::open(dir.as_bytes(), abi::O_RDONLY | abi::O_DIRECTORY) else {
            return;
        };
        let mut subdirs: Vec<(String, String)> = Vec::new();
        let mut ent = abi::DirEntryEx::EMPTY;
        let mut seen = 0usize;
        while seen < 96 && *added < MAX_SCAN_PER_RUN {
            match syscall::readdir_ex(fd, &mut ent) {
                Ok(true) => {
                    seen += 1;
                    let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                        continue;
                    };
                    if name.is_empty() || name == "." || name == ".." {
                        continue;
                    }
                    if ent.is_dir != 0 {
                        if recurse_apps && subdirs.len() < 32 {
                            subdirs.push((String::from(name), format!("{}/{}", dir, name)));
                        }
                        continue;
                    }
                    let Some(hint) = ImageFormat::from_name(name) else {
                        continue;
                    };
                    let full = format!("{}/{}", dir, name);
                    if state.gallery.iter().any(|g| g.path == full) {
                        continue;
                    }
                    let Some(raw) = read_file_capped(&full, MAX_SCAN_FILE_BYTES) else {
                        continue;
                    };
                    let raw_len = raw.len();
                    let Some((img, fmt)) = decode_image(&raw, Some(hint)) else {
                        continue;
                    };
                    let display_name = match label_prefix {
                        Some(prefix) => format!("{}/{}", prefix, name),
                        None => String::from(name),
                    };
                    if state.add_loaded_file(display_name, full, fmt, raw_len, img) {
                        *added += 1;
                    }
                }
                _ => break,
            }
        }
        let _ = syscall::close(fd);

        for (sub_name, sub_path) in subdirs {
            if *added >= MAX_SCAN_PER_RUN {
                break;
            }
            scan_dir_images(&sub_path, Some(&sub_name), state, added, false);
        }
    }

    fn scan_home_and_apps(state: &mut AppState, l: &Layout, select_new: bool) {
        let mut added = 0usize;
        let prev_len = state.gallery.len();
        for dir in ["/home", "/home/Pictures", "/home/Downloads", "/home/.appdata/imgbatch/out"] {
            scan_dir_images(dir, None, state, &mut added, false);
        }
        scan_dir_images("/home/apps", None, state, &mut added, true);

        if added > 0 {
            if select_new {
                state.select_index(prev_len, l.canvas);
            } else {
                state.refresh_status(l.canvas);
            }
            state.status = format!(
                "Loaded {} image(s) from /home & /home/apps ({} in gallery)",
                added,
                state.gallery.len()
            );
        } else if select_new {
            state.status = format!(
                "Scanned /home & /home/apps - no new PNG/BMP/PPM/TGA files ({} in gallery)",
                state.gallery.len()
            );
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Pan(i32, i32),
    }

    fn handle_click(state: &mut AppState, hit: Hit, l: &Layout) -> bool {
        match hit {
            Hit::Prev => state.prev_image(l.canvas),
            Hit::Next => state.next_image(l.canvas),
            Hit::ZoomOut => state.zoom_out(l.canvas),
            Hit::ZoomFit => state.zoom_fit(l.canvas),
            Hit::Zoom100 => state.zoom_100(l.canvas),
            Hit::ZoomIn => state.zoom_in(l.canvas),
            Hit::RotateCcw => state.rotate_ccw(l.canvas),
            Hit::RotateCw => state.rotate_cw(l.canvas),
            Hit::FlipH => state.toggle_flip_h(l.canvas),
            Hit::FlipV => state.toggle_flip_v(l.canvas),
            Hit::FilterMode => state.toggle_filter(l.canvas),
            Hit::InfoHud => state.toggle_hud(l.canvas),
            Hit::ScanHome => scan_home_and_apps(state, l, true),
            Hit::Canvas => {
                state.focus = FocusArea::Canvas;
            }
            Hit::StripPrev => state.scroll_strip(-1),
            Hit::StripNext => state.scroll_strip(1),
            Hit::GalleryItem(idx) => {
                state.focus = FocusArea::Filmstrip;
                state.select_index(idx, l.canvas);
            }
        }
        true
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, l: &Layout) -> bool {
        let alt = (mods & MOD_ALT) != 0;
        let shift = (mods & MOD_SHIFT) != 0;
        if alt {
            return false;
        }
        match vk {
            VK_LEFT | VK_UP => {
                state.prev_image(l.canvas);
                return true;
            }
            VK_RIGHT | VK_DOWN | VK_SPACE => {
                state.next_image(l.canvas);
                return true;
            }
            VK_HOME => {
                state.select_index(0, l.canvas);
                return true;
            }
            VK_END => {
                if !state.gallery.is_empty() {
                    state.select_index(state.gallery.len() - 1, l.canvas);
                }
                return true;
            }
            VK_TAB => {
                state.focus = match state.focus {
                    FocusArea::Canvas => FocusArea::Filmstrip,
                    FocusArea::Filmstrip => FocusArea::Canvas,
                };
                return true;
            }
            VK_ESCAPE => {
                state.reset_view(l.canvas);
                return true;
            }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'+' | b'=' => state.zoom_in(l.canvas),
            b'-' | b'_' => state.zoom_out(l.canvas),
            b'0' | b'f' => state.zoom_fit(l.canvas),
            b'1' => state.zoom_100(l.canvas),
            b'r' => {
                if shift {
                    state.rotate_ccw(l.canvas);
                } else {
                    state.rotate_cw(l.canvas);
                }
            }
            b'l' => state.rotate_ccw(l.canvas),
            b'h' => state.toggle_flip_h(l.canvas),
            b'v' => state.toggle_flip_v(l.canvas),
            b'b' | b's' => state.toggle_filter(l.canvas),
            b'i' => state.toggle_hud(l.canvas),
            b'o' => scan_home_and_apps(state, l, true),
            _ => return false,
        }
        true
    }

    pub fn main(_args: &[u8]) -> i32 {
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
            "PicView Image Viewer",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l = layout();
        let mut state = AppState::new();
        // Auto-scan /home & /home/apps on launch while keeping the crisp built-in showcase active
        scan_home_and_apps(&mut state, &l, false);

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_app(&mut client, &mut win, &font, &state, &l, hovered);
        build_semantic_tree(&state, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);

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
                            drag = None;
                            hovered = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mutated =
                            dispatch_semantic_act(act, &win, &mut client, |nid, action| {
                                let (outcome, effect) =
                                    handle_semantic_act_with_effect(&mut state, &l, nid, action);
                                if outcome == SemanticOutcome::Ok && effect == SemanticEffect::ScanHome
                                {
                                    scan_home_and_apps(&mut state, &l, true);
                                }
                                outcome
                            });
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if k.vk == VK_ESCAPE && drag.is_some() {
                            drag = None;
                            redraw = true;
                        } else {
                            redraw |= handle_key(&mut state, k.vk, k.modifiers, &l);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) =
                                hit_test(&l, p.x, p.y, state.strip_scroll, state.gallery.len())
                            {
                                redraw |= handle_click(&mut state, hit, &l);
                                if hit == Hit::Canvas {
                                    drag = Some(DragMode::Pan(p.x, p.y));
                                } else {
                                    drag = None;
                                }
                            } else if win.is_in_titlebar(p.x, p.y) {
                                drag = Some(DragMode::Window(p.x, p.y));
                            }
                        }
                        POINTER_KIND_MOVE => match drag {
                            Some(DragMode::Window(dx, dy)) => {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                            Some(DragMode::Pan(lx, ly)) => {
                                let dx = p.x - lx;
                                let dy = p.y - ly;
                                if dx != 0 || dy != 0 {
                                    state.pan_by(dx, dy, l.canvas);
                                    drag = Some(DragMode::Pan(p.x, p.y));
                                    redraw = true;
                                }
                            }
                            None => {
                                let next_h = hit_test(
                                    &l,
                                    p.x,
                                    p.y,
                                    state.strip_scroll,
                                    state.gallery.len(),
                                );
                                if next_h != hovered {
                                    hovered = next_h;
                                    redraw = true;
                                }
                            }
                        },
                        POINTER_KIND_UP => {
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.canvas.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.zoom_in(l.canvas);
                                } else if p.wheel < 0 {
                                    state.zoom_out(l.canvas);
                                }
                                redraw = true;
                            } else if l.filmstrip.contains_point(p.x, p.y) {
                                let step = if p.wheel > 0 { -1 } else { 1 };
                                state.scroll_strip(step);
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                draw_app(&mut client, &mut win, &font, &state, &l, hovered);
            }
            if redraw || (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                build_semantic_tree(&state, &l).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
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
