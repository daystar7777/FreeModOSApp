//! FilmStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust nonlinear
//! video editor with multi-track timeline (`V1`/`V2`/`A1`), transitions, non-destructive
//! color grading, live software composite preview, and GIF89a/WAV/PNG/PDF/`.fproj` export.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod project;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod render;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod timeline;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;

    use app_semantic::{dispatch_semantic_act, is_alt_f4};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_ESCAPE,
        VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, WS_VISIBLE,
    };

    use crate::engine::{
        hit_test, layout, AppState, FocusArea, Hit, Layout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{build_semantic_tree, handle_semantic_act};
    use crate::ui::draw_app;

    /// Target frame interval in kernel ticks (`TICK_HZ = 100`, 8 ticks ≈ 80 ms ≈ 12.5 FPS).
    const PLAY_TICK_STEP: u64 = 8;
    const PLAY_WAIT_NS: u64 = 40_000_000; // 40 ms wait slices while playing

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        ScrubTimeline,
    }

    fn handle_click(state: &mut AppState, hit: Hit, l: &Layout, x: i32, fs: &mut NativeFs) -> bool {
        if hit != Hit::FilenameBox {
            state.focus = FocusArea::Timeline;
        }
        match hit {
            Hit::NewProject => state.new_blank_project(),
            Hit::SaveProject => {
                if let Err(e) = state.save_project(fs) {
                    state.status = format!("Save failed: {}", e);
                }
            }
            Hit::LoadProject => {
                if let Err(e) = state.load_project(fs) {
                    state.status = format!("Load failed: {}", e);
                }
            }
            Hit::ExportGif => {
                if let Err(e) = state.export_gif(fs) {
                    state.status = format!("Export GIF failed: {}", e);
                }
            }
            Hit::ExportWav => {
                if let Err(e) = state.export_wav(fs) {
                    state.status = format!("Export WAV failed: {}", e);
                }
            }
            Hit::ExportPng => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
            }
            Hit::ExportPdf => {
                if let Err(e) = state.export_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
            }
            Hit::Undo => { state.undo(); }
            Hit::Redo => { state.redo(); }
            Hit::ResetDemo => state.reset_showcase(),
            Hit::FilenameBox => {
                state.focus = FocusArea::Filename;
            }
            Hit::PreviewViewport => {
                state.toggle_play();
            }
            Hit::JumpStart => state.jump_start(),
            Hit::StepPrev => state.step_prev(),
            Hit::PlayPause => state.toggle_play(),
            Hit::StepNext => state.step_next(),
            Hit::JumpEnd => state.jump_end(),
            Hit::SplitClip => state.split_at_playhead(),
            Hit::TrimInDec => state.trim_in(-2),
            Hit::TrimInInc => state.trim_in(2),
            Hit::TrimOutDec => state.trim_out(-2),
            Hit::TrimOutInc => state.trim_out(2),
            Hit::DeleteClip => state.delete_selected_clip(),
            Hit::LoopToggle => {
                state.timeline.loop_playback = !state.timeline.loop_playback;
                state.status = if state.timeline.loop_playback {
                    String::from("Loop playback ON")
                } else {
                    String::from("Loop playback OFF")
                };
            }
            Hit::GradeReset => state.reset_grade(),
            Hit::GradePreset(p) => state.apply_grade_preset(p),
            Hit::GradeDec(f) => state.step_grade(f, -10),
            Hit::GradeInc(f) => state.step_grade(f, 10),
            Hit::Transition(tr) => state.set_transition(tr),
            Hit::AddClip(preset) => state.add_clip(preset),
            Hit::ToggleTrack(t) => state.toggle_track(t),
            Hit::TimelineRuler | Hit::TrackLane(_) => {
                let frame = l.x_to_frame(x, state.timeline.total_frames());
                state.scrub_to(frame);
                state.status = format!("Scrubbed to {}", state.timeline.format_timecode(frame));
            }
            Hit::Clip(cid) => {
                state.timeline.select_clip(cid);
                let frame = l.x_to_frame(x, state.timeline.total_frames());
                state.scrub_to(frame);
                if let Some(c) = state.timeline.selected() {
                    state.status = format!("Selected '{}' ({}f)", c.name, c.duration);
                }
            }
        }
        true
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
                    if let Err(e) = state.save_project(fs) {
                        state.status = format!("Save failed: {}", e);
                    }
                    return true;
                }
                b'o' => {
                    if let Err(e) = state.load_project(fs) {
                        state.status = format!("Load failed: {}", e);
                    }
                    return true;
                }
                b'g' => {
                    if let Err(e) = state.export_gif(fs) {
                        state.status = format!("Export GIF failed: {}", e);
                    }
                    return true;
                }
                b'w' => {
                    if let Err(e) = state.export_wav(fs) {
                        state.status = format!("Export WAV failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    }
                    return true;
                }
                b'p' => {
                    if let Err(e) = state.export_pdf(fs) {
                        state.status = format!("Export PDF failed: {}", e);
                    }
                    return true;
                }
                b'n' => {
                    state.new_blank_project();
                    return true;
                }
                _ => return false,
            }
        }

        if state.focus == FocusArea::Filename {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Timeline;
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
            VK_LEFT => { state.step_prev(); return true; }
            VK_RIGHT => { state.step_next(); return true; }
            VK_DELETE | VK_BACK => { state.delete_selected_clip(); return true; }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b',' => state.step_prev(),
            b'.' => state.step_next(),
            b's' => state.split_at_playhead(),
            b'[' => state.trim_out(-2),
            b']' => state.trim_out(2),
            b'0' => state.jump_start(),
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
            WIN_W as u32,
            WIN_H as u32,
            WS_VISIBLE,
            0,
            "FilmStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l = layout();
        let mut fs = NativeFs::new();
        let mut state = AppState::new();

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        let mut last_play_tick = syscall::ticks();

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
                                handle_semantic_act(&mut state, &l, &mut fs, nid, action)
                            });
                        if mutated {
                            last_play_tick = syscall::ticks();
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if handle_key(&mut state, k.vk, k.modifiers, &mut fs) {
                            last_play_tick = syscall::ticks();
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) = hit_test(&l, &state, p.x, p.y) {
                                let start_scrub = matches!(
                                    hit,
                                    Hit::TimelineRuler | Hit::TrackLane(_) | Hit::Clip(_)
                                );
                                redraw |= handle_click(&mut state, hit, &l, p.x, &mut fs);
                                drag = if start_scrub {
                                    Some(DragMode::ScrubTimeline)
                                } else {
                                    None
                                };
                                last_play_tick = syscall::ticks();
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
                                let f = l.x_to_frame(p.x, state.timeline.total_frames());
                                if f != state.timeline.playhead {
                                    state.scrub_to(f);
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
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.timeline_panel.contains_point(p.x, p.y)
                                || l.monitor_panel.contains_point(p.x, p.y)
                            {
                                if p.wheel > 0 {
                                    state.step_next();
                                } else if p.wheel < 0 {
                                    state.step_prev();
                                }
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if state.playing {
                let now = syscall::ticks();
                if now.wrapping_sub(last_play_tick) >= PLAY_TICK_STEP {
                    last_play_tick = now;
                    redraw |= state.tick_playback();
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
            if client.is_disconnected() {
                return 0;
            }
            let wait_res = if state.playing {
                client.wait_next(&[], PLAY_WAIT_NS).map(|_| ())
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
fn main() {}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
