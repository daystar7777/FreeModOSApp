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

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
    };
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
        hit_test, layout, now_ms, AppState, FocusArea, Hit, Layout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        self, build_semantic_tree, handle_semantic_act, merge_semantic_log, NID_APP_CTL,
        NID_FILENAME, NID_PREVIEW, NID_RULER_SCRUB, NID_TIMELINE_LIST,
    };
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
        let ts = now_ms();
        if hit != Hit::FilenameBox {
            state.focus = FocusArea::Timeline;
        }
        match hit {
            Hit::NewProject => {
                state.new_blank_project();
                state.sem_log.log_human(ts, semantic::NID_NEW, "new", "sequence", "blank");
            }
            Hit::SaveProject => {
                if let Err(e) = state.save_project(fs) {
                    state.status = format!("Save failed: {}", e);
                } else {
                    let f = state.filename.clone();
                    state.sem_log.log_human(ts, semantic::NID_SAVE_PROJ, "save", &f, "ok");
                }
            }
            Hit::LoadProject => {
                if let Err(e) = state.load_project(fs) {
                    state.status = format!("Load failed: {}", e);
                } else {
                    let f = state.filename.clone();
                    state.sem_log.log_human(ts, semantic::NID_LOAD_PROJ, "load", &f, "ok");
                }
            }
            Hit::ExportGif => {
                if let Err(e) = state.export_gif(fs) {
                    state.status = format!("Export GIF failed: {}", e);
                } else {
                    state.sem_log.log_human(ts, semantic::NID_EXP_GIF, "export", "gif", "ok");
                }
            }
            Hit::ExportWav => {
                if let Err(e) = state.export_wav(fs) {
                    state.status = format!("Export WAV failed: {}", e);
                } else {
                    state.sem_log.log_human(ts, semantic::NID_EXP_WAV, "export", "wav", "ok");
                }
            }
            Hit::ExportPng => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                } else {
                    state.sem_log.log_human(ts, semantic::NID_EXP_PNG, "export", "png", "ok");
                }
            }
            Hit::ExportPdf => {
                if let Err(e) = state.export_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                } else {
                    state.sem_log.log_human(ts, semantic::NID_EXP_PDF, "export", "pdf", "ok");
                }
            }
            Hit::Undo => {
                state.undo();
                state.sem_log.log_human(ts, semantic::NID_UNDO, "undo", "timeline", "click");
            }
            Hit::Redo => {
                state.redo();
                state.sem_log.log_human(ts, semantic::NID_REDO, "redo", "timeline", "click");
            }
            Hit::ResetDemo => {
                state.reset_showcase();
                state.sem_log.log_human(ts, semantic::NID_DEMO, "reset_demo", "sequence", "showcase");
            }
            Hit::FilenameBox => {
                state.focus = FocusArea::Filename;
                state.sem_log.log_human(ts, NID_FILENAME, "focus", "Project Filename", "edit");
            }
            Hit::PreviewViewport => {
                state.toggle_play();
                state.sem_log.log_human(
                    ts,
                    NID_PREVIEW,
                    "toggle_play",
                    "Video Composite Preview",
                    if state.playing { "playing" } else { "paused" },
                );
            }
            Hit::JumpStart => {
                state.jump_start();
                state.sem_log.log_human(ts, semantic::NID_JUMP_START, "scrub", "start", "f0");
            }
            Hit::StepPrev => {
                state.step_prev();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_STEP_PREV,
                    "step",
                    "prev",
                    &format!("f{}", state.timeline.playhead),
                );
            }
            Hit::PlayPause => {
                state.toggle_play();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PLAY_PAUSE,
                    "toggle_play",
                    "transport",
                    if state.playing { "playing" } else { "paused" },
                );
            }
            Hit::StepNext => {
                state.step_next();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_STEP_NEXT,
                    "step",
                    "next",
                    &format!("f{}", state.timeline.playhead),
                );
            }
            Hit::JumpEnd => {
                state.jump_end();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_JUMP_END,
                    "scrub",
                    "end",
                    &format!("f{}", state.timeline.playhead),
                );
            }
            Hit::SplitClip => {
                state.split_at_playhead();
                let st = state.status.clone();
                state.sem_log.log_human(ts, semantic::NID_SPLIT, "clip.split", "playhead", &st);
            }
            Hit::TrimInDec => {
                state.trim_in(-2);
                state.sem_log.log_human(ts, semantic::NID_TRIM_IN_DEC, "clip.trim_in", "-2", "click");
            }
            Hit::TrimInInc => {
                state.trim_in(2);
                state.sem_log.log_human(ts, semantic::NID_TRIM_IN_INC, "clip.trim_in", "+2", "click");
            }
            Hit::TrimOutDec => {
                state.trim_out(-2);
                state.sem_log.log_human(ts, semantic::NID_TRIM_OUT_DEC, "clip.trim_out", "-2", "click");
            }
            Hit::TrimOutInc => {
                state.trim_out(2);
                state.sem_log.log_human(ts, semantic::NID_TRIM_OUT_INC, "clip.trim_out", "+2", "click");
            }
            Hit::DeleteClip => {
                state.delete_selected_clip();
                let st = state.status.clone();
                state.sem_log.log_human(ts, semantic::NID_DELETE_CLIP, "clip.delete", "clip", &st);
            }
            Hit::LoopToggle => {
                state.timeline.loop_playback = !state.timeline.loop_playback;
                let on = state.timeline.loop_playback;
                state.status = if on {
                    String::from("Loop playback ON")
                } else {
                    String::from("Loop playback OFF")
                };
                state.sem_log.log_human(
                    ts,
                    semantic::NID_LOOP_TOGGLE,
                    "loop",
                    "toggle",
                    if on { "on" } else { "off" },
                );
            }
            Hit::GradeReset => {
                state.reset_grade();
                state.sem_log.log_human(ts, semantic::NID_GRADE_RESET, "grade.reset", "Neutral", "click");
            }
            Hit::GradePreset(p) => {
                state.apply_grade_preset(p);
                state.sem_log.log_human(ts, semantic::NID_GRADE_PRESET_BASE, "grade.preset", p.short_label(), "click");
            }
            Hit::GradeDec(f) => {
                state.step_grade(f, -10);
                let val = state.timeline.grade.field_value_string(f);
                state.sem_log.log_human(ts, semantic::NID_GRADE_DEC_BASE, "grade.set", f.label(), &val);
            }
            Hit::GradeInc(f) => {
                state.step_grade(f, 10);
                let val = state.timeline.grade.field_value_string(f);
                state.sem_log.log_human(ts, semantic::NID_GRADE_INC_BASE, "grade.set", f.label(), &val);
            }
            Hit::Transition(tr) => {
                state.set_transition(tr);
                state.sem_log.log_human(ts, semantic::NID_TRANSITION_BASE, "transition", tr.label(), "click");
            }
            Hit::AddClip(preset) => {
                state.add_clip(preset);
                let st = state.status.clone();
                state.sem_log.log_human(ts, semantic::NID_ADD_CLIP_BASE, "clip.add", preset.short_label(), &st);
            }
            Hit::ToggleTrack(t) => {
                state.toggle_track(t);
                let st = state.status.clone();
                state.sem_log.log_human(ts, semantic::NID_TOGGLE_V1, "track", t.code(), &st);
            }
            Hit::TimelineRuler | Hit::TrackLane(_) => {
                let frame = l.x_to_frame(x, state.timeline.total_frames());
                state.scrub_to(frame);
                state.status = format!("Scrubbed to {}", state.timeline.format_timecode(frame));
                state.sem_log.log_human(ts, NID_RULER_SCRUB, "scrub", "playhead", &format!("f{frame}"));
            }
            Hit::Clip(cid) => {
                state.timeline.select_clip(cid);
                let frame = l.x_to_frame(x, state.timeline.total_frames());
                state.scrub_to(frame);
                if let Some(c) = state.timeline.selected() {
                    let cname = c.name.clone();
                    let dur = c.duration;
                    state.status = format!("Selected '{}' ({}f)", cname, dur);
                    state.sem_log.log_human(ts, semantic::NID_CLIP_ITEM_BASE, "clip.select", &cname, &format!("#{cid}"));
                }
            }
        }
        true
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, fs: &mut NativeFs) -> bool {
        let ts = now_ms();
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
                b'z' => {
                    state.undo();
                    state.sem_log.log_human(ts, semantic::NID_UNDO, "shortcut", "Ctrl+Z", "undo");
                    return true;
                }
                b'y' => {
                    state.redo();
                    state.sem_log.log_human(ts, semantic::NID_REDO, "shortcut", "Ctrl+Y", "redo");
                    return true;
                }
                b's' => {
                    if let Err(e) = state.save_project(fs) {
                        state.status = format!("Save failed: {}", e);
                    } else {
                        state.sem_log.log_human(ts, semantic::NID_SAVE_PROJ, "shortcut", "Ctrl+S", "save");
                    }
                    return true;
                }
                b'o' => {
                    if let Err(e) = state.load_project(fs) {
                        state.status = format!("Load failed: {}", e);
                    } else {
                        state.sem_log.log_human(ts, semantic::NID_LOAD_PROJ, "shortcut", "Ctrl+O", "load");
                    }
                    return true;
                }
                b'g' => {
                    if let Err(e) = state.export_gif(fs) {
                        state.status = format!("Export GIF failed: {}", e);
                    } else {
                        state.sem_log.log_human(ts, semantic::NID_EXP_GIF, "shortcut", "Ctrl+G", "export_gif");
                    }
                    return true;
                }
                b'w' => {
                    if let Err(e) = state.export_wav(fs) {
                        state.status = format!("Export WAV failed: {}", e);
                    } else {
                        state.sem_log.log_human(ts, semantic::NID_EXP_WAV, "shortcut", "Ctrl+W", "export_wav");
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    } else {
                        state.sem_log.log_human(ts, semantic::NID_EXP_PNG, "shortcut", "Ctrl+E", "export_png");
                    }
                    return true;
                }
                b'p' => {
                    if let Err(e) = state.export_pdf(fs) {
                        state.status = format!("Export PDF failed: {}", e);
                    } else {
                        state.sem_log.log_human(ts, semantic::NID_EXP_PDF, "shortcut", "Ctrl+P", "export_pdf");
                    }
                    return true;
                }
                b'n' => {
                    state.new_blank_project();
                    state.sem_log.log_human(ts, semantic::NID_NEW, "shortcut", "Ctrl+N", "new");
                    return true;
                }
                _ => return false,
            }
        }

        if state.focus == FocusArea::Filename {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Timeline;
                    let f = state.filename.clone();
                    state.sem_log.log_human(ts, NID_FILENAME, "filename.commit", &f, "ok");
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
            VK_SPACE => {
                state.toggle_play();
                state.sem_log.log_human(
                    ts,
                    semantic::NID_PLAY_PAUSE,
                    "key",
                    "Space",
                    if state.playing { "playing" } else { "paused" },
                );
                return true;
            }
            VK_LEFT => {
                state.step_prev();
                state.sem_log.log_human(ts, semantic::NID_STEP_PREV, "key", "Left", "step_prev");
                return true;
            }
            VK_RIGHT => {
                state.step_next();
                state.sem_log.log_human(ts, semantic::NID_STEP_NEXT, "key", "Right", "step_next");
                return true;
            }
            VK_DELETE | VK_BACK => {
                state.delete_selected_clip();
                state.sem_log.log_human(ts, semantic::NID_DELETE_CLIP, "key", "Delete", "clip.delete");
                return true;
            }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b',' => {
                state.step_prev();
                state.sem_log.log_human(ts, semantic::NID_STEP_PREV, "key", ",", "step_prev");
            }
            b'.' => {
                state.step_next();
                state.sem_log.log_human(ts, semantic::NID_STEP_NEXT, "key", ".", "step_next");
            }
            b's' => {
                state.split_at_playhead();
                state.sem_log.log_human(ts, semantic::NID_SPLIT, "key", "S", "clip.split");
            }
            b'[' => {
                state.trim_out(-2);
                state.sem_log.log_human(ts, semantic::NID_TRIM_OUT_DEC, "key", "[", "trim_out -2");
            }
            b']' => {
                state.trim_out(2);
                state.sem_log.log_human(ts, semantic::NID_TRIM_OUT_INC, "key", "]", "trim_out +2");
            }
            b'0' => {
                state.jump_start();
                state.sem_log.log_human(ts, semantic::NID_JUMP_START, "key", "0", "jump_start");
            }
            _ => return false,
        }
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
            "filmstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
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
            "filmstudio",
            &format!(
                "clips={} frames={} fps={}",
                state.timeline.clips.len(),
                state.timeline.total_frames(),
                state.timeline.fps
            ),
        );

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        let mut last_play_tick = syscall::ticks();

        draw_app(&mut client, &mut win, &font, &state, &l, hovered);
        build_semantic_tree(&state, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);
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
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            hovered = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut log = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("filmstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut state, &l, &mut fs, nid, action),
                        );
                        let domain_log = core::mem::replace(&mut state.sem_log, log);
                        merge_semantic_log(&mut state.sem_log, &domain_log);
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            last_play_tick = syscall::ticks();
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
                            last_play_tick = syscall::ticks();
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
                                    state.sem_log.log_human(
                                        now_ms(),
                                        NID_RULER_SCRUB,
                                        "scrub.drag",
                                        "playhead",
                                        &format!("f{f}"),
                                    );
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
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_TIMELINE_LIST,
                                    "wheel",
                                    "playhead",
                                    &format!("f{}", state.timeline.playhead),
                                );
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
            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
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
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = engine::AppState::new();
        let l = engine::layout();
        println!("{}", semantic::schema_json(&state, &l));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
