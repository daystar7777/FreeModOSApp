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

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
        SemanticOutcome,
    };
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
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act_with_effect, SemanticEffect, NID_APP_CTL,
        NID_CANVAS, NID_FILMSTRIP_LIST, NID_FILTER_MODE, NID_FLIP_H, NID_FLIP_V,
        NID_GALLERY_ITEM_BASE, NID_INFO_HUD, NID_NEXT, NID_PREV, NID_ROTATE_CCW, NID_ROTATE_CW,
        NID_SCAN_HOME, NID_STRIP_NEXT, NID_STRIP_PREV, NID_ZOOM_100, NID_ZOOM_FIT, NID_ZOOM_IN,
        NID_ZOOM_OUT,
    };
    use crate::ui::draw_app;

    const MAX_SCAN_FILE_BYTES: usize = 2 * 1024 * 1024;
    const MAX_SCAN_PER_RUN: usize = 24;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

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
        actor: LogActor,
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
                        state.sem_log.log_error(
                            now_ms(),
                            NID_SCAN_HOME,
                            "image.read",
                            &full,
                            "read failed or too large",
                        );
                        continue;
                    };
                    let raw_len = raw.len();
                    let Some((img, fmt)) = decode_image(&raw, Some(hint)) else {
                        state.sem_log.log_error(
                            now_ms(),
                            NID_SCAN_HOME,
                            "image.decode",
                            &full,
                            "unsupported or corrupt image",
                        );
                        continue;
                    };
                    let (iw, ih) = (img.width, img.height);
                    let display_name = match label_prefix {
                        Some(prefix) => format!("{}/{}", prefix, name),
                        None => String::from(name),
                    };
                    if state.add_loaded_file(display_name, full.clone(), fmt, raw_len, img) {
                        *added += 1;
                        state.sem_log.log_file(
                            now_ms(),
                            actor,
                            "image.load",
                            &full,
                            &format!("{}x{} {} {}B", iw, ih, fmt.label(), raw_len),
                        );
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
            scan_dir_images(&sub_path, Some(&sub_name), state, added, false, actor);
        }
    }

    fn scan_home_and_apps(state: &mut AppState, l: &Layout, select_new: bool, actor: LogActor) {
        let mut added = 0usize;
        let prev_len = state.gallery.len();
        for dir in [
            "/home",
            "/home/Pictures",
            "/home/Downloads",
            "/home/.appdata/imgbatch/out",
        ] {
            scan_dir_images(dir, None, state, &mut added, false, actor);
        }
        scan_dir_images("/home/apps", None, state, &mut added, true, actor);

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
            state.sem_log.log_file(
                now_ms(),
                actor,
                "gallery.scan",
                "/home",
                &format!("added={} total={}", added, state.gallery.len()),
            );
        } else if select_new {
            state.status = format!(
                "Scanned /home & /home/apps - no new PNG/BMP/PPM/TGA files ({} in gallery)",
                state.gallery.len()
            );
            state.sem_log.log_file(
                now_ms(),
                actor,
                "gallery.scan",
                "/home",
                &format!("added=0 total={}", state.gallery.len()),
            );
        }
    }

    fn log_exit(state: &mut AppState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "picview",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Pan(i32, i32),
    }

    fn handle_click(state: &mut AppState, hit: Hit, l: &Layout) -> bool {
        let ts = now_ms();
        match hit {
            Hit::Prev => {
                state.prev_image(l.canvas);
                let name = state
                    .active_item()
                    .map(|i| i.name.clone())
                    .unwrap_or_default();
                state
                    .sem_log
                    .log_human(ts, NID_PREV, "gallery.prev", &name, &format!("{}/{}", state.selected + 1, state.gallery.len()));
            }
            Hit::Next => {
                state.next_image(l.canvas);
                let name = state
                    .active_item()
                    .map(|i| i.name.clone())
                    .unwrap_or_default();
                state
                    .sem_log
                    .log_human(ts, NID_NEXT, "gallery.next", &name, &format!("{}/{}", state.selected + 1, state.gallery.len()));
            }
            Hit::ZoomOut => {
                state.zoom_out(l.canvas);
                let z = state.effective_zoom_pct(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_OUT, "zoom.out", "Zoom", &format!("{}%", z));
            }
            Hit::ZoomFit => {
                state.zoom_fit(l.canvas);
                let z = state.effective_zoom_pct(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_FIT, "zoom.fit", "Zoom", &format!("Fit {}%", z));
            }
            Hit::Zoom100 => {
                state.zoom_100(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_100, "zoom.100", "Zoom", "100%");
            }
            Hit::ZoomIn => {
                state.zoom_in(l.canvas);
                let z = state.effective_zoom_pct(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_IN, "zoom.in", "Zoom", &format!("{}%", z));
            }
            Hit::RotateCcw => {
                state.rotate_ccw(l.canvas);
                let deg = state.rotation_deg;
                state
                    .sem_log
                    .log_human(ts, NID_ROTATE_CCW, "rotate.ccw", "Image", &format!("{}deg", deg));
            }
            Hit::RotateCw => {
                state.rotate_cw(l.canvas);
                let deg = state.rotation_deg;
                state
                    .sem_log
                    .log_human(ts, NID_ROTATE_CW, "rotate.cw", "Image", &format!("{}deg", deg));
            }
            Hit::FlipH => {
                state.toggle_flip_h(l.canvas);
                let on = state.flip_h;
                state.sem_log.log_human(
                    ts,
                    NID_FLIP_H,
                    "flip.h",
                    "Flip H",
                    if on { "on" } else { "off" },
                );
            }
            Hit::FlipV => {
                state.toggle_flip_v(l.canvas);
                let on = state.flip_v;
                state.sem_log.log_human(
                    ts,
                    NID_FLIP_V,
                    "flip.v",
                    "Flip V",
                    if on { "on" } else { "off" },
                );
            }
            Hit::FilterMode => {
                state.toggle_filter(l.canvas);
                let lbl = state.filter.label();
                state
                    .sem_log
                    .log_human(ts, NID_FILTER_MODE, "filter", "ScaleFilter", lbl);
            }
            Hit::InfoHud => {
                state.toggle_hud(l.canvas);
                let on = state.show_hud;
                state.sem_log.log_human(
                    ts,
                    NID_INFO_HUD,
                    "hud.toggle",
                    "Info HUD",
                    if on { "on" } else { "off" },
                );
            }
            Hit::ScanHome => scan_home_and_apps(state, l, true, LogActor::Human),
            Hit::Canvas => {
                state.focus = FocusArea::Canvas;
                state
                    .sem_log
                    .log_human(ts, NID_CANVAS, "focus", "Active Image Canvas", "canvas");
            }
            Hit::StripPrev => {
                state.scroll_strip(-1);
                let off = state.strip_scroll;
                state.sem_log.log_human(
                    ts,
                    NID_STRIP_PREV,
                    "scroll",
                    "Gallery Filmstrip",
                    &format!("left offset={}", off),
                );
            }
            Hit::StripNext => {
                state.scroll_strip(1);
                let off = state.strip_scroll;
                state.sem_log.log_human(
                    ts,
                    NID_STRIP_NEXT,
                    "scroll",
                    "Gallery Filmstrip",
                    &format!("right offset={}", off),
                );
            }
            Hit::GalleryItem(idx) => {
                state.focus = FocusArea::Filmstrip;
                state.select_index(idx, l.canvas);
                let slot = idx.saturating_sub(state.strip_scroll);
                let name = state
                    .active_item()
                    .map(|i| i.name.clone())
                    .unwrap_or_default();
                state.sem_log.log_human(
                    ts,
                    NID_GALLERY_ITEM_BASE + (slot as u32),
                    "gallery.select",
                    &name,
                    &format!("idx={}", idx),
                );
            }
        }
        true
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, l: &Layout) -> bool {
        let ts = now_ms();
        let alt = (mods & MOD_ALT) != 0;
        let shift = (mods & MOD_SHIFT) != 0;
        if alt {
            return false;
        }
        match vk {
            VK_LEFT | VK_UP => {
                state.prev_image(l.canvas);
                state.sem_log.log_human(
                    ts,
                    NID_PREV,
                    "key.prev",
                    "Gallery",
                    &format!("{}/{}", state.selected + 1, state.gallery.len()),
                );
                return true;
            }
            VK_RIGHT | VK_DOWN | VK_SPACE => {
                state.next_image(l.canvas);
                state.sem_log.log_human(
                    ts,
                    NID_NEXT,
                    "key.next",
                    "Gallery",
                    &format!("{}/{}", state.selected + 1, state.gallery.len()),
                );
                return true;
            }
            VK_HOME => {
                state.select_index(0, l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_FILMSTRIP_LIST, "key.home", "Gallery", "idx=0");
                return true;
            }
            VK_END => {
                if !state.gallery.is_empty() {
                    let last = state.gallery.len() - 1;
                    state.select_index(last, l.canvas);
                    state.sem_log.log_human(
                        ts,
                        NID_FILMSTRIP_LIST,
                        "key.end",
                        "Gallery",
                        &format!("idx={}", last),
                    );
                }
                return true;
            }
            VK_TAB => {
                state.focus = match state.focus {
                    FocusArea::Canvas => FocusArea::Filmstrip,
                    FocusArea::Filmstrip => FocusArea::Canvas,
                };
                state.sem_log.log_human(
                    ts,
                    if state.focus == FocusArea::Canvas {
                        NID_CANVAS
                    } else {
                        NID_FILMSTRIP_LIST
                    },
                    "key.focus",
                    if state.focus == FocusArea::Canvas {
                        "Active Image Canvas"
                    } else {
                        "Gallery Filmstrip"
                    },
                    "tab",
                );
                return true;
            }
            VK_ESCAPE => {
                state.reset_view(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_CANVAS, "key.reset", "Active Image Canvas", "reset");
                return true;
            }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'+' | b'=' => {
                state.zoom_in(l.canvas);
                let z = state.effective_zoom_pct(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_IN, "key.zoom", "Zoom", &format!("{}%", z));
            }
            b'-' | b'_' => {
                state.zoom_out(l.canvas);
                let z = state.effective_zoom_pct(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_OUT, "key.zoom", "Zoom", &format!("{}%", z));
            }
            b'0' | b'f' => {
                state.zoom_fit(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_FIT, "key.zoom", "Zoom", "fit");
            }
            b'1' => {
                state.zoom_100(l.canvas);
                state
                    .sem_log
                    .log_human(ts, NID_ZOOM_100, "key.zoom", "Zoom", "100%");
            }
            b'r' => {
                if shift {
                    state.rotate_ccw(l.canvas);
                    let deg = state.rotation_deg;
                    state.sem_log.log_human(
                        ts,
                        NID_ROTATE_CCW,
                        "key.rotate",
                        "Image",
                        &format!("{}deg", deg),
                    );
                } else {
                    state.rotate_cw(l.canvas);
                    let deg = state.rotation_deg;
                    state.sem_log.log_human(
                        ts,
                        NID_ROTATE_CW,
                        "key.rotate",
                        "Image",
                        &format!("{}deg", deg),
                    );
                }
            }
            b'l' => {
                state.rotate_ccw(l.canvas);
                let deg = state.rotation_deg;
                state.sem_log.log_human(
                    ts,
                    NID_ROTATE_CCW,
                    "key.rotate",
                    "Image",
                    &format!("{}deg", deg),
                );
            }
            b'h' => {
                state.toggle_flip_h(l.canvas);
                let on = state.flip_h;
                state.sem_log.log_human(
                    ts,
                    NID_FLIP_H,
                    "key.flip_h",
                    "Flip H",
                    if on { "on" } else { "off" },
                );
            }
            b'v' => {
                state.toggle_flip_v(l.canvas);
                let on = state.flip_v;
                state.sem_log.log_human(
                    ts,
                    NID_FLIP_V,
                    "key.flip_v",
                    "Flip V",
                    if on { "on" } else { "off" },
                );
            }
            b'b' | b's' => {
                state.toggle_filter(l.canvas);
                let lbl = state.filter.label();
                state
                    .sem_log
                    .log_human(ts, NID_FILTER_MODE, "key.filter", "ScaleFilter", lbl);
            }
            b'i' => {
                state.toggle_hud(l.canvas);
                let on = state.show_hud;
                state.sem_log.log_human(
                    ts,
                    NID_INFO_HUD,
                    "key.hud",
                    "Info HUD",
                    if on { "on" } else { "off" },
                );
            }
            b'p' => {
                state.toggle_slideshow(l.canvas);
                let on = state.slideshow_active;
                state.sem_log.log_human(
                    ts,
                    NID_APP_CTL,
                    "key.slideshow",
                    "Slideshow",
                    if on { "on" } else { "off" },
                );
            }
            b'o' => scan_home_and_apps(state, l, true, LogActor::Human),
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
        scan_home_and_apps(&mut state, &l, false, LogActor::App);
        state.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "picview",
            &format!("gallery={}", state.gallery.len()),
        );

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        let mut last_slide_ms = now_ms();

        draw_app(&mut client, &mut win, &font, &state, &l, hovered);
        build_semantic_tree(&state, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            if state.slideshow_active {
                let now = now_ms();
                if now.saturating_sub(last_slide_ms) >= state.slideshow_interval_ms as u64 {
                    last_slide_ms = now;
                    state.next_image(l.canvas);
                    state.sem_log.log_state(
                        now,
                        "slideshow.step",
                        "Gallery",
                        &format!("{}/{}", state.selected + 1, state.gallery.len()),
                    );
                    redraw = true;
                }
            }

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
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            hovered = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut effect = SemanticEffect::None;
                        let mut logger =
                            core::mem::replace(&mut state.sem_log, SemanticLogger::new("picview"));
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut logger,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) =
                                    handle_semantic_act_with_effect(&mut state, &l, nid, action);
                                if outcome == SemanticOutcome::Ok {
                                    effect = eff;
                                }
                                outcome
                            },
                        );
                        state.sem_log = logger;
                        if effect == SemanticEffect::ScanHome {
                            scan_home_and_apps(&mut state, &l, true, LogActor::Agent);
                        }
                        if mutated {
                            last_slide_ms = ts;
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if k.vk == VK_ESCAPE && drag.is_some() {
                            drag = None;
                            redraw = true;
                        } else if handle_key(&mut state, k.vk, k.modifiers, &l) {
                            last_slide_ms = now_ms();
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) =
                                hit_test(&l, p.x, p.y, state.strip_scroll, state.gallery.len())
                            {
                                redraw |= handle_click(&mut state, hit, &l);
                                last_slide_ms = now_ms();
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
                            if matches!(drag, Some(DragMode::Pan(_, _))) {
                                let (px, py) = (state.pan_x, state.pan_y);
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_CANVAS,
                                    "pan.commit",
                                    "Active Image Canvas",
                                    &format!("({},{})", px, py),
                                );
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            if l.canvas.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.zoom_in(l.canvas);
                                } else if p.wheel < 0 {
                                    state.zoom_out(l.canvas);
                                }
                                let z = state.effective_zoom_pct(l.canvas);
                                state.sem_log.log_human(
                                    ts,
                                    NID_CANVAS,
                                    "wheel.zoom",
                                    "Active Image Canvas",
                                    &format!("{}%", z),
                                );
                                redraw = true;
                            } else if l.filmstrip.contains_point(p.x, p.y) {
                                let step = if p.wheel > 0 { -1 } else { 1 };
                                state.scroll_strip(step);
                                let off = state.strip_scroll;
                                state.sem_log.log_human(
                                    ts,
                                    NID_FILMSTRIP_LIST,
                                    "wheel.scroll",
                                    "Gallery Filmstrip",
                                    &format!("offset={}", off),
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
            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                return 0;
            }
            if state.slideshow_active {
                let _ = client.wait_next(&[], 250_000_000);
            } else if client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let l = engine::layout();
        let st = engine::AppState::new();
        println!("{}", semantic::schema_json(&st, &l));
    }
}
