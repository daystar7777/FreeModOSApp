//! LoopStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust multi-track
//! beat maker, 16-step sequencer, 2-octave Piano Roll & pure-Rust DSP groovebox.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg(target_os = "none")]
mod audio_out;
mod dsp;
mod io_ops;
mod layout;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
    };
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MK_RBUTTON, MOD_ALT, MOD_CTRL,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB, WS_VISIBLE,
    };

    use crate::audio_out::OptionalAudioOut;
    use crate::dsp::{render_active, RenderedAudio, WaveTables};
    use crate::io_ops;
    use crate::layout::{build_layout, hit_test, Hit, Layout, FILES_VISIBLE, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::model::{now_ms, Project, StepLevel, ViewMode, NUM_STEPS};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_APP_CTL, NID_FILES_SCROLL, NID_GRID_DOC,
        NID_PLAY_STOP,
    };
    use crate::ui::draw_app;

    struct LoopStudioRuntime {
        proj: Project,
        wt: WaveTables,
        fs: NativeFs,
        rendered: RenderedAudio,
        audio: Option<OptionalAudioOut>,
        playhead_frame: usize,
        last_tick_ns: u64,
    }

    impl LoopStudioRuntime {
        fn new() -> Self {
            let wt = WaveTables::new();
            let fs = NativeFs::new();
            let mut proj = Project::new_default();
            io_ops::refresh_files(&mut proj, &fs);
            let rendered = render_active(&proj, &wt);
            proj.master_peak = rendered.peak;
            proj.master_rms = rendered.rms;
            if let Some(&vu) = rendered.step_vu.first() {
                proj.track_vu = vu;
            }
            rendered.sample_scope(0, &mut proj.scope_l, &mut proj.scope_r);
            proj.audio_dirty = false;
            Self {
                proj,
                wt,
                fs,
                rendered,
                audio: None,
                playhead_frame: 0,
                last_tick_ns: syscall::clock_ns(),
            }
        }

        fn ensure_audio_rendered(&mut self) {
            if !self.proj.audio_dirty {
                return;
            }
            self.rendered = render_active(&self.proj, &self.wt);
            self.proj.master_peak = self.rendered.peak;
            self.proj.master_rms = self.rendered.rms;
            let total = self.rendered.frames().max(1);
            self.playhead_frame %= total;
            self.rendered
                .sample_scope(self.playhead_frame, &mut self.proj.scope_l, &mut self.proj.scope_r);
            if !self.proj.playing {
                if let Some(&vu) = self.rendered.step_vu.first() {
                    self.proj.track_vu = vu;
                }
            }
            self.proj.audio_dirty = false;
            if self.proj.playing {
                self.sync_audio_stream();
            }
        }

        fn close_audio(&mut self) {
            if let Some(a) = self.audio.take() {
                a.close();
            }
        }

        fn sync_audio_stream(&mut self) {
            if !self.proj.playing {
                self.close_audio();
                return;
            }
            self.last_tick_ns = syscall::clock_ns();
            let sr = self.rendered.sample_rate;
            let reopen = match self.audio.as_ref() {
                Some(a) => !a.matches(sr),
                None => true,
            };
            if reopen {
                self.close_audio();
                self.audio = OptionalAudioOut::open(sr);
            } else if let Some(a) = self.audio.as_mut() {
                a.set_playing(true);
            }
        }

        fn tick_playback(&mut self) -> bool {
            if !self.proj.playing {
                return false;
            }
            self.ensure_audio_rendered();
            let now = syscall::clock_ns();
            let elapsed_ns = now.saturating_sub(self.last_tick_ns);
            if elapsed_ns < 28_000_000 {
                return false;
            }
            self.last_tick_ns = now;
            let step_ms = (elapsed_ns / 1_000_000).clamp(20, 120);
            let delta_frames = ((self.rendered.sample_rate as u64 * step_ms) / 1000).max(1) as usize;
            let total = self.rendered.frames().max(1);
            let prev = self.playhead_frame;

            if let Some(a) = self.audio.as_mut() {
                if !a.write_looping_frames(&self.rendered, prev, delta_frames) {
                    self.close_audio();
                }
            }

            self.playhead_frame = (prev + delta_frames) % total;
            let abs_step = (self.playhead_frame / self.rendered.step_samples.max(1))
                % self.rendered.step_vu.len().max(1);
            self.proj.current_step = abs_step % NUM_STEPS;
            self.proj.current_bar = (abs_step / NUM_STEPS) % 4;
            if let Some(&vu) = self.rendered.step_vu.get(abs_step) {
                // Smooth visual decay with instant peak attack
                for t in 0..8 {
                    self.proj.track_vu[t] = vu[t].max(self.proj.track_vu[t].saturating_sub(14));
                }
            }
            self.rendered
                .sample_scope(self.playhead_frame, &mut self.proj.scope_l, &mut self.proj.scope_r);
            true
        }

        fn handle_click(&mut self, hit: Hit, right_click: bool) -> bool {
            let ts = now_ms();
            if hit != Hit::FilenameBox {
                self.proj.filename_focused = false;
            }
            match hit {
                Hit::PlayStop => {
                    self.proj.toggle_play();
                    if self.proj.playing {
                        self.ensure_audio_rendered();
                        self.sync_audio_stream();
                    } else {
                        self.close_audio();
                    }
                }
                Hit::PlayMode => self.proj.toggle_play_mode(),
                Hit::BpmDec => self.proj.adjust_bpm(-2),
                Hit::BpmInc => self.proj.adjust_bpm(2),
                Hit::SwingDec => self.proj.adjust_swing(-5),
                Hit::SwingInc => self.proj.adjust_swing(5),
                Hit::Undo => { self.proj.undo(); }
                Hit::Redo => { self.proj.redo(); }
                Hit::ClearPattern => self.proj.clear_current_pattern(),
                Hit::RandomizePattern => self.proj.randomize_current_pattern(),
                Hit::SampleRate => self.proj.toggle_sample_rate(),
                Hit::ExportWav => {
                    if let Err(e) = io_ops::export_wav_to_fs(&mut self.proj, &self.wt, &mut self.fs) {
                        self.proj.status = format!("WAV export failed: {}", e);
                        self.proj.status_ok = false;
                    }
                }
                Hit::ExportMidi => {
                    if let Err(e) = io_ops::export_midi_to_fs(&mut self.proj, &mut self.fs) {
                        self.proj.status = format!("MIDI export failed: {}", e);
                        self.proj.status_ok = false;
                    }
                }
                Hit::ImportMidi => {
                    if let Err(e) = io_ops::import_midi_from_fs(&mut self.proj, &self.fs) {
                        self.proj.status = format!("MIDI import failed: {}", e);
                        self.proj.status_ok = false;
                    }
                }
                Hit::SaveProject => {
                    if let Err(e) = io_ops::save_project_to_fs(&mut self.proj, &mut self.fs) {
                        self.proj.status = format!("Save failed: {}", e);
                        self.proj.status_ok = false;
                    }
                }
                Hit::LoadProject => {
                    if let Err(e) = io_ops::load_project_from_fs(&mut self.proj, &self.fs) {
                        self.proj.status = format!("Load failed: {}", e);
                        self.proj.status_ok = false;
                    }
                }
                Hit::Pattern(p) => self.proj.select_pattern(p),
                Hit::ArrangementSlot(s) => self.proj.cycle_arrangement_slot(s),
                Hit::ViewTab(m) => self.proj.set_view_mode(m),
                Hit::Preset(pr) => self.proj.load_preset(pr),
                Hit::FilenameBox => {
                    self.proj.filename_focused = true;
                }
                Hit::TrackSelect(t) => self.proj.select_track(t),
                Hit::TrackMute(t) => self.proj.toggle_mute(t),
                Hit::TrackSolo(t) => self.proj.toggle_solo(t),
                Hit::TrackVolDec(t) => self.proj.adjust_track_volume(t, -10),
                Hit::TrackVolInc(t) => self.proj.adjust_track_volume(t, 10),
                Hit::TrackPanCycle(t) => self.proj.cycle_track_pan(t),
                Hit::StepPad(tr, st) => {
                    self.proj.selected_track = tr;
                    if right_click {
                        self.proj.set_step_level(tr, st, StepLevel::Off);
                    } else {
                        self.proj.cycle_step(tr, st);
                    }
                }
                Hit::PianoMelodicTrack(tr) => self.proj.select_track(tr),
                Hit::PianoWave(w) => {
                    self.proj.ensure_melodic_selected();
                    let tr = self.proj.selected_track;
                    self.proj.set_track_wave(tr, w);
                }
                Hit::PianoCell(st, semi) => {
                    self.proj.ensure_melodic_selected();
                    let tr = self.proj.selected_track;
                    self.proj.toggle_piano_note(tr, st, semi);
                }
                Hit::SelWaveCycle => self.proj.cycle_selected_wave(),
                Hit::SelVolDec => {
                    let tr = self.proj.selected_track;
                    self.proj.adjust_track_volume(tr, -10);
                }
                Hit::SelVolInc => {
                    let tr = self.proj.selected_track;
                    self.proj.adjust_track_volume(tr, 10);
                }
                Hit::SelPanDec => {
                    let tr = self.proj.selected_track;
                    self.proj.adjust_track_pan(tr, -10);
                }
                Hit::SelPanInc => {
                    let tr = self.proj.selected_track;
                    self.proj.adjust_track_pan(tr, 10);
                }
                Hit::LpfToggle => self.proj.toggle_filter(),
                Hit::LpfCutDec => self.proj.adjust_filter_cutoff(-8),
                Hit::LpfCutInc => self.proj.adjust_filter_cutoff(8),
                Hit::LpfResDec => self.proj.adjust_filter_res(-8),
                Hit::LpfResInc => self.proj.adjust_filter_res(8),
                Hit::DelayToggle => self.proj.toggle_delay(),
                Hit::DelayMixDec => self.proj.adjust_delay_mix(-8),
                Hit::DelayMixInc => self.proj.adjust_delay_mix(8),
                Hit::DelayFbDec => self.proj.adjust_delay_feedback(-8),
                Hit::DelayFbInc => self.proj.adjust_delay_feedback(8),
                Hit::RefreshFiles => {
                    io_ops::refresh_files(&mut self.proj, &self.fs);
                    self.proj.status = format!("Scanned {} file(s)", self.proj.home_files.len());
                    self.proj.status_ok = true;
                }
                Hit::FileRow(slot) => {
                    let idx = self.proj.file_scroll + slot;
                    if let Err(e) = io_ops::open_listed_file(&mut self.proj, idx, &self.fs) {
                        self.proj.status = format!("Open failed: {}", e);
                        self.proj.status_ok = false;
                    }
                }
            }
            self.ensure_audio_rendered();
            let detail = self.proj.status.clone();
            let nid = match hit {
                Hit::PlayStop => NID_PLAY_STOP,
                Hit::StepPad(_, _) | Hit::PianoCell(_, _) => NID_GRID_DOC,
                Hit::FileRow(_) | Hit::RefreshFiles => NID_FILES_SCROLL,
                _ => NID_APP_CTL,
            };
            self.proj
                .sem_log
                .log_human(ts, nid, "click", "LoopStudio", &detail);
            true
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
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
                    b'z' => { self.proj.undo(); self.ensure_audio_rendered(); return true; }
                    b'y' => { self.proj.redo(); self.ensure_audio_rendered(); return true; }
                    b's' => {
                        if let Err(e) = io_ops::save_project_to_fs(&mut self.proj, &mut self.fs) {
                            self.proj.status = format!("Save failed: {}", e);
                            self.proj.status_ok = false;
                        }
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = io_ops::export_wav_to_fs(&mut self.proj, &self.wt, &mut self.fs) {
                            self.proj.status = format!("WAV export failed: {}", e);
                            self.proj.status_ok = false;
                        }
                        return true;
                    }
                    b'm' => {
                        if let Err(e) = io_ops::export_midi_to_fs(&mut self.proj, &mut self.fs) {
                            self.proj.status = format!("MIDI export failed: {}", e);
                            self.proj.status_ok = false;
                        }
                        return true;
                    }
                    _ => return false,
                }
            }

            if self.proj.filename_focused {
                match vk {
                    VK_ESCAPE | VK_RETURN => {
                        self.proj.filename_focused = false;
                        return true;
                    }
                    VK_BACK => {
                        self.proj.filename.pop();
                        return true;
                    }
                    _ => {
                        if let Some(b) = vk_to_ascii(vk, mods) {
                            let c = b as char;
                            if (c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
                                && self.proj.filename.len() < 32
                            {
                                self.proj.filename.push(c);
                                return true;
                            }
                        }
                        return false;
                    }
                }
            }

            match vk {
                VK_SPACE => {
                    self.proj.toggle_play();
                    if self.proj.playing {
                        self.ensure_audio_rendered();
                        self.sync_audio_stream();
                    } else {
                        self.close_audio();
                    }
                    return true;
                }
                VK_ESCAPE => {
                    self.proj.stop();
                    self.close_audio();
                    return true;
                }
                VK_TAB => {
                    let next = match self.proj.view_mode {
                        ViewMode::Sequencer => ViewMode::PianoRoll,
                        ViewMode::PianoRoll => ViewMode::Sequencer,
                    };
                    self.proj.set_view_mode(next);
                    return true;
                }
                _ => {}
            }

            let Some(ch) = vk_to_ascii(vk, mods) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'1' => self.proj.select_pattern(0),
                b'2' => self.proj.select_pattern(1),
                b'3' => self.proj.select_pattern(2),
                b'4' => self.proj.select_pattern(3),
                b'+' | b'=' => self.proj.adjust_bpm(2),
                b'-' | b'_' => self.proj.adjust_bpm(-2),
                b'r' => self.proj.randomize_current_pattern(),
                b'c' => self.proj.clear_current_pattern(),
                b'p' => self.proj.toggle_play_mode(),
                _ => return false,
            }
            self.ensure_audio_rendered();
            true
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
            "LoopStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l: Layout = build_layout();
        let mut rt = LoopStudioRuntime::new();
        let mut hovered: Option<Hit> = None;
        let mut win_drag: Option<(i32, i32)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_app(&mut client, &mut win, &font, &rt.proj, &l, hovered);
        build_semantic_tree(&rt.proj, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);
        let _ = rt.proj.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = rt.tick_playback();

            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        rt.close_audio();
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        rt.proj.sem_log.record(
                            now_ms(),
                            NID_APP_CTL,
                            0,
                            LogKind::Lifecycle,
                            LogLevel::Info,
                            LogActor::Human,
                            false,
                            true,
                            "app.exit",
                            "loopstudio",
                            "close_request",
                        );
                        let _ = rt.proj.sem_log.flush_to_os(&mut client, win.wid);
                        rt.close_audio();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            win_drag = None;
                            hovered = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let was_playing = rt.proj.playing;
                        let tree = build_semantic_tree(&rt.proj, &l);
                        let mut logger = core::mem::replace(
                            &mut rt.proj.sem_log,
                            SemanticLogger::new("loopstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut logger,
                            now_ms(),
                            Some(&tree),
                            |nid, action| {
                                handle_semantic_act(&mut rt.proj, &rt.wt, &mut rt.fs, nid, action)
                            },
                        );
                        let inner_log = core::mem::replace(&mut rt.proj.sem_log, logger);
                        for e in inner_log.entries() {
                            rt.proj.sem_log.record(
                                e.ts_ms,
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
                        let _ = rt.proj.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            rt.ensure_audio_rendered();
                            if rt.proj.playing && !was_playing {
                                rt.sync_audio_stream();
                            } else if !rt.proj.playing && was_playing {
                                rt.close_audio();
                            }
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            rt.proj.sem_log.record(
                                now_ms(),
                                NID_APP_CTL,
                                0,
                                LogKind::Lifecycle,
                                LogLevel::Info,
                                LogActor::Human,
                                false,
                                true,
                                "app.exit",
                                "loopstudio",
                                "alt_f4",
                            );
                            let _ = rt.proj.sem_log.flush_to_os(&mut client, win.wid);
                            rt.close_audio();
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if rt.handle_key(k.vk, k.modifiers) {
                            let detail = rt.proj.status.clone();
                            rt.proj.sem_log.log_human(
                                now_ms(),
                                NID_GRID_DOC,
                                "key",
                                "LoopStudio",
                                &detail,
                            );
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & (MK_LBUTTON | MK_RBUTTON)) != 0 => {
                            let right = (p.buttons & MK_RBUTTON) != 0 && (p.buttons & MK_LBUTTON) == 0;
                            if !right && win.close_btn_rect().contains_point(p.x, p.y) {
                                rt.proj.sem_log.record(
                                    now_ms(),
                                    NID_APP_CTL,
                                    0,
                                    LogKind::Lifecycle,
                                    LogLevel::Info,
                                    LogActor::Human,
                                    false,
                                    true,
                                    "app.exit",
                                    "loopstudio",
                                    "close_button",
                                );
                                let _ = rt.proj.sem_log.flush_to_os(&mut client, win.wid);
                                rt.close_audio();
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) = hit_test(&l, &rt.proj, p.x, p.y) {
                                win_drag = None;
                                redraw |= rt.handle_click(hit, right);
                            } else if !right && win.is_in_titlebar(p.x, p.y) {
                                win_drag = Some((p.x, p.y));
                            } else {
                                rt.proj.filename_focused = false;
                                redraw = true;
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((ox, oy)) = win_drag {
                                let nx = p.screen_x - ox;
                                let ny = (p.screen_y - oy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let next_h = hit_test(&l, &rt.proj, p.x, p.y);
                                if next_h != hovered {
                                    hovered = next_h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            win_drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.files_card.contains_point(p.x, p.y) {
                                let max_s = rt.proj.home_files.len().saturating_sub(FILES_VISIBLE);
                                if p.wheel > 0 {
                                    rt.proj.file_scroll = rt.proj.file_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    rt.proj.file_scroll = (rt.proj.file_scroll + 1).min(max_s);
                                }
                                rt.proj.sem_log.log_human(
                                    now_ms(),
                                    NID_FILES_SCROLL,
                                    "wheel.scroll",
                                    "Home Audio Files",
                                    &format!("offset={}", rt.proj.file_scroll),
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
                draw_app(&mut client, &mut win, &font, &rt.proj, &l, hovered);
                build_semantic_tree(&rt.proj, &l).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                build_semantic_tree(&rt.proj, &l).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
            }

            let _ = rt.proj.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                rt.close_audio();
                return 0;
            }
            let wait_res = if rt.proj.playing {
                client.wait_next(&[], 33_000_000).map(|_| ())
            } else {
                client.wait_forever()
            };
            if wait_res.is_err() {
                rt.close_audio();
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let proj = model::Project::new_default();
        let l = layout::build_layout();
        println!("{}", semantic::schema_json(&proj, &l));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
