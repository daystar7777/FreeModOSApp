//! EffectStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust motion graphics
//! & real-time VFX compositing studio.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod comp;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod ecomp;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod ui;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod vfx;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
    };
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_END, VK_ESCAPE,
        VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, WS_VISIBLE,
    };

    use crate::engine::{
        hit_test, layout, now_ms, AppState, FocusArea, Hit, InspectorTab, Layout, FILES_VISIBLE,
        TIMELINE_VISIBLE, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_APP_CTL, NID_FILE_LIST, NID_TIMELINE_AREA,
        NID_TIMELINE_RULER, NID_VIEWPORT,
    };
    use crate::ui::draw_app;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        ScrubTimeline,
        DragLayer { last_x: i32, last_y: i32 },
    }

    fn handle_click(state: &mut AppState, hit: Hit, l: &Layout, fs: &mut NativeFs, px: i32) -> bool {
        if hit != Hit::FilenameBox {
            state.focus = FocusArea::Canvas;
        }
        match hit {
            Hit::NewComp => state.new_blank_comp(),
            Hit::SaveEcomp => {
                if let Err(e) = state.save_ecomp(fs) {
                    state.status = format!("Save .ecomp failed: {}", e);
                }
            }
            Hit::LoadEcomp => {
                if let Err(e) = state.load_current_ecomp(fs) {
                    state.status = format!("Load .ecomp failed: {}", e);
                }
            }
            Hit::ResetDemo => state.reset_showcase(),
            Hit::ExportGif => {
                if let Err(e) = state.export_gif(fs) {
                    state.status = format!("Export GIF failed: {}", e);
                }
            }
            Hit::ExportPng => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
            }
            Hit::ExportStrip => {
                if let Err(e) = state.export_strip(fs) {
                    state.status = format!("Export Strip failed: {}", e);
                }
            }
            Hit::Undo => { state.undo(); }
            Hit::Redo => { state.redo(); }
            Hit::TransportStart => {
                state.seek(0);
                state.status = String::from("Playhead jumped to start (F01)");
            }
            Hit::TransportPrev => {
                state.step_frame(-1);
                state.status = format!("Frame F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
            }
            Hit::TransportPlay => state.toggle_play(),
            Hit::TransportNext => {
                state.step_frame(1);
                state.status = format!("Frame F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
            }
            Hit::CycleFps => {
                let fps = state.comp.cycle_fps();
                state.status = format!("Timeline frame rate: {} FPS", fps);
            }
            Hit::AddLayer(kind) => {
                if state.comp.add_layer(kind) {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = format!("Added '{}'", state.comp.active().name);
                }
            }
            Hit::LayerDup => {
                if state.comp.duplicate_active_layer() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = format!("Duplicated '{}'", state.comp.active().name);
                }
            }
            Hit::LayerUp => {
                if state.comp.move_layer_up() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = String::from("Moved layer up");
                }
            }
            Hit::LayerDown => {
                if state.comp.move_layer_down() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = String::from("Moved layer down");
                }
            }
            Hit::LayerMute => {
                let muted = state.comp.toggle_mute_active();
                state.re_render();
                state.status = format!(
                    "'{}' {}",
                    state.comp.active().name,
                    if muted { "muted" } else { "unmuted" }
                );
            }
            Hit::LayerSolo => {
                let solo = state.comp.toggle_solo_active();
                state.re_render();
                state.status = format!(
                    "'{}' solo {}",
                    state.comp.active().name,
                    if solo { "ON" } else { "OFF" }
                );
            }
            Hit::LayerDel => {
                if state.comp.delete_active_layer() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = String::from("Deleted layer");
                }
            }
            Hit::KeyAdd => {
                state.comp.set_keyframe_at_playhead();
                state.re_render();
                state.status = format!("Set keyframe at F{:02}", state.comp.playhead + 1);
            }
            Hit::KeyDel => {
                if state.comp.remove_keyframe_at_playhead() {
                    state.re_render();
                    state.status = format!("Removed keyframe at F{:02}", state.comp.playhead + 1);
                }
            }
            Hit::CycleEasing => {
                let e = state.comp.cycle_easing();
                state.re_render();
                state.status = format!("Easing curve: {}", e.label());
            }
            Hit::Viewport => {
                state.focus = FocusArea::Canvas;
            }
            Hit::TimelineRuler => {
                let f = state.x_to_frame(px, l.timeline_ruler);
                state.seek(f);
                state.status = format!("Scrubbed to F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
            }
            Hit::TimelineRow(slot) => {
                if let Some(idx) = state.layer_index_for_slot(slot) {
                    state.select_layer(idx);
                    if px >= l.timeline_lanes[slot].left {
                        let f = state.x_to_frame(px, l.timeline_lanes[slot]);
                        state.seek(f);
                    }
                }
            }
            Hit::TabTransform => state.inspector_tab = InspectorTab::Transform,
            Hit::TabVfx => state.inspector_tab = InspectorTab::VfxStack,
            Hit::TabProject => {
                state.inspector_tab = InspectorTab::Project;
                state.refresh_home_files(fs);
            }
            Hit::FilenameBox => state.focus = FocusArea::Filename,
            Hit::BlendCycle => {
                let m = state.comp.cycle_blend_active();
                state.re_render();
                state.status = format!("Blend mode: {}", m.label());
            }
            Hit::PropDec(field) => state.step_property(field, -1),
            Hit::PropInc(field) => state.step_property(field, 1),
            Hit::LayerVfxToggle(lv) => state.toggle_layer_vfx(lv),
            Hit::LayerColor(i) => state.set_layer_palette(i),
            Hit::VfxReset => state.reset_vfx(),
            Hit::VfxPreset => state.apply_vfx_preset(),
            Hit::VfxToggle(kind) => state.toggle_vfx(kind),
            Hit::VfxDec(kind) => state.step_vfx_intensity(kind, -10),
            Hit::VfxInc(kind) => state.step_vfx_intensity(kind, 10),
            Hit::RefreshFiles => {
                state.refresh_home_files(fs);
                state.status = format!("Scanned /home ({} studio files)", state.home_files.len());
            }
            Hit::FileRow(slot) => {
                let idx = state.file_scroll + slot;
                if let Some(entry) = state.home_files.get(idx).cloned() {
                    if entry.badge == "ECOMP" {
                        if let Err(e) = state.load_ecomp_path(&entry.path, fs) {
                            state.status = format!("Load failed: {}", e);
                        }
                    } else {
                        state.set_filename(&entry.name);
                        state.status = format!("Selected {}", entry.name);
                    }
                }
            }
        }
        state.sem_log.log_human(
            now_ms(),
            NID_APP_CTL,
            "ui.click",
            &format!("{:?}", hit),
            &state.status.clone(),
        );
        true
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
            "effectstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, fs: &mut NativeFs) -> bool {
        let alt = (mods & MOD_ALT) != 0;
        let ctrl = (mods & MOD_CTRL) != 0;
        if alt {
            return false;
        }

        if ctrl {
            let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'z' => { state.undo(); return true; }
                b'y' => { state.redo(); return true; }
                b's' => {
                    if let Err(e) = state.save_ecomp(fs) {
                        state.status = format!("Save failed: {}", e);
                    }
                    return true;
                }
                b'g' => {
                    if let Err(e) = state.export_gif(fs) {
                        state.status = format!("Export GIF failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    }
                    return true;
                }
                b'n' => { state.new_blank_comp(); return true; }
                _ => return false,
            }
        }

        if state.focus == FocusArea::Filename {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Canvas;
                    return true;
                }
                VK_BACK => {
                    state.pop_filename_char();
                    return true;
                }
                _ => {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        state.push_filename_char(b as char);
                        return true;
                    }
                    return false;
                }
            }
        }

        match vk {
            VK_SPACE => { state.toggle_play(); return true; }
            VK_LEFT => { state.step_frame(-1); return true; }
            VK_RIGHT => { state.step_frame(1); return true; }
            VK_HOME => { state.seek(0); return true; }
            VK_END => { state.seek(state.comp.frames.saturating_sub(1)); return true; }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'k' => {
                let added = state.comp.toggle_keyframe_at_playhead();
                state.re_render();
                state.status = if added {
                    format!("Added keyframe at F{:02}", state.comp.playhead + 1)
                } else {
                    format!("Removed keyframe at F{:02}", state.comp.playhead + 1)
                };
                true
            }
            b'm' => {
                let muted = state.comp.toggle_mute_active();
                state.re_render();
                state.status = format!("Layer {}", if muted { "muted" } else { "unmuted" });
                true
            }
            b's' => {
                let solo = state.comp.toggle_solo_active();
                state.re_render();
                state.status = format!("Layer solo {}", if solo { "ON" } else { "OFF" });
                true
            }
            b'1' => { state.inspector_tab = InspectorTab::Transform; true }
            b'2' => { state.inspector_tab = InspectorTab::VfxStack; true }
            b'3' => { state.inspector_tab = InspectorTab::Project; state.refresh_home_files(fs); true }
            _ => false,
        }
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
            WIN_W as u32,
            WIN_H as u32,
            WS_VISIBLE,
            0,
            "EffectStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l = layout();
        let mut fs = NativeFs::new();
        let mut state = AppState::new();
        state.refresh_home_files(&fs);
        state.ensure_active_layer_visible();

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        let mut last_frame_ns = syscall::clock_ns();

        draw_app(&mut client, &mut win, &font, &state, &l, hovered);
        build_semantic_tree(&state, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;

            // Advance real-time playback clock
            if state.playing {
                let now = syscall::clock_ns();
                let frame_ns = 1_000_000_000u64 / (state.comp.fps.max(1) as u64);
                if now.saturating_sub(last_frame_ns) >= frame_ns {
                    last_frame_ns = now;
                    state.step_frame(1);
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
                        let act_id = act.act_id;
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("effectstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut state, &l, &mut fs, nid, action),
                        );
                        let inner_logs = core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            state.sem_log.record(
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
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            last_frame_ns = syscall::clock_ns();
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if handle_key(&mut state, k.vk, k.modifiers, &mut fs) {
                            state.sem_log.log_human(
                                now_ms(),
                                NID_APP_CTL,
                                "key.act",
                                "effectstudio",
                                &state.status.clone(),
                            );
                            last_frame_ns = syscall::clock_ns();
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
                            if let Some(hit) = hit_test(&l, &state, p.x, p.y) {
                                match hit {
                                    Hit::Viewport => {
                                        state.focus = FocusArea::Canvas;
                                        state.comp.push_undo();
                                        drag = Some(DragMode::DragLayer { last_x: p.x, last_y: p.y });
                                        redraw = true;
                                    }
                                    Hit::TimelineRuler => {
                                        drag = Some(DragMode::ScrubTimeline);
                                        redraw |= handle_click(&mut state, hit, &l, &mut fs, p.x);
                                    }
                                    Hit::TimelineRow(slot) if p.x >= l.timeline_lanes[slot].left => {
                                        drag = Some(DragMode::ScrubTimeline);
                                        redraw |= handle_click(&mut state, hit, &l, &mut fs, p.x);
                                    }
                                    _ => {
                                        drag = None;
                                        redraw |= handle_click(&mut state, hit, &l, &mut fs, p.x);
                                        last_frame_ns = syscall::clock_ns();
                                    }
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
                            Some(DragMode::ScrubTimeline) => {
                                let f = state.x_to_frame(p.x, l.timeline_ruler);
                                if f != state.comp.playhead {
                                    state.seek(f);
                                    redraw = true;
                                }
                            }
                            Some(DragMode::DragLayer { last_x, last_y }) => {
                                let dx = (p.x - last_x) / 2;
                                let dy = (p.y - last_y) / 2;
                                if dx != 0 || dy != 0 {
                                    state.comp.nudge_property(dx as i16, dy as i16, 0, 0, 0, false);
                                    state.re_render();
                                    drag = Some(DragMode::DragLayer { last_x: p.x, last_y: p.y });
                                    redraw = true;
                                }
                            }
                            None => {
                                let next_h = hit_test(&l, &state, p.x, p.y);
                                if next_h != hovered {
                                    hovered = next_h;
                                    redraw = true;
                                }
                            }
                        },
                        POINTER_KIND_UP => {
                            if let Some(prev_drag) = drag.take() {
                                match prev_drag {
                                    DragMode::DragLayer { .. } => {
                                        let xf = state.comp.active().evaluate(state.comp.playhead);
                                        state.sem_log.log_human(
                                            now_ms(),
                                            NID_VIEWPORT,
                                            "drag.layer",
                                            &state.comp.active().name.clone(),
                                            &format!("({},{})", xf.pos_x, xf.pos_y),
                                        );
                                    }
                                    DragMode::ScrubTimeline => {
                                        state.sem_log.log_human(
                                            now_ms(),
                                            NID_TIMELINE_RULER,
                                            "scrub.timeline",
                                            "playhead",
                                            &format!("F{:02}", state.comp.playhead + 1),
                                        );
                                    }
                                    DragMode::Window(_, _) => {}
                                }
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            if l.timeline_panel.contains_point(p.x, p.y) {
                                let max_s = state.comp.layers.len().saturating_sub(TIMELINE_VISIBLE);
                                if p.wheel > 0 {
                                    state.layer_scroll = state.layer_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.layer_scroll = (state.layer_scroll + 1).min(max_s);
                                }
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_TIMELINE_AREA,
                                    "wheel.scroll",
                                    "timeline",
                                    &format!("offset={}", state.layer_scroll),
                                );
                                redraw = true;
                            } else if state.inspector_tab == InspectorTab::Project
                                && l.file_list_rect.contains_point(p.x, p.y)
                            {
                                let max_s = state.home_files.len().saturating_sub(FILES_VISIBLE);
                                if p.wheel > 0 {
                                    state.file_scroll = state.file_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.file_scroll = (state.file_scroll + 1).min(max_s);
                                }
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_FILE_LIST,
                                    "wheel.scroll",
                                    "files",
                                    &format!("offset={}", state.file_scroll),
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
            let wait_res = if state.playing {
                let wait_ns = (1_000_000_000u64 / (state.comp.fps.max(1) as u64)).min(40_000_000);
                client.wait_next(&[], wait_ns).map(|_| ())
            } else {
                client.wait_forever()
            };
            if wait_res.is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = engine::AppState::new();
        let l = engine::layout();
        println!("{}", semantic::schema_json(&state, &l));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
