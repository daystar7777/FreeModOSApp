//! SoundLab — Native FreeModOS `uitk` WAV waveform editor, DSP workbench, and tone synthesizer.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use app_semantic::{
        dispatch_semantic_act_logged, LogActor, LogKind, LogLevel, SemanticLogger,
        SemanticOutcome, NID_APP_CTL,
    };
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{fonts, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
        MK_RBUTTON, MK_SHIFT, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE,
        POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
        VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{
            amp_to_db_tenths, compute_waveform_columns, format_db_tenths, format_file_size,
            format_short_sec, format_timecode, freq_note_hint, FocusedInput, SoundLabEngine,
            PRESET_NAMES, SAMPLE_RATES, SPECTRUM_BANDS,
        },
        layout::{
            self, BrowseDir, DspEffect, EditAction, HitTarget, SidebarTab, WaveShape,
            EDIT_BUTTONS, FILE_VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
        },
        semantic::{self, SemanticEffect},
        storage::{self, OptionalAudioOut},
    };

    // High-contrast dark-glass audio studio palette harmonized with SoundLab's cyan identity.
    const BG_BASE: Color = Color::rgb(12, 18, 30);
    const BG_TOOLBAR: Color = Color::rgb(19, 28, 44);
    const BG_SUBBAR: Color = Color::rgb(15, 22, 36);
    const BG_SIDEBAR: Color = Color::rgb(17, 25, 41);
    const BG_CARD: Color = Color::rgb(22, 33, 52);
    const BG_SCOPE: Color = Color::rgb(8, 13, 24);
    const BG_INPUT: Color = Color::rgb(9, 14, 24);
    const BG_STATUS: Color = Color::rgb(11, 17, 29);

    const BORDER_SUBTLE: Color = Color::rgb(37, 52, 78);
    const BORDER_BRIGHT: Color = Color::rgb(70, 98, 138);
    const GRID_MAJOR: Color = Color::rgb(26, 40, 62);
    const GRID_ZERO: Color = Color::rgb(46, 68, 98);

    const TEXT_MAIN: Color = Color::rgb(241, 246, 252);
    const TEXT_SUB: Color = Color::rgb(148, 170, 200);
    const TEXT_DIM: Color = Color::rgb(94, 116, 148);

    const CYAN_PRIMARY: Color = Color::rgb(14, 116, 144);
    const CYAN_BRIGHT: Color = Color::rgb(34, 211, 238);
    const CYAN_GLOW: Color = Color::rgb(125, 211, 252);
    const CYAN_DARK: Color = Color::rgb(16, 52, 74);

    const WAVE_L: Color = Color::rgb(34, 211, 238);
    const WAVE_R: Color = Color::rgb(56, 189, 248);
    const WAVE_RMS: Color = Color::rgb(16, 185, 129);
    const WAVE_SEL_L: Color = Color::rgb(125, 240, 255);
    const WAVE_SEL_RMS: Color = Color::rgb(52, 211, 153);

    const SEL_OVERLAY: Color = Color::rgb(34, 160, 210);
    const AMBER: Color = Color::rgb(251, 191, 36);
    const EMERALD: Color = Color::rgb(52, 211, 153);
    const ROSE: Color = Color::rgb(251, 113, 133);
    const BTN_BG: Color = Color::rgb(28, 40, 62);
    const BTN_HOVER: Color = Color::rgb(38, 54, 82);
    const BTN_DISABLED: Color = Color::rgb(20, 28, 44);

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window { ox: i32, oy: i32 },
        WaveSelect { start_x: i32, anchor_frame: usize, moved: bool },
        RulerScrub,
        MinimapScrub,
    }

    struct SoundLabApp {
        eng: SoundLabEngine,
        hover: Option<HitTarget>,
        drag: Option<DragMode>,
        audio: Option<OptionalAudioOut>,
        last_tick_ns: u64,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl SoundLabApp {
        fn new() -> Self {
            storage::ensure_appdata_dir();
            let mut eng = SoundLabEngine::new_demo();
            let ts = now_ms();
            if let Some(saved) = storage::load_session_text() {
                if eng.deserialize_session(&saved) {
                    eng.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "session.load",
                        storage::SESSION_PATH,
                        "restored",
                    );
                } else {
                    eng.sem_log.log_error(
                        ts,
                        0,
                        "session.load",
                        storage::SESSION_PATH,
                        "invalid session config",
                    );
                }
            }
            eng.file_entries = storage::list_wav_files(eng.browse_dir.path());
            Self {
                eng,
                hover: None,
                drag: None,
                audio: None,
                last_tick_ns: syscall::clock_ns(),
                semantic_hash: 0,
                last_win_pos: (WIN_X, WIN_Y),
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.eng.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "soundlab",
                reason,
            );
            let _ = self.eng.sem_log.flush_to_os(client, wid);
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.eng);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
            self.last_win_pos = (win.x, win.y);
        }

        fn apply_semantic_effect(&mut self, effect: SemanticEffect) {
            match effect {
                SemanticEffect::None => {}
                SemanticEffect::SyncAudio => self.sync_audio_on_play(),
                SemanticEffect::StopAudio => self.close_audio(),
                SemanticEffect::StopAudioAndPersist => {
                    self.close_audio();
                    self.persist_session();
                }
                SemanticEffect::PersistSession => self.persist_session(),
                SemanticEffect::RefreshFiles => self.refresh_files(),
                SemanticEffect::SaveWav => self.save_wav(LogActor::Agent),
                SemanticEffect::QuickExport => {
                    self.eng.browse_dir = BrowseDir::AppData;
                    self.save_wav(LogActor::Agent);
                }
                SemanticEffect::LoadSelectedFile => self.load_selected_file(LogActor::Agent),
                SemanticEffect::DeleteSelectedFile => self.delete_selected_file(LogActor::Agent),
            }
        }

        fn persist_session(&self) {
            let text = self.eng.serialize_session();
            let _ = storage::save_session_text(&text);
        }

        fn close_audio(&mut self) {
            if let Some(a) = self.audio.take() {
                a.close();
            }
        }

        fn sync_audio_on_play(&mut self) {
            if !self.eng.playing {
                if let Some(a) = self.audio.as_mut() {
                    a.set_playing(false);
                }
                return;
            }
            self.last_tick_ns = syscall::clock_ns();
            let sr = self.eng.clip.sample_rate;
            let ch = self.eng.clip.channels;
            let need_reopen = match self.audio.as_ref() {
                Some(a) => !a.matches(sr, ch),
                None => true,
            };
            if need_reopen {
                self.close_audio();
                self.audio = OptionalAudioOut::open(sr, ch);
            } else if let Some(a) = self.audio.as_mut() {
                a.set_playing(true);
            }
        }

        fn tick_playback(&mut self) -> bool {
            if !self.eng.playing {
                return false;
            }
            let now = syscall::clock_ns();
            let elapsed_ns = now.saturating_sub(self.last_tick_ns);
            if elapsed_ns < 28_000_000 {
                return false;
            }
            self.last_tick_ns = now;
            // Clamp elapsed step to 120ms max so pause/resume never jumps wildly
            let step_ms = (elapsed_ns / 1_000_000).clamp(20, 120);
            let delta_frames =
                ((self.eng.clip.sample_rate as u64 * step_ms) / 1_000).max(1) as usize;
            let prev_head = self.eng.playhead;
            if let Some(a) = self.audio.as_mut() {
                if !a.write_frames(&self.eng.clip, prev_head, delta_frames) {
                    self.close_audio();
                }
            }
            let still_playing = self.eng.advance_playhead(delta_frames);
            if !still_playing {
                self.close_audio();
            }
            true
        }

        fn refresh_files(&mut self) {
            self.eng.file_entries = storage::list_wav_files(self.eng.browse_dir.path());
            self.eng.selected_file = None;
            self.eng.file_scroll = 0;
            let n = self.eng.file_entries.len();
            self.eng.status_msg = format!("{} — {n} WAV file(s)", self.eng.browse_dir.path());
            self.eng.status_ok = true;
        }

        fn save_wav(&mut self, actor: LogActor) {
            let ts = now_ms();
            let path = self.eng.formatted_export_path();
            match storage::save_wav_file(&path, &self.eng.clip) {
                Ok(bytes) => {
                    self.eng.dirty = false;
                    self.eng.status_msg =
                        format!("Saved {path} ({})", format_file_size(bytes as u64));
                    self.eng.status_ok = true;
                    self.eng.sem_log.log_file(
                        ts,
                        actor,
                        "wav.save",
                        &path,
                        &format!("{}B {}f", bytes, self.eng.clip.frames()),
                    );
                    self.persist_session();
                    self.eng.file_entries = storage::list_wav_files(self.eng.browse_dir.path());
                }
                Err(msg) => {
                    self.eng.status_msg = format!("Save failed: {msg}");
                    self.eng.status_ok = false;
                    self.eng
                        .sem_log
                        .log_error(ts, semantic::ID_BTN_SAVE_WAV, "wav.save", &path, msg);
                }
            }
        }

        fn load_selected_file(&mut self, actor: LogActor) {
            let ts = now_ms();
            let Some(idx) = self.eng.selected_file else {
                self.eng.status_msg = String::from("Select a .wav file in the list first");
                self.eng.status_ok = false;
                return;
            };
            let Some(entry) = self.eng.file_entries.get(idx).cloned() else {
                return;
            };
            match storage::load_wav_file(&entry.path) {
                Ok(clip) => {
                    let frames = clip.frames();
                    self.close_audio();
                    self.eng.load_clip(clip, &entry.name);
                    self.eng.export_name = entry.name.clone();
                    self.eng.sem_log.log_file(
                        ts,
                        actor,
                        "wav.load",
                        &entry.path,
                        &format!("{}f", frames),
                    );
                    self.persist_session();
                }
                Err(msg) => {
                    self.eng.status_msg = format!("Open {}: {msg}", entry.name);
                    self.eng.status_ok = false;
                    self.eng
                        .sem_log
                        .log_error(ts, semantic::ID_BTN_FILE_LOAD, "wav.load", &entry.path, msg);
                }
            }
        }

        fn delete_selected_file(&mut self, actor: LogActor) {
            let ts = now_ms();
            let Some(idx) = self.eng.selected_file else {
                self.eng.status_msg = String::from("Select a file in AppData to delete");
                self.eng.status_ok = false;
                return;
            };
            let Some(entry) = self.eng.file_entries.get(idx).cloned() else {
                return;
            };
            if self.eng.browse_dir != BrowseDir::AppData {
                self.eng.status_msg =
                    String::from("Delete only allowed inside AppData (/home/.appdata/soundlab)");
                self.eng.status_ok = false;
                self.eng.sem_log.log_error(
                    ts,
                    semantic::ID_BTN_FILE_DELETE,
                    "wav.delete",
                    &entry.path,
                    "outside appdata",
                );
                return;
            }
            if storage::delete_appdata_wav(&entry.path) {
                self.eng.status_msg = format!("Deleted {}", entry.name);
                self.eng.status_ok = true;
                self.eng
                    .sem_log
                    .log_file(ts, actor, "wav.delete", &entry.path, "deleted");
                self.eng.file_entries = storage::list_wav_files(self.eng.browse_dir.path());
                self.eng.selected_file = None;
            } else {
                self.eng.status_msg = format!("Could not delete {}", entry.name);
                self.eng.status_ok = false;
                self.eng.sem_log.log_error(
                    ts,
                    semantic::ID_BTN_FILE_DELETE,
                    "wav.delete",
                    &entry.path,
                    "unlink failed",
                );
            }
        }

        fn handle_hit(&mut self, target: HitTarget, px: i32, buttons: u32) -> bool {
            let is_text_target = matches!(
                target,
                HitTarget::FilenameInput
                    | HitTarget::FreqInput
                    | HitTarget::DurInput
                    | HitTarget::AmpInput
            );
            if !is_text_target {
                if matches!(
                    self.eng.focused_input,
                    FocusedInput::SynthFreq | FocusedInput::SynthDur | FocusedInput::SynthAmp
                ) {
                    if self.eng.commit_param_input() {
                        self.persist_session();
                    }
                } else {
                    self.eng.clear_input_focus();
                }
            }
            match target {
                HitTarget::PlayPause => {
                    self.eng.toggle_play();
                    self.sync_audio_on_play();
                    true
                }
                HitTarget::Stop => {
                    self.close_audio();
                    self.eng.stop_playback();
                    true
                }
                HitTarget::LoopToggle => {
                    self.eng.loop_enabled = !self.eng.loop_enabled;
                    self.eng.status_msg = if self.eng.loop_enabled {
                        String::from("Loop playback ON")
                    } else {
                        String::from("Loop playback OFF")
                    };
                    self.eng.status_ok = true;
                    self.persist_session();
                    true
                }
                HitTarget::ZoomOut => {
                    self.eng.zoom_out(None);
                    true
                }
                HitTarget::ZoomFit => {
                    self.eng.zoom_fit();
                    true
                }
                HitTarget::ZoomIn => {
                    self.eng.zoom_in(None);
                    true
                }
                HitTarget::Undo => {
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.undo();
                    true
                }
                HitTarget::Redo => {
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.redo();
                    true
                }
                HitTarget::Edit(action) => {
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.apply_edit(action);
                    true
                }
                HitTarget::Tab(tab) => {
                    self.eng.active_tab = tab;
                    self.eng.focused_semantic_id = Some(match tab {
                        SidebarTab::Synth => semantic::ID_TAB_SYNTH,
                        SidebarTab::FxInfo => semantic::ID_TAB_FX_INFO,
                        SidebarTab::Files => semantic::ID_TAB_FILES,
                    });
                    if tab == SidebarTab::Files {
                        self.eng.file_entries = storage::list_wav_files(self.eng.browse_dir.path());
                    }
                    true
                }
                HitTarget::SynthWave(shape) => {
                    self.eng.synth.shape = shape;
                    self.eng.status_msg = format!("Oscillator waveform: {}", shape.label());
                    self.eng.status_ok = true;
                    self.persist_session();
                    true
                }
                HitTarget::FreqDown => {
                    self.eng.step_freq(-1);
                    self.persist_session();
                    true
                }
                HitTarget::FreqInput => {
                    self.eng.focus_input(FocusedInput::SynthFreq);
                    self.eng.focused_semantic_id = Some(semantic::ID_FREQ_INPUT);
                    true
                }
                HitTarget::FreqUp => {
                    self.eng.step_freq(1);
                    self.persist_session();
                    true
                }
                HitTarget::DurDown => {
                    self.eng.step_duration(-1);
                    self.persist_session();
                    true
                }
                HitTarget::DurInput => {
                    self.eng.focus_input(FocusedInput::SynthDur);
                    self.eng.focused_semantic_id = Some(semantic::ID_DUR_INPUT);
                    true
                }
                HitTarget::DurUp => {
                    self.eng.step_duration(1);
                    self.persist_session();
                    true
                }
                HitTarget::AmpDown => {
                    self.eng.step_amp(-1);
                    self.persist_session();
                    true
                }
                HitTarget::AmpInput => {
                    self.eng.focus_input(FocusedInput::SynthAmp);
                    self.eng.focused_semantic_id = Some(semantic::ID_AMP_INPUT);
                    true
                }
                HitTarget::AmpUp => {
                    self.eng.step_amp(1);
                    self.persist_session();
                    true
                }
                HitTarget::RateOption(idx) => {
                    if idx < SAMPLE_RATES.len() {
                        self.eng.synth.rate_index = idx;
                        self.eng.status_msg = format!("Synth rate: {} Hz", SAMPLE_RATES[idx]);
                        self.eng.status_ok = true;
                        self.persist_session();
                    }
                    true
                }
                HitTarget::SynthGenerate => {
                    self.close_audio();
                    self.eng.generate_synth();
                    self.persist_session();
                    true
                }
                HitTarget::SynthMixOver => {
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.mix_synth_over();
                    true
                }
                HitTarget::Preset(idx) => {
                    self.close_audio();
                    self.eng.load_preset(idx);
                    self.persist_session();
                    true
                }
                HitTarget::Dsp(fx) => {
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.apply_dsp(fx);
                    true
                }
                HitTarget::QuickExport => {
                    self.eng.browse_dir = BrowseDir::AppData;
                    self.save_wav(LogActor::Human);
                    true
                }
                HitTarget::Browse(dir) => {
                    self.eng.browse_dir = dir;
                    self.refresh_files();
                    true
                }
                HitTarget::FilesRefresh => {
                    self.refresh_files();
                    true
                }
                HitTarget::FileScrollUp => {
                    self.eng.file_scroll = self.eng.file_scroll.saturating_sub(1);
                    true
                }
                HitTarget::FileScrollDown => {
                    let max_scroll = self.eng.file_entries.len().saturating_sub(FILE_VISIBLE_ROWS);
                    self.eng.file_scroll = (self.eng.file_scroll + 1).min(max_scroll);
                    true
                }
                HitTarget::FileRow(vis_row) => {
                    let idx = self.eng.file_scroll + vis_row;
                    if idx < self.eng.file_entries.len() {
                        if self.eng.selected_file == Some(idx) {
                            self.load_selected_file(LogActor::Human);
                        } else {
                            self.eng.selected_file = Some(idx);
                            let name = self.eng.file_entries[idx].name.clone();
                            self.eng.export_name = name.clone();
                            self.eng.status_msg =
                                format!("Selected {name} — click again or Load to open");
                            self.eng.status_ok = true;
                        }
                    }
                    true
                }
                HitTarget::FileLoad => {
                    self.load_selected_file(LogActor::Human);
                    true
                }
                HitTarget::FileDelete => {
                    self.delete_selected_file(LogActor::Human);
                    true
                }
                HitTarget::FilenameInput => {
                    self.eng.focus_input(FocusedInput::Filename);
                    self.eng.focused_semantic_id = Some(semantic::ID_FILENAME_INPUT);
                    true
                }
                HitTarget::SaveWav => {
                    self.save_wav(LogActor::Human);
                    true
                }
                HitTarget::ToggleChannelView => {
                    if self.eng.toggle_split_stereo() {
                        self.persist_session();
                    }
                    true
                }
                HitTarget::Ruler => {
                    let rr = layout::ruler_rect();
                    let f = self.eng.x_to_frame(px, rr.left, rr.width());
                    self.eng.seek(f);
                    self.drag = Some(DragMode::RulerScrub);
                    true
                }
                HitTarget::Waveform => {
                    let wr = layout::waveform_rect();
                    let f = self.eng.x_to_frame(px, wr.left, wr.width());
                    if (buttons & (MK_RBUTTON | MK_SHIFT)) != 0 {
                        let anchor = self.eng.sel_anchor.unwrap_or(self.eng.playhead);
                        self.eng.set_selection(anchor, f);
                        self.eng.status_msg = self.selection_status_text();
                        self.eng.status_ok = true;
                    } else {
                        self.eng.playhead = f;
                        self.eng.sel_anchor = Some(f);
                        self.eng.sel_end = Some(f);
                        self.eng.refresh_live_meter_and_spectrum();
                        self.drag = Some(DragMode::WaveSelect {
                            start_x: px,
                            anchor_frame: f,
                            moved: false,
                        });
                    }
                    true
                }
                HitTarget::Minimap => {
                    let mr = layout::minimap_rect();
                    self.eng.scrub_minimap(px, mr.left, mr.width());
                    self.drag = Some(DragMode::MinimapScrub);
                    true
                }
            }
        }

        fn selection_status_text(&self) -> String {
            if let Some((lo, hi)) = self.eng.selection_range() {
                format!(
                    "Selected {} – {} ({})",
                    format_short_sec(self.eng.clip.frame_to_ms(lo)),
                    format_short_sec(self.eng.clip.frame_to_ms(hi)),
                    format_short_sec(self.eng.clip.frame_to_ms(hi - lo))
                )
            } else {
                format!(
                    "Playhead at {}",
                    format_timecode(self.eng.clip.frame_to_ms(self.eng.playhead))
                )
            }
        }

        fn cycle_tab_focus(&mut self, reverse: bool) {
            // Commit any active inline synth param edit before switching focus
            if matches!(
                self.eng.focused_input,
                FocusedInput::SynthFreq | FocusedInput::SynthDur | FocusedInput::SynthAmp
            ) {
                let cur = self.eng.focused_input;
                if self.eng.commit_param_input() {
                    self.persist_session();
                }
                if !reverse {
                    match cur {
                        FocusedInput::SynthFreq => {
                            self.eng.focus_input(FocusedInput::SynthDur);
                            self.eng.focused_semantic_id = Some(semantic::ID_DUR_INPUT);
                            return;
                        }
                        FocusedInput::SynthDur => {
                            self.eng.focus_input(FocusedInput::SynthAmp);
                            self.eng.focused_semantic_id = Some(semantic::ID_AMP_INPUT);
                            return;
                        }
                        _ => {}
                    }
                } else {
                    match cur {
                        FocusedInput::SynthAmp => {
                            self.eng.focus_input(FocusedInput::SynthDur);
                            self.eng.focused_semantic_id = Some(semantic::ID_DUR_INPUT);
                            return;
                        }
                        FocusedInput::SynthDur => {
                            self.eng.focus_input(FocusedInput::SynthFreq);
                            self.eng.focused_semantic_id = Some(semantic::ID_FREQ_INPUT);
                            return;
                        }
                        _ => {}
                    }
                }
            }

            if self.eng.focused_input == FocusedInput::Filename || self.eng.export_focused {
                self.eng.clear_input_focus();
                if reverse {
                    self.eng.active_tab = SidebarTab::Files;
                    self.eng.focused_semantic_id = Some(semantic::ID_TAB_FILES);
                    self.eng.status_msg = String::from("Focused Files tab");
                    self.eng.status_ok = true;
                } else {
                    self.eng.active_tab = SidebarTab::Synth;
                    self.eng.focused_semantic_id = Some(semantic::ID_TAB_SYNTH);
                    self.eng.status_msg = String::from("Switched to Synth tab");
                    self.eng.status_ok = true;
                }
                return;
            }

            if !reverse {
                match self.eng.active_tab {
                    SidebarTab::Synth => {
                        self.eng.active_tab = SidebarTab::FxInfo;
                        self.eng.focused_semantic_id = Some(semantic::ID_TAB_FX_INFO);
                        self.eng.status_msg = String::from("Switched to FX / Info tab");
                        self.eng.status_ok = true;
                    }
                    SidebarTab::FxInfo => {
                        self.eng.active_tab = SidebarTab::Files;
                        self.eng.focused_semantic_id = Some(semantic::ID_TAB_FILES);
                        self.eng.file_entries = storage::list_wav_files(self.eng.browse_dir.path());
                        self.eng.status_msg = String::from("Switched to Files tab");
                        self.eng.status_ok = true;
                    }
                    SidebarTab::Files => {
                        self.eng.focus_input(FocusedInput::Filename);
                        self.eng.focused_semantic_id = Some(semantic::ID_FILENAME_INPUT);
                    }
                }
            } else {
                match self.eng.active_tab {
                    SidebarTab::Synth => {
                        self.eng.active_tab = SidebarTab::Files;
                        self.eng.file_entries = storage::list_wav_files(self.eng.browse_dir.path());
                        self.eng.focus_input(FocusedInput::Filename);
                        self.eng.focused_semantic_id = Some(semantic::ID_FILENAME_INPUT);
                    }
                    SidebarTab::FxInfo => {
                        self.eng.active_tab = SidebarTab::Synth;
                        self.eng.focused_semantic_id = Some(semantic::ID_TAB_SYNTH);
                        self.eng.status_msg = String::from("Switched to Synth tab");
                        self.eng.status_ok = true;
                    }
                    SidebarTab::Files => {
                        self.eng.active_tab = SidebarTab::FxInfo;
                        self.eng.focused_semantic_id = Some(semantic::ID_TAB_FX_INFO);
                        self.eng.status_msg = String::from("Switched to FX / Info tab");
                        self.eng.status_ok = true;
                    }
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            // Global Tab / Shift+Tab focus switching
            if vk == VK_TAB && !ctrl {
                self.cycle_tab_focus(shift);
                return true;
            }

            // Global Ctrl+S Save WAV (works even while editing filename or synth params)
            if ctrl && vk == 0x53 {
                if matches!(
                    self.eng.focused_input,
                    FocusedInput::SynthFreq | FocusedInput::SynthDur | FocusedInput::SynthAmp
                ) {
                    let _ = self.eng.commit_param_input();
                } else {
                    self.eng.clear_input_focus();
                }
                self.save_wav(LogActor::Human);
                return true;
            }

            // Active inline text input (Export Filename or Synth Freq/Dur/Amp)
            if self.eng.export_focused || self.eng.focused_input != FocusedInput::None {
                let kind = if self.eng.focused_input != FocusedInput::None {
                    self.eng.focused_input
                } else {
                    FocusedInput::Filename
                };
                match vk {
                    VK_ESCAPE => {
                        self.eng.clear_input_focus();
                        self.eng.status_msg = String::from("Cancelled editing");
                        self.eng.status_ok = true;
                        return true;
                    }
                    VK_RETURN => {
                        if kind == FocusedInput::Filename {
                            self.eng.clear_input_focus();
                            self.save_wav(LogActor::Human);
                        } else if self.eng.commit_param_input() {
                            self.persist_session();
                        }
                        return true;
                    }
                    VK_BACK => {
                        if kind == FocusedInput::Filename {
                            self.eng.export_name.pop();
                        } else {
                            self.eng.param_edit_buf.pop();
                        }
                        return true;
                    }
                    _ => {
                        if !ctrl {
                            if let Some(ch) = vk_to_ascii(vk, mods) {
                                let c = ch as char;
                                match kind {
                                    FocusedInput::Filename => {
                                        if (c.is_ascii_alphanumeric()
                                            || matches!(c, '_' | '-' | '.'))
                                            && self.eng.export_name.len() < 36
                                        {
                                            self.eng.export_name.push(c);
                                            return true;
                                        }
                                    }
                                    FocusedInput::SynthFreq | FocusedInput::SynthAmp => {
                                        if c.is_ascii_digit() && self.eng.param_edit_buf.len() < 4 {
                                            self.eng.param_edit_buf.push(c);
                                            return true;
                                        }
                                    }
                                    FocusedInput::SynthDur => {
                                        let ok_dot =
                                            c == '.' && !self.eng.param_edit_buf.contains('.');
                                        if (c.is_ascii_digit() || ok_dot)
                                            && self.eng.param_edit_buf.len() < 5
                                        {
                                            self.eng.param_edit_buf.push(c);
                                            return true;
                                        }
                                    }
                                    FocusedInput::None => {}
                                }
                            }
                        }
                    }
                }
                return false;
            }

            if ctrl {
                match vk {
                    0x5A if shift => {
                        // Ctrl+Shift+Z Redo
                        self.close_audio();
                        self.eng.playing = false;
                        self.eng.redo();
                        return true;
                    }
                    0x5A => {
                        // Ctrl+Z Undo
                        self.close_audio();
                        self.eng.playing = false;
                        self.eng.undo();
                        return true;
                    }
                    0x59 => {
                        // Ctrl+Y Redo
                        self.close_audio();
                        self.eng.playing = false;
                        self.eng.redo();
                        return true;
                    }
                    0x41 => {
                        // Ctrl+A Select All
                        self.eng.select_all();
                        return true;
                    }
                    _ => {}
                }
            }

            let step = (self.eng.clip.sample_rate as usize / 4).max(256); // 250ms jump
            match vk {
                VK_SPACE => {
                    self.eng.toggle_play();
                    self.sync_audio_on_play();
                    true
                }
                VK_ESCAPE => {
                    self.eng.clear_selection();
                    true
                }
                VK_UP => {
                    match self.eng.active_tab {
                        SidebarTab::Files => {
                            let len = self.eng.file_entries.len();
                            if len > 0 {
                                let next = match self.eng.selected_file {
                                    Some(i) => i.saturating_sub(1),
                                    None => 0,
                                };
                                self.eng.selected_file = Some(next);
                                if next < self.eng.file_scroll {
                                    self.eng.file_scroll = next;
                                }
                                let name = self.eng.file_entries[next].name.clone();
                                self.eng.export_name = name.clone();
                                self.eng.status_msg =
                                    format!("Selected {name} — press Enter to open");
                                self.eng.status_ok = true;
                            }
                            true
                        }
                        SidebarTab::Synth => {
                            self.eng.step_freq(1);
                            self.persist_session();
                            true
                        }
                        SidebarTab::FxInfo => false,
                    }
                }
                VK_DOWN => {
                    match self.eng.active_tab {
                        SidebarTab::Files => {
                            let len = self.eng.file_entries.len();
                            if len > 0 {
                                let next = match self.eng.selected_file {
                                    Some(i) => (i + 1).min(len - 1),
                                    None => 0,
                                };
                                self.eng.selected_file = Some(next);
                                if next >= self.eng.file_scroll + FILE_VISIBLE_ROWS {
                                    self.eng.file_scroll = next + 1 - FILE_VISIBLE_ROWS;
                                }
                                let name = self.eng.file_entries[next].name.clone();
                                self.eng.export_name = name.clone();
                                self.eng.status_msg =
                                    format!("Selected {name} — press Enter to open");
                                self.eng.status_ok = true;
                            }
                            true
                        }
                        SidebarTab::Synth => {
                            self.eng.step_freq(-1);
                            self.persist_session();
                            true
                        }
                        SidebarTab::FxInfo => false,
                    }
                }
                VK_RETURN => {
                    if self.eng.active_tab == SidebarTab::Files && self.eng.selected_file.is_some()
                    {
                        self.load_selected_file(LogActor::Human);
                        true
                    } else {
                        false
                    }
                }
                VK_HOME => {
                    self.eng.seek(0);
                    true
                }
                VK_END => {
                    self.eng.seek(self.eng.clip.frames());
                    true
                }
                VK_LEFT => {
                    self.eng.seek(self.eng.playhead.saturating_sub(step));
                    true
                }
                VK_RIGHT => {
                    self.eng.seek(self.eng.playhead.saturating_add(step));
                    true
                }
                VK_DELETE | VK_BACK => {
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.cut_selection();
                    true
                }
                0xBB => {
                    // '=' / '+' Zoom in
                    self.eng.zoom_in(None);
                    true
                }
                0xBD => {
                    // '-' Zoom out
                    self.eng.zoom_out(None);
                    true
                }
                0x30 => {
                    // '0' Fit zoom
                    self.eng.zoom_fit();
                    true
                }
                0x31 => {
                    self.eng.active_tab = SidebarTab::Synth;
                    self.eng.focused_semantic_id = Some(semantic::ID_TAB_SYNTH);
                    true
                }
                0x32 => {
                    self.eng.active_tab = SidebarTab::FxInfo;
                    self.eng.focused_semantic_id = Some(semantic::ID_TAB_FX_INFO);
                    true
                }
                0x33 => {
                    self.eng.active_tab = SidebarTab::Files;
                    self.eng.focused_semantic_id = Some(semantic::ID_TAB_FILES);
                    self.eng.file_entries = storage::list_wav_files(self.eng.browse_dir.path());
                    true
                }
                0x53 => {
                    // 's' Stop
                    self.close_audio();
                    self.eng.stop_playback();
                    true
                }
                0x4C => {
                    // 'l' Loop toggle
                    self.eng.loop_enabled = !self.eng.loop_enabled;
                    self.eng.status_msg = if self.eng.loop_enabled {
                        String::from("Loop playback ON")
                    } else {
                        String::from("Loop playback OFF")
                    };
                    self.eng.status_ok = true;
                    true
                }
                0x54 => {
                    // 't' Trim
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.apply_edit(EditAction::Trim);
                    true
                }
                0x4E => {
                    // 'n' Normalize
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.apply_edit(EditAction::Normalize);
                    true
                }
                0x49 => {
                    // 'i' Fade In
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.apply_edit(EditAction::FadeIn);
                    true
                }
                0x4F => {
                    // 'o' Fade Out
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.apply_edit(EditAction::FadeOut);
                    true
                }
                0x52 => {
                    // 'r' Reverse
                    self.close_audio();
                    self.eng.playing = false;
                    self.eng.apply_edit(EditAction::Reverse);
                    true
                }
                0x47 => {
                    // 'g' Generate synth tone
                    self.close_audio();
                    self.eng.generate_synth();
                    true
                }
                _ => false,
            }
        }

        fn cursor_for_hover(&self) -> u32 {
            match self.hover {
                Some(
                    HitTarget::Waveform
                    | HitTarget::Ruler
                    | HitTarget::FilenameInput
                    | HitTarget::FreqInput
                    | HitTarget::DurInput
                    | HitTarget::AmpInput,
                ) => CURSOR_IBEAM,
                Some(_) => CURSOR_HAND,
                None => CURSOR_ARROW,
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            let title = if self.eng.dirty {
                format!("SoundLab — {}*", self.eng.clip_name)
            } else {
                format!("SoundLab — {}", self.eng.clip_name)
            };
            widgets::draw_window_frame(&mut surf, font, &title, win.active, true);

            // Base client background
            surf.fill_rect(win.client_rect(), BG_BASE);

            self.draw_toolbar(&mut surf, font);
            self.draw_edit_ribbon(&mut surf, font);
            self.draw_sidebar(&mut surf, font);
            self.draw_main_stage(&mut surf, font);
            self.draw_status_bar(&mut surf, font);

            drop(surf);
            let _ = client.commit_full(win);
        }

        fn draw_pill_btn(
            &self,
            s: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            r: Rect,
            label: &str,
            target: HitTarget,
            primary: bool,
            active: bool,
            enabled: bool,
        ) {
            let hovered = self.hover == Some(target) && enabled;
            let (bg, border, fg) = if !enabled {
                (BTN_DISABLED, BORDER_SUBTLE, TEXT_DIM)
            } else if primary {
                let b = if hovered { CYAN_BRIGHT } else { CYAN_PRIMARY };
                (b, CYAN_GLOW, if hovered { BG_SCOPE } else { TEXT_MAIN })
            } else if active {
                (CYAN_DARK, CYAN_BRIGHT, CYAN_GLOW)
            } else if hovered {
                (BTN_HOVER, BORDER_BRIGHT, TEXT_MAIN)
            } else {
                (BTN_BG, BORDER_SUBTLE, TEXT_MAIN)
            };
            s.fill_rounded_rect(r, 5, bg);
            s.draw_rounded_outline(r, 5, border);
            let w = fonts::text_width(fonts::Weight::Regular, 12, label);
            let tx = r.left + ((r.width() - w) / 2).max(3);
            let ty = r.top + (r.height() - FONT_H) / 2;
            let clip = Rect::new(r.left + 2, r.top, r.right - 2, r.bottom);
            fonts::draw_text(s, font, fonts::Weight::Regular, 12, tx, ty, label, fg, clip);
        }

        fn draw_toolbar(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = layout::toolbar_rect();
            s.fill_rect(bar, BG_TOOLBAR);
            s.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), BORDER_SUBTLE);

            // Play / Pause
            let play_label = if self.eng.playing { "Pause" } else { "Play" };
            self.draw_pill_btn(
                s,
                font,
                layout::play_btn_rect(),
                play_label,
                HitTarget::PlayPause,
                true,
                self.eng.playing,
                self.eng.clip.frames() > 0,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::stop_btn_rect(),
                "Stop",
                HitTarget::Stop,
                false,
                false,
                true,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::loop_btn_rect(),
                "Loop",
                HitTarget::LoopToggle,
                false,
                self.eng.loop_enabled,
                true,
            );

            // Timecode LCD readout
            let lcd = layout::timecode_rect();
            s.fill_rounded_rect(lcd, 5, BG_SCOPE);
            s.draw_rounded_outline(lcd, 5, BORDER_SUBTLE);
            let cur_ms = self.eng.clip.frame_to_ms(self.eng.playhead);
            let tot_ms = self.eng.clip.duration_ms();
            let tc = format!("{} / {}", format_timecode(cur_ms), format_short_sec(tot_ms));
            let ty = lcd.top + (lcd.height() - FONT_H) / 2;
            let clip = Rect::new(lcd.left + 6, lcd.top, lcd.right - 4, lcd.bottom);
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                lcd.left + 8,
                ty,
                &tc,
                if self.eng.playing { AMBER } else { CYAN_BRIGHT },
                clip,
            );

            // Zoom & History
            self.draw_pill_btn(
                s,
                font,
                layout::zoom_out_rect(),
                "-",
                HitTarget::ZoomOut,
                false,
                false,
                self.eng.zoom_level > 0,
            );
            let zlabel = format!("{}x", self.eng.zoom_factor());
            self.draw_pill_btn(
                s,
                font,
                layout::zoom_fit_rect(),
                &zlabel,
                HitTarget::ZoomFit,
                false,
                self.eng.zoom_level > 0,
                true,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::zoom_in_rect(),
                "+",
                HitTarget::ZoomIn,
                false,
                false,
                self.eng.zoom_level < 5,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::undo_btn_rect(),
                "Undo",
                HitTarget::Undo,
                false,
                false,
                self.eng.undo_count() > 0,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::redo_btn_rect(),
                "Redo",
                HitTarget::Redo,
                false,
                false,
                self.eng.redo_count() > 0,
            );

            // Live VU Peak + RMS dBFS meter
            self.draw_vu_meter(s, font, layout::vu_meter_rect());
        }

        fn draw_vu_meter(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>, r: Rect) {
            s.fill_rounded_rect(r, 5, BG_SCOPE);
            s.draw_rounded_outline(r, 5, BORDER_SUBTLE);

            let peak_db = amp_to_db_tenths(self.eng.live_peak as u32);
            let rms_db = amp_to_db_tenths(self.eng.live_rms as u32);

            let label = format_db_tenths(peak_db);
            let label_w = 54;
            let meter_x = r.left + 8;
            let meter_w = (r.width() - label_w - 14).max(40);
            let bar_top = r.top + 4;
            let bar_h = 7;

            // Map -54.0 dB..0.0 dB -> 0..meter_w
            let db_to_px = |db_t: i32| -> i32 {
                (((db_t + 540).clamp(0, 540) * meter_w) / 540).clamp(0, meter_w)
            };
            let peak_px = db_to_px(peak_db);
            let rms_px = db_to_px(rms_db);

            // Segmented studio meter blocks (4px block + 1px gap)
            let seg = 5;
            let mut x = 0;
            while x + 4 <= meter_w {
                let frac = (x * 100) / meter_w;
                let color = if frac >= 88 {
                    ROSE
                } else if frac >= 70 {
                    AMBER
                } else if frac >= 45 {
                    EMERALD
                } else {
                    CYAN_BRIGHT
                };
                let seg_r = Rect::from_xywh(meter_x + x, bar_top, 4, bar_h);
                if x < rms_px {
                    s.fill_rect(seg_r, color);
                } else if x < peak_px {
                    s.fill_rect(seg_r, color);
                    s.fill_rect_alpha(seg_r, BG_SCOPE, 110);
                } else {
                    s.fill_rect(seg_r, GRID_MAJOR);
                }
                x += seg;
            }

            // Crisp dB tick marks centered under scale points with safe margins
            let inner_clip = Rect::new(r.left + 2, r.top + 1, r.right - 2, r.bottom - 1);
            let ticks_y = bar_top + bar_h + 1;
            for (db_t, txt, offset) in [
                (-480, "-48", -8),
                (-240, "-24", -10),
                (-120, "-12", -12),
                (0, "0", -7),
            ] {
                let tick_x = meter_x + db_to_px(db_t);
                s.fill_rect(Rect::from_xywh(tick_x, ticks_y, 1, 2), TEXT_DIM);
                let tx = (tick_x + offset).clamp(meter_x, meter_x + meter_w - 7);
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    tx,
                    r.top + 13,
                    txt,
                    TEXT_DIM,
                    inner_clip,
                );
            }

            // Numeric peak dBFS readout on right
            let db_ink = if peak_db >= -10 {
                ROSE
            } else if peak_db >= -60 {
                AMBER
            } else {
                CYAN_GLOW
            };
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                meter_x + meter_w + 5,
                r.top + (r.height() - FONT_H) / 2,
                &label,
                db_ink,
                r,
            );
        }

        fn draw_edit_ribbon(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = layout::subbar_rect();
            s.fill_rect(bar, BG_SUBBAR);
            s.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), BORDER_SUBTLE);

            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                12,
                bar.top + (bar.height() - FONT_H) / 2,
                "EDIT",
                TEXT_DIM,
                bar,
            );

            let has_sel = self.eng.selection_range().is_some();
            for &(action, label, bx, bw) in &EDIT_BUTTONS {
                let r = layout::edit_btn_rect(bx, bw);
                let enabled = match action {
                    EditAction::Cut | EditAction::ClearSel => has_sel,
                    _ => self.eng.clip.frames() > 0,
                };
                let highlight = matches!(action, EditAction::Normalize) && self.eng.clip.frames() > 0;
                self.draw_pill_btn(
                    s,
                    font,
                    r,
                    label,
                    HitTarget::Edit(action),
                    false,
                    highlight,
                    enabled,
                );
            }
        }

        fn draw_sidebar(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let sb = layout::sidebar_rect();
            s.fill_rect(sb, BG_SIDEBAR);
            s.fill_rect(Rect::new(sb.right - 1, sb.top, sb.right, sb.bottom), BORDER_SUBTLE);

            // Sidebar Tabs
            for (tab, label, sem_id) in [
                (SidebarTab::Synth, "Synth", semantic::ID_TAB_SYNTH),
                (SidebarTab::FxInfo, "FX / Info", semantic::ID_TAB_FX_INFO),
                (SidebarTab::Files, "Files", semantic::ID_TAB_FILES),
            ] {
                let tr = layout::sidebar_tab_rect(tab);
                let active = self.eng.active_tab == tab;
                let hovered = self.hover == Some(HitTarget::Tab(tab));
                let focused = self.eng.focused_semantic_id == Some(sem_id);
                let bg = if active {
                    CYAN_DARK
                } else if hovered {
                    BTN_HOVER
                } else {
                    BG_CARD
                };
                s.fill_rounded_rect(tr, 5, bg);
                s.draw_rounded_outline(
                    tr,
                    5,
                    if focused {
                        CYAN_GLOW
                    } else if active {
                        CYAN_BRIGHT
                    } else {
                        BORDER_SUBTLE
                    },
                );
                if focused {
                    s.fill_rect(
                        Rect::from_xywh(tr.left + 8, tr.bottom - 3, tr.width() - 16, 2),
                        CYAN_GLOW,
                    );
                }
                let tw = fonts::text_width(fonts::Weight::Bold, 12, label);
                let tx = tr.left + ((tr.width() - tw) / 2).max(2);
                let ty = tr.top + (tr.height() - FONT_H) / 2;
                fonts::draw_text(
                    s,
                    font,
                    if active { fonts::Weight::Bold } else { fonts::Weight::Regular },
                    12,
                    tx,
                    ty,
                    label,
                    if active { CYAN_GLOW } else { TEXT_SUB },
                    tr,
                );
            }

            match self.eng.active_tab {
                SidebarTab::Synth => self.draw_synth_tab(s, font),
                SidebarTab::FxInfo => self.draw_fx_info_tab(s, font),
                SidebarTab::Files => self.draw_files_tab(s, font),
            }
        }

        fn draw_section_label(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>, y: i32, text: &str) {
            let clip = Rect::from_xywh(9, y, 211, 16);
            fonts::draw_text(s, font, fonts::Weight::Bold, 12, 10, y, text, TEXT_DIM, clip);
        }

        fn draw_synth_tab(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            self.draw_section_label(s, font, 155, "OSCILLATOR WAVEFORM");
            for shape in WaveShape::ALL {
                let r = layout::synth_wave_rect(shape);
                let active = self.eng.synth.shape == shape;
                self.draw_pill_btn(
                    s,
                    font,
                    r,
                    shape.label(),
                    HitTarget::SynthWave(shape),
                    false,
                    active,
                    true,
                );
            }

            self.draw_section_label(s, font, 232, "TONE PARAMETERS");

            // Frequency stepper
            let freq_focused = self.eng.focused_input == FocusedInput::SynthFreq;
            let note = freq_note_hint(self.eng.synth.freq_hz);
            let freq_txt = if freq_focused {
                format!("{}|", self.eng.param_edit_buf)
            } else if note.is_empty() {
                format!("{} Hz", self.eng.synth.freq_hz)
            } else {
                format!("{} Hz ({note})", self.eng.synth.freq_hz)
            };
            self.draw_stepper_row(
                s,
                font,
                250,
                "Freq",
                &freq_txt,
                layout::freq_minus_rect(),
                layout::freq_value_rect(),
                layout::freq_plus_rect(),
                HitTarget::FreqDown,
                HitTarget::FreqUp,
                freq_focused,
                self.hover == Some(HitTarget::FreqInput),
            );

            // Duration stepper
            let dur_focused = self.eng.focused_input == FocusedInput::SynthDur;
            let dur_txt = if dur_focused {
                format!("{}|", self.eng.param_edit_buf)
            } else {
                format_short_sec(self.eng.synth.duration_ms as u64)
            };
            self.draw_stepper_row(
                s,
                font,
                280,
                "Dur",
                &dur_txt,
                layout::dur_minus_rect(),
                layout::dur_value_rect(),
                layout::dur_plus_rect(),
                HitTarget::DurDown,
                HitTarget::DurUp,
                dur_focused,
                self.hover == Some(HitTarget::DurInput),
            );

            // Amplitude stepper
            let amp_focused = self.eng.focused_input == FocusedInput::SynthAmp;
            let amp_txt = if amp_focused {
                format!("{}|", self.eng.param_edit_buf)
            } else {
                format!("{}%", self.eng.synth.amplitude_pct)
            };
            self.draw_stepper_row(
                s,
                font,
                310,
                "Amp",
                &amp_txt,
                layout::amp_minus_rect(),
                layout::amp_value_rect(),
                layout::amp_plus_rect(),
                HitTarget::AmpDown,
                HitTarget::AmpUp,
                amp_focused,
                self.hover == Some(HitTarget::AmpInput),
            );

            // Sample rate selector
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Regular,
                12,
                10,
                345,
                "Rate",
                TEXT_SUB,
                Rect::from_xywh(9, 342, 50, 22),
            );
            for (i, label) in ["22k", "44.1k", "48k"].iter().enumerate() {
                self.draw_pill_btn(
                    s,
                    font,
                    layout::rate_option_rect(i),
                    label,
                    HitTarget::RateOption(i),
                    false,
                    self.eng.synth.rate_index == i,
                    true,
                );
            }

            // Generate / Mix Over buttons
            self.draw_pill_btn(
                s,
                font,
                layout::synth_generate_rect(),
                "Generate",
                HitTarget::SynthGenerate,
                true,
                false,
                true,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::synth_mix_rect(),
                "Mix Over",
                HitTarget::SynthMixOver,
                false,
                false,
                true,
            );

            // Starter Studio Presets
            self.draw_section_label(s, font, 407, "STUDIO PRESETS");
            for (i, &label) in PRESET_NAMES.iter().enumerate() {
                let r = layout::preset_btn_rect(i);
                let active = self.eng.active_preset == Some(i);
                let hovered = self.hover == Some(HitTarget::Preset(i));
                let bg = if active {
                    CYAN_DARK
                } else if hovered {
                    BTN_HOVER
                } else {
                    BG_CARD
                };
                s.fill_rounded_rect(r, 4, bg);
                s.draw_rounded_outline(r, 4, if active { CYAN_BRIGHT } else { BORDER_SUBTLE });
                if active {
                    s.fill_rect(Rect::from_xywh(r.left + 2, r.top + 4, 3, r.height() - 8), CYAN_BRIGHT);
                }
                let ty = r.top + (r.height() - FONT_H) / 2;
                let clip = Rect::new(r.left + 10, r.top, r.right - 6, r.bottom);
                fonts::draw_text(
                    s,
                    font,
                    if active { fonts::Weight::Bold } else { fonts::Weight::Regular },
                    12,
                    r.left + 10,
                    ty,
                    label,
                    if active { CYAN_GLOW } else { TEXT_MAIN },
                    clip,
                );
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn draw_stepper_row(
            &self,
            s: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            y: i32,
            label: &str,
            value: &str,
            r_minus: Rect,
            r_val: Rect,
            r_plus: Rect,
            t_minus: HitTarget,
            t_plus: HitTarget,
            focused: bool,
            hovered: bool,
        ) {
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Regular,
                12,
                10,
                y + 4,
                label,
                TEXT_SUB,
                Rect::from_xywh(9, y, 52, 24),
            );
            self.draw_pill_btn(s, font, r_minus, "-", t_minus, false, false, true);
            s.fill_rounded_rect(r_val, 4, if focused { CYAN_DARK } else { BG_INPUT });
            s.draw_rounded_outline(
                r_val,
                4,
                if focused {
                    CYAN_BRIGHT
                } else if hovered {
                    BORDER_BRIGHT
                } else {
                    BORDER_SUBTLE
                },
            );
            let vw = fonts::text_width(fonts::Weight::Bold, 12, value);
            let vx = r_val.left + ((r_val.width() - vw) / 2).max(4);
            let vy = r_val.top + (r_val.height() - FONT_H) / 2;
            let val_clip = Rect::new(r_val.left + 3, r_val.top + 1, r_val.right - 3, r_val.bottom - 1);
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                vx,
                vy,
                value,
                if focused { CYAN_GLOW } else { TEXT_MAIN },
                val_clip,
            );
            self.draw_pill_btn(s, font, r_plus, "+", t_plus, false, false, true);
        }

        fn draw_fx_info_tab(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let card = layout::telemetry_card_rect();
            s.fill_rounded_rect(card, 6, BG_CARD);
            s.draw_rounded_outline(card, 6, BORDER_SUBTLE);

            let m = &self.eng.metrics;
            let ch_txt = if self.eng.clip.channels == 2 {
                "Stereo (2 ch)"
            } else {
                "Mono (1 ch)"
            };
            let rows: [(&str, String, Color); 7] = [
                ("Rate", format!("{} Hz · S16", self.eng.clip.sample_rate), TEXT_MAIN),
                ("Layout", String::from(ch_txt), CYAN_GLOW),
                ("Frames", format!("{}", self.eng.clip.frames()), TEXT_MAIN),
                (
                    "Peak",
                    format_db_tenths(m.peak_db_tenths),
                    if m.peak_db_tenths >= -10 { ROSE } else { EMERALD },
                ),
                ("RMS", format_db_tenths(m.rms_db_tenths), CYAN_BRIGHT),
                (
                    "Crest",
                    format!("{}.{} dB", m.crest_db_tenths / 10, m.crest_db_tenths.abs() % 10),
                    AMBER,
                ),
                (
                    "DC Bias",
                    format!(
                        "{}{}.{}%",
                        if m.dc_offset_permille >= 0 { "+" } else { "-" },
                        m.dc_offset_permille.abs() / 10,
                        m.dc_offset_permille.abs() % 10
                    ),
                    TEXT_SUB,
                ),
            ];
            for (i, (k, v, col)) in rows.iter().enumerate() {
                let ry = card.top + 8 + (i as i32) * 21;
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    card.left + 10,
                    ry,
                    k,
                    TEXT_DIM,
                    card,
                );
                let vw = fonts::text_width(fonts::Weight::Bold, 12, v);
                let vx = (card.right - 10 - vw).max(card.left + 68);
                fonts::draw_text(s, font, fonts::Weight::Bold, 12, vx, ry, v, *col, card);
            }

            self.draw_section_label(s, font, 326, "DSP PROCESSORS");
            for (i, &fx) in DspEffect::ALL.iter().enumerate() {
                self.draw_pill_btn(
                    s,
                    font,
                    layout::dsp_btn_rect(i),
                    fx.label(),
                    HitTarget::Dsp(fx),
                    false,
                    false,
                    self.eng.clip.frames() > 0,
                );
            }

            self.draw_pill_btn(
                s,
                font,
                layout::quick_export_rect(),
                "Export WAV to AppData",
                HitTarget::QuickExport,
                true,
                false,
                self.eng.clip.frames() > 0,
            );
        }

        fn draw_files_tab(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            self.draw_pill_btn(
                s,
                font,
                layout::browse_home_rect(),
                "/home",
                HitTarget::Browse(BrowseDir::Home),
                false,
                self.eng.browse_dir == BrowseDir::Home,
                true,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::browse_appdata_rect(),
                "AppData",
                HitTarget::Browse(BrowseDir::AppData),
                false,
                self.eng.browse_dir == BrowseDir::AppData,
                true,
            );
            self.draw_pill_btn(
                s,
                font,
                layout::files_refresh_rect(),
                "Scan",
                HitTarget::FilesRefresh,
                false,
                false,
                true,
            );

            // WAV file list box
            let lb = layout::file_list_box_rect();
            s.fill_rounded_rect(lb, 5, BG_SCOPE);
            s.draw_rounded_outline(lb, 5, BORDER_SUBTLE);

            if self.eng.file_entries.is_empty() {
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    lb.left + 12,
                    lb.top + 28,
                    "No .wav files found here.",
                    TEXT_DIM,
                    lb,
                );
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    lb.left + 12,
                    lb.top + 48,
                    "Click Save WAV below to",
                    TEXT_SUB,
                    lb,
                );
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    lb.left + 12,
                    lb.top + 66,
                    "export your current clip!",
                    TEXT_SUB,
                    lb,
                );
            } else {
                let start = self.eng.file_scroll;
                for vis in 0..FILE_VISIBLE_ROWS {
                    let idx = start + vis;
                    let Some(entry) = self.eng.file_entries.get(idx) else {
                        break;
                    };
                    let rr = layout::file_row_rect(vis);
                    let selected = self.eng.selected_file == Some(idx);
                    let hovered = self.hover == Some(HitTarget::FileRow(vis));
                    if selected {
                        s.fill_rounded_rect(rr, 3, CYAN_DARK);
                        s.draw_rounded_outline(rr, 3, CYAN_BRIGHT);
                    } else if hovered {
                        s.fill_rounded_rect(rr, 3, BTN_BG);
                    }
                    let sz = format_file_size(entry.size);
                    let sz_w = fonts::text_width(fonts::Weight::Regular, 12, &sz);
                    let ty = rr.top + (rr.height() - FONT_H) / 2;
                    let name_clip = Rect::new(rr.left + 5, rr.top, rr.right - sz_w - 8, rr.bottom);
                    fonts::draw_text(
                        s,
                        font,
                        if selected { fonts::Weight::Bold } else { fonts::Weight::Regular },
                        12,
                        rr.left + 6,
                        ty,
                        &entry.name,
                        if selected { CYAN_GLOW } else { TEXT_MAIN },
                        name_clip,
                    );
                    fonts::draw_text(
                        s,
                        font,
                        fonts::Weight::Regular,
                        12,
                        rr.right - sz_w - 4,
                        ty,
                        &sz,
                        TEXT_DIM,
                        rr,
                    );
                }
            }

            // Tiny scroll arrows
            self.draw_pill_btn(
                s,
                font,
                layout::file_scroll_up_rect(),
                "^",
                HitTarget::FileScrollUp,
                false,
                false,
                self.eng.file_scroll > 0,
            );
            let can_down = self.eng.file_scroll + FILE_VISIBLE_ROWS < self.eng.file_entries.len();
            self.draw_pill_btn(
                s,
                font,
                layout::file_scroll_down_rect(),
                "v",
                HitTarget::FileScrollDown,
                false,
                false,
                can_down,
            );

            self.draw_pill_btn(
                s,
                font,
                layout::file_load_rect(),
                "Load WAV",
                HitTarget::FileLoad,
                false,
                false,
                self.eng.selected_file.is_some(),
            );
            self.draw_pill_btn(
                s,
                font,
                layout::file_delete_rect(),
                "Delete",
                HitTarget::FileDelete,
                false,
                false,
                self.eng.selected_file.is_some() && self.eng.browse_dir == BrowseDir::AppData,
            );

            self.draw_section_label(s, font, 426, "EXPORT PCM 16-BIT WAV");
            let ir = layout::filename_input_rect();
            let fn_focused =
                self.eng.export_focused || self.eng.focused_input == FocusedInput::Filename;
            s.fill_rounded_rect(ir, 5, if fn_focused { CYAN_DARK } else { BG_INPUT });
            s.draw_rounded_outline(
                ir,
                5,
                if fn_focused {
                    CYAN_BRIGHT
                } else if self.hover == Some(HitTarget::FilenameInput) {
                    BORDER_BRIGHT
                } else {
                    BORDER_SUBTLE
                },
            );
            let inner = Rect::new(ir.left + 8, ir.top + 2, ir.right - 8, ir.bottom - 2);
            let ty = ir.top + (ir.height() - FONT_H) / 2;
            let disp = if fn_focused {
                format!("{}|", self.eng.export_name)
            } else {
                self.eng.export_name.clone()
            };
            let tw = fonts::text_width(fonts::Weight::Regular, 12, &disp);
            let tx = if tw > inner.width() {
                inner.right - tw
            } else {
                inner.left
            };
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Regular,
                12,
                tx,
                ty,
                &disp,
                if fn_focused { CYAN_GLOW } else { TEXT_MAIN },
                inner,
            );

            self.draw_pill_btn(
                s,
                font,
                layout::save_wav_rect(),
                "Save PCM WAV",
                HitTarget::SaveWav,
                true,
                false,
                self.eng.clip.frames() > 0,
            );
        }

        fn draw_main_stage(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let stage = layout::main_stage_rect();
            s.fill_rect(stage, BG_BASE);

            self.draw_track_header(s, font);
            self.draw_ruler(s, font);
            self.draw_waveform_viewport(s, font);
            self.draw_minimap(s);
            self.draw_spectrum_card(s, font);
            self.draw_stats_card(s, font);
        }

        fn draw_track_header(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let hdr = layout::track_header_rect();
            s.fill_rounded_rect(hdr, 5, BG_CARD);
            s.draw_rounded_outline(hdr, 5, BORDER_SUBTLE);

            // Channel badge
            let ch_badge = Rect::from_xywh(hdr.left + 6, hdr.top + 5, 52, 18);
            s.fill_rounded_rect(ch_badge, 4, CYAN_DARK);
            s.draw_rounded_outline(ch_badge, 4, CYAN_PRIMARY);
            let ch_str = if self.eng.clip.channels == 2 {
                "STEREO"
            } else {
                "MONO"
            };
            let cw = fonts::text_width(fonts::Weight::Bold, 12, ch_str);
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                ch_badge.left + (ch_badge.width() - cw) / 2,
                ch_badge.top + 1,
                ch_str,
                CYAN_BRIGHT,
                ch_badge,
            );

            // Track filename & format meta
            let info_clip = Rect::new(ch_badge.right + 8, hdr.top, layout::channel_view_btn_rect().left - 8, hdr.bottom);
            let meta = format!(
                "{}  ·  {} Hz · 16-bit · {}",
                self.eng.clip_name,
                self.eng.clip.sample_rate,
                format_short_sec(self.eng.clip.duration_ms())
            );
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                ch_badge.right + 10,
                hdr.top + 6,
                &meta,
                TEXT_MAIN,
                info_clip,
            );

            // Split L/R vs Merged toggle button
            let view_lbl = if self.eng.split_stereo && self.eng.clip.channels == 2 {
                "Split L/R"
            } else {
                "Merged"
            };
            self.draw_pill_btn(
                s,
                font,
                layout::channel_view_btn_rect(),
                view_lbl,
                HitTarget::ToggleChannelView,
                false,
                self.eng.split_stereo && self.eng.clip.channels == 2,
                self.eng.clip.channels == 2,
            );
        }

        fn draw_ruler(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let gutter_hdr = Rect::from_xywh(238, 156, 34, 20);
            s.fill_rect(gutter_hdr, BG_CARD);
            s.draw_rect_outline(gutter_hdr, BORDER_SUBTLE, 1);
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                gutter_hdr.left + 6,
                gutter_hdr.top + 2,
                "dB",
                TEXT_DIM,
                gutter_hdr,
            );

            let rr = layout::ruler_rect();
            s.fill_rect(rr, BG_CARD);
            s.draw_rect_outline(rr, BORDER_SUBTLE, 1);

            let vlen = self.eng.view_len();
            if vlen == 0 {
                return;
            }
            let sr = self.eng.clip.sample_rate.max(1);
            let ticks = 8usize;
            for i in 0..=ticks {
                let px = rr.left + ((i as i32) * rr.width()) / (ticks as i32);
                s.fill_rect(Rect::from_xywh(px, rr.bottom - 5, 1, 5), BORDER_BRIGHT);
                if i < ticks {
                    let mid_px = px + rr.width() / (ticks as i32 * 2);
                    s.fill_rect(Rect::from_xywh(mid_px, rr.bottom - 3, 1, 3), BORDER_SUBTLE);
                    let f = self.eng.view_start + (i * vlen) / ticks;
                    let ms = (f as u64 * 1000) / sr as u64;
                    let lbl = format_short_sec(ms);
                    fonts::draw_text(
                        s,
                        font,
                        fonts::Weight::Regular,
                        12,
                        px + 3,
                        rr.top + 2,
                        &lbl,
                        TEXT_DIM,
                        rr,
                    );
                }
            }

            // Triangular amber playhead indicator cap on ruler
            if let Some(hx) = self.eng.frame_to_x(self.eng.playhead, rr.left, rr.width()) {
                for row in 0..6 {
                    let half = (5 - row).max(0);
                    s.fill_rect(
                        Rect::from_xywh(hx - half, rr.bottom - 7 + row, half * 2 + 1, 1).intersect(rr),
                        AMBER,
                    );
                }
            }
        }

        fn draw_waveform_viewport(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let gutter = layout::scale_gutter_rect();
            let wr = layout::waveform_rect();

            s.fill_rect(gutter, BG_SIDEBAR);
            s.draw_rect_outline(gutter, BORDER_SUBTLE, 1);

            s.fill_rect(wr, BG_SCOPE);
            let wave_border = if self.eng.focused_semantic_id == Some(semantic::ID_WAVEFORM) {
                CYAN_BRIGHT
            } else {
                BORDER_SUBTLE
            };
            s.draw_rect_outline(wr, wave_border, 1);

            let split = self.eng.split_stereo && self.eng.clip.channels == 2;
            let lanes: [(Rect, usize, &str, Color); 2] = if split {
                let half_h = (wr.height() - 4) / 2;
                let top_lane = Rect::from_xywh(wr.left + 1, wr.top + 1, wr.width() - 2, half_h);
                let bot_lane = Rect::from_xywh(
                    wr.left + 1,
                    wr.top + 1 + half_h + 2,
                    wr.width() - 2,
                    wr.height() - 2 - half_h - 2,
                );
                [
                    (top_lane, 0, "L", WAVE_L),
                    (bot_lane, 1, "R", WAVE_R),
                ]
            } else {
                let full = Rect::new(wr.left + 1, wr.top + 1, wr.right - 1, wr.bottom - 1);
                [(full, 0, if self.eng.clip.channels == 2 { "L+R" } else { "M" }, WAVE_L), (Rect::EMPTY, 0, "", WAVE_L)]
            };

            let lane_count = if split { 2 } else { 1 };
            let vlen = self.eng.view_len();

            // Compute selection X span inside waveform rect
            let sel_x = self.eng.selection_range().and_then(|(lo, hi)| {
                let v0 = self.eng.view_start;
                let v1 = v0 + vlen;
                if hi <= v0 || lo >= v1 || vlen == 0 {
                    return None;
                }
                let clo = lo.max(v0);
                let chi = hi.min(v1);
                let x0 = wr.left + (((clo - v0) as u64 * wr.width() as u64) / vlen as u64) as i32;
                let x1 = wr.left + (((chi - v0) as u64 * wr.width() as u64) / vlen as u64) as i32;
                Some((x0.clamp(wr.left + 1, wr.right - 1), x1.clamp(wr.left + 1, wr.right - 1)))
            });

            // Paint each lane (grid + selection fill + peak/RMS waveform)
            for lane_idx in 0..lane_count {
                let (lr, ch, ch_tag, wave_col) = lanes[lane_idx];
                if lr.is_empty() {
                    continue;
                }
                let mid_y = (lr.top + lr.bottom) / 2;
                let half_amp = ((lr.height() / 2) - 4).max(8);

                // Gutter channel tag & amplitude markers
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Bold,
                    12,
                    gutter.left + 5,
                    lr.top + 4,
                    ch_tag,
                    wave_col,
                    gutter,
                );
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    gutter.left + 4,
                    mid_y - 7,
                    "0.0",
                    TEXT_DIM,
                    gutter,
                );
                if !split {
                    fonts::draw_text(
                        s,
                        font,
                        fonts::Weight::Regular,
                        12,
                        gutter.left + 4,
                        lr.top + 22,
                        "+1",
                        TEXT_DIM,
                        gutter,
                    );
                    fonts::draw_text(
                        s,
                        font,
                        fonts::Weight::Regular,
                        12,
                        gutter.left + 4,
                        lr.bottom - 18,
                        "-1",
                        TEXT_DIM,
                        gutter,
                    );
                }

                // Horizontal gridlines (±0.5 and 0.0)
                let q_up = mid_y - half_amp / 2;
                let q_dn = mid_y + half_amp / 2;
                s.fill_rect(Rect::from_xywh(lr.left, q_up, lr.width(), 1), GRID_MAJOR);
                s.fill_rect(Rect::from_xywh(lr.left, q_dn, lr.width(), 1), GRID_MAJOR);
                s.fill_rect(Rect::from_xywh(lr.left, mid_y, lr.width(), 1), GRID_ZERO);

                // Vertical gridlines matching ruler ticks
                for i in 1..8 {
                    let gx = wr.left + (i * wr.width()) / 8;
                    s.fill_rect(Rect::from_xywh(gx, lr.top, 1, lr.height()), GRID_MAJOR);
                }

                // Translucent selection band behind waveform
                if let Some((sx0, sx1)) = sel_x {
                    if sx1 > sx0 {
                        s.fill_rect_alpha(
                            Rect::new(sx0, lr.top, sx1, lr.bottom),
                            SEL_OVERLAY,
                            46,
                        );
                    }
                }

                // Dual-layer Peak + RMS waveform columns
                let cols = compute_waveform_columns(
                    &self.eng.clip,
                    ch,
                    self.eng.view_start,
                    vlen,
                    lr.width() as usize,
                );
                for (i, col) in cols.iter().enumerate() {
                    let px = lr.left + i as i32;
                    let in_sel = sel_x.is_some_and(|(a, b)| px >= a && px < b);
                    let y_top = mid_y - ((col.max_val as i32 * half_amp) / 32_768);
                    let y_bot = mid_y - ((col.min_val as i32 * half_amp) / 32_768);
                    let top_c = y_top.min(y_bot).clamp(lr.top, lr.bottom - 1);
                    let bot_c = y_top.max(y_bot).clamp(lr.top, lr.bottom - 1);
                    let h = (bot_c - top_c).max(1);
                    let peak_c = if in_sel { WAVE_SEL_L } else { wave_col };
                    s.fill_rect(Rect::from_xywh(px, top_c, 1, h), peak_c);

                    let rms_h = ((col.rms_val as i32 * half_amp) / 32_768).clamp(0, half_amp);
                    if rms_h > 0 {
                        let ry0 = (mid_y - rms_h).clamp(top_c, bot_c);
                        let ry1 = (mid_y + rms_h).clamp(top_c, bot_c);
                        let rh = (ry1 - ry0).max(1);
                        s.fill_rect(
                            Rect::from_xywh(px, ry0, 1, rh),
                            if in_sel { WAVE_SEL_RMS } else { WAVE_RMS },
                        );
                    }
                }
            }

            // Divider between L and R stereo lanes
            if split {
                let div_y = wr.top + 1 + (wr.height() - 4) / 2;
                s.fill_rect(Rect::from_xywh(wr.left + 1, div_y, wr.width() - 2, 2), BORDER_SUBTLE);
            }

            // Selection boundary lines & corner handles
            if let Some((sx0, sx1)) = sel_x {
                s.fill_rect(Rect::from_xywh(sx0, wr.top + 1, 1, wr.height() - 2), CYAN_GLOW);
                s.fill_rect(Rect::from_xywh(sx1, wr.top + 1, 1, wr.height() - 2), CYAN_GLOW);
                s.fill_rect(Rect::from_xywh(sx0, wr.top + 1, 6, 4).intersect(wr), CYAN_GLOW);
                s.fill_rect(Rect::from_xywh((sx1 - 5).max(wr.left), wr.top + 1, 6, 4).intersect(wr), CYAN_GLOW);
            }

            // Playhead vertical cursor
            if let Some(hx) = self.eng.frame_to_x(self.eng.playhead, wr.left, wr.width()) {
                s.fill_rect_alpha(Rect::from_xywh(hx - 1, wr.top + 1, 4, wr.height() - 2).intersect(wr), AMBER, 55);
                s.fill_rect(Rect::from_xywh(hx, wr.top + 1, 2, wr.height() - 2).intersect(wr), AMBER);
            }
        }

        fn draw_minimap(&self, s: &mut SurfaceMut<'_>) {
            let mr = layout::minimap_rect();
            s.fill_rounded_rect(mr, 4, BG_SCOPE);
            s.draw_rounded_outline(mr, 4, BORDER_SUBTLE);

            let total = self.eng.clip.frames();
            if total == 0 {
                return;
            }
            let inner = Rect::new(mr.left + 2, mr.top + 2, mr.right - 2, mr.bottom - 2);
            let cols = compute_waveform_columns(&self.eng.clip, 0, 0, total, inner.width() as usize);
            let mid = (inner.top + inner.bottom) / 2;
            let half = (inner.height() / 2 - 1).max(3);
            for (i, c) in cols.iter().enumerate() {
                let mag = (c.max_val as i32).abs().max((c.min_val as i32).abs());
                let h = ((mag * half) / 32_768).max(1);
                s.fill_rect(
                    Rect::from_xywh(inner.left + i as i32, mid - h, 1, h * 2),
                    CYAN_PRIMARY,
                );
            }

            // Visible viewport thumb box
            let vlen = self.eng.view_len();
            let x0 = inner.left + ((self.eng.view_start as u64 * inner.width() as u64) / total as u64) as i32;
            let vw = (((vlen as u64 * inner.width() as u64) / total as u64) as i32).max(10);
            let thumb = Rect::from_xywh(x0, mr.top + 1, vw, mr.height() - 2).intersect(mr);
            s.fill_rect_alpha(thumb, CYAN_BRIGHT, 38);
            s.draw_rect_outline(thumb, CYAN_BRIGHT, 1);

            // Playhead pip on minimap
            let px = inner.left + ((self.eng.playhead as u64 * inner.width() as u64) / total as u64) as i32;
            s.fill_rect(Rect::from_xywh(px, mr.top + 2, 2, mr.height() - 4).intersect(mr), AMBER);
        }

        fn draw_spectrum_card(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let card = layout::spectrum_card_rect();
            s.fill_rounded_rect(card, 6, BG_CARD);
            s.draw_rounded_outline(card, 6, BORDER_SUBTLE);

            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                card.left + 10,
                card.top + 5,
                "SPECTRUM ANALYZER (24-BAND GOERTZEL)",
                TEXT_SUB,
                card,
            );

            let plot = Rect::new(card.left + 10, card.top + 23, card.right - 10, card.bottom - 18);
            s.fill_rounded_rect(plot, 4, BG_SCOPE);
            s.draw_rounded_outline(plot, 4, BORDER_SUBTLE);

            let bw_total = plot.width() - 8;
            let pitch = bw_total / (SPECTRUM_BANDS as i32);
            let bar_w = (pitch - 3).max(4);
            let max_h = plot.height() - 6;

            for (i, &pct) in self.eng.spectrum.iter().enumerate() {
                let bx = plot.left + 4 + (i as i32) * pitch;
                let bh = ((pct as i32 * max_h) / 100).clamp(0, max_h);
                if bh > 0 {
                    let top_y = plot.bottom - 3 - bh;
                    // Draw segmented LED-style bars
                    let mut y = plot.bottom - 5;
                    while y >= top_y {
                        let rel = ((plot.bottom - 3 - y) * 100) / max_h.max(1);
                        let col = if rel >= 82 {
                            ROSE
                        } else if rel >= 60 {
                            AMBER
                        } else if rel >= 35 {
                            EMERALD
                        } else {
                            CYAN_BRIGHT
                        };
                        s.fill_rect(Rect::from_xywh(bx, y, bar_w, 2), col);
                        y -= 3;
                    }
                    // Bright peak cap
                    s.fill_rect(Rect::from_xywh(bx, top_y, bar_w, 2), CYAN_GLOW);
                } else {
                    s.fill_rect(Rect::from_xywh(bx, plot.bottom - 4, bar_w, 1), GRID_MAJOR);
                }
            }

            // Frequency axis labels
            for (band_idx, lbl) in [(0, "60"), (5, "220"), (8, "440"), (12, "1.1k"), (17, "3.5k"), (22, "9.6k")] {
                let lx = plot.left + 4 + (band_idx as i32) * pitch;
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    lx,
                    plot.bottom + 1,
                    lbl,
                    TEXT_DIM,
                    card,
                );
            }
        }

        fn draw_stats_card(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let card = layout::stats_card_rect();
            s.fill_rounded_rect(card, 6, BG_CARD);
            s.draw_rounded_outline(card, 6, BORDER_SUBTLE);

            fonts::draw_text(
                s,
                font,
                fonts::Weight::Bold,
                12,
                card.left + 10,
                card.top + 5,
                "SELECTION & METRICS",
                TEXT_SUB,
                card,
            );

            let m = &self.eng.metrics;
            let sel_txt = if let Some((lo, hi)) = self.eng.selection_range() {
                format!(
                    "{}-{} ({})",
                    format_short_sec(self.eng.clip.frame_to_ms(lo)),
                    format_short_sec(self.eng.clip.frame_to_ms(hi)),
                    format_short_sec(self.eng.clip.frame_to_ms(hi - lo))
                )
            } else {
                String::from("Full Clip")
            };

            let rows: [(&str, String, Color); 4] = [
                (
                    "Peak",
                    format!(
                        "{} ({} clip)",
                        format_db_tenths(m.peak_db_tenths),
                        m.clipped_samples
                    ),
                    if m.clipped_samples > 0 { ROSE } else { EMERALD },
                ),
                (
                    "RMS",
                    format!(
                        "{} · +{}.{}dB",
                        format_db_tenths(m.rms_db_tenths),
                        m.crest_db_tenths / 10,
                        m.crest_db_tenths.abs() % 10
                    ),
                    CYAN_BRIGHT,
                ),
                ("Range", sel_txt, AMBER),
                (
                    "History",
                    format!(
                        "U:{} R:{} · {}x",
                        self.eng.undo_count(),
                        self.eng.redo_count(),
                        self.eng.zoom_factor()
                    ),
                    TEXT_MAIN,
                ),
            ];

            for (i, (k, v, col)) in rows.iter().enumerate() {
                let ry = card.top + 24 + (i as i32) * 16;
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Regular,
                    12,
                    card.left + 10,
                    ry,
                    k,
                    TEXT_DIM,
                    card,
                );
                let val_clip = Rect::new(card.left + 58, ry, card.right - 8, ry + 16);
                fonts::draw_text(
                    s,
                    font,
                    fonts::Weight::Bold,
                    12,
                    card.left + 60,
                    ry,
                    v,
                    *col,
                    val_clip,
                );
            }
        }

        fn draw_status_bar(&self, s: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let st = layout::status_rect();
            s.fill_rect(st, BG_STATUS);
            s.fill_rect(Rect::new(st.left, st.top, st.right, st.top + 1), BORDER_SUBTLE);

            let dot_col = if self.eng.playing {
                AMBER
            } else if self.eng.status_ok {
                EMERALD
            } else {
                ROSE
            };
            s.fill_circle(st.left + 13, st.top + st.height() / 2, 4, dot_col, st);

            let hints = "Space Play · +/- Zoom · N Norm · T Trim · Ctrl+Z Undo · Ctrl+S Save";
            let hw = fonts::text_width(fonts::Weight::Regular, 12, hints);
            let hint_x = st.right - hw - 10;
            let ty = st.top + (st.height() - FONT_H) / 2;

            let msg_clip = Rect::new(st.left + 24, st.top, (hint_x - 12).max(st.left + 120), st.bottom);
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Regular,
                12,
                st.left + 24,
                ty,
                &self.eng.status_msg,
                TEXT_MAIN,
                msg_clip,
            );
            fonts::draw_text(
                s,
                font,
                fonts::Weight::Regular,
                12,
                hint_x,
                ty,
                hints,
                TEXT_DIM,
                st,
            );
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W as usize * WIN_H as usize * 4) + 16_384)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "SoundLab")
        else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = SoundLabApp::new();
        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win);
        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = app.tick_playback();

            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        app.close_audio();
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        app.persist_session();
                        app.log_exit(&mut client, win.wid, "close_request");
                        app.close_audio();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app.eng);
                        let mut pending_eff = SemanticEffect::None;
                        let mut outer_log = core::mem::replace(
                            &mut app.eng.sem_log,
                            SemanticLogger::new("soundlab"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut outer_log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) = semantic::handle_semantic_act_with_effects(
                                    &mut app.eng,
                                    nid,
                                    action,
                                );
                                if outcome == SemanticOutcome::Ok {
                                    pending_eff = eff;
                                }
                                outcome
                            },
                        );
                        semantic::merge_semantic_log(&mut outer_log, &app.eng.sem_log);
                        app.eng.sem_log = outer_log;
                        if mutated {
                            app.apply_semantic_effect(pending_eff);
                            redraw = true;
                        }
                        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.persist_session();
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            app.close_audio();
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if app.handle_key(k.vk, k.modifiers) {
                            app.eng.sem_log.log_human(
                                now_ms(),
                                NID_APP_CTL,
                                "key.act",
                                "Keyboard",
                                &app.eng.status_msg.clone(),
                            );
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => {
                        let visible_files = app
                            .eng
                            .file_entries
                            .len()
                            .saturating_sub(app.eng.file_scroll);
                        match p.kind {
                            POINTER_KIND_DOWN if (p.buttons & (MK_LBUTTON | MK_RBUTTON)) != 0 => {
                                if (p.buttons & MK_LBUTTON) != 0
                                    && win.close_btn_rect().contains_point(p.x, p.y)
                                {
                                    app.persist_session();
                                    app.log_exit(&mut client, win.wid, "close_button");
                                    app.close_audio();
                                    let _ = client.destroy_window(win.wid);
                                    return 0;
                                }
                                if (p.buttons & MK_LBUTTON) != 0 && win.is_in_titlebar(p.x, p.y) {
                                    app.drag = Some(DragMode::Window { ox: p.x, oy: p.y });
                                    continue;
                                }
                                let hit = layout::hit_test(p.x, p.y, app.eng.active_tab, visible_files);
                                app.hover = hit;
                                if let Some(target) = hit {
                                    if app.handle_hit(target, p.x, p.buttons) {
                                        app.eng.sem_log.log_human(
                                            now_ms(),
                                            NID_APP_CTL,
                                            "ui.click",
                                            "SoundLab",
                                            &app.eng.status_msg.clone(),
                                        );
                                        redraw = true;
                                    }
                                } else {
                                    app.eng.clear_input_focus();
                                    redraw = true;
                                }
                            }
                            POINTER_KIND_MOVE => match app.drag {
                                Some(DragMode::Window { ox, oy }) => {
                                    let nx = p.screen_x - ox;
                                    let ny = (p.screen_y - oy).max(0);
                                    if (nx, ny) != (win.x, win.y) {
                                        let _ = client.move_window(&mut win, nx, ny);
                                    }
                                }
                                Some(DragMode::WaveSelect {
                                    start_x,
                                    anchor_frame,
                                    moved,
                                }) => {
                                    let wr = layout::waveform_rect();
                                    let cur_f = app.eng.x_to_frame(p.x, wr.left, wr.width());
                                    let did_move = moved || (p.x - start_x).abs() >= 3;
                                    if did_move {
                                        app.eng.set_selection(anchor_frame, cur_f);
                                        app.eng.playhead = anchor_frame.min(cur_f);
                                        app.eng.status_msg = app.selection_status_text();
                                        app.eng.status_ok = true;
                                    }
                                    app.drag = Some(DragMode::WaveSelect {
                                        start_x,
                                        anchor_frame,
                                        moved: did_move,
                                    });
                                    redraw = true;
                                }
                                Some(DragMode::RulerScrub) => {
                                    let rr = layout::ruler_rect();
                                    let f = app.eng.x_to_frame(p.x, rr.left, rr.width());
                                    app.eng.seek(f);
                                    redraw = true;
                                }
                                Some(DragMode::MinimapScrub) => {
                                    let mr = layout::minimap_rect();
                                    app.eng.scrub_minimap(p.x, mr.left, mr.width());
                                    redraw = true;
                                }
                                None => {
                                    let new_hover = layout::hit_test(
                                        p.x,
                                        p.y,
                                        app.eng.active_tab,
                                        visible_files,
                                    );
                                    if app.hover != new_hover {
                                        app.hover = new_hover;
                                        let _ = client.set_cursor(app.cursor_for_hover());
                                        redraw = true;
                                    }
                                }
                            },
                            POINTER_KIND_UP => {
                                let ts = now_ms();
                                match app.drag {
                                    Some(DragMode::WaveSelect {
                                        moved: false,
                                        anchor_frame,
                                        ..
                                    }) => {
                                        app.eng.sel_anchor = None;
                                        app.eng.sel_end = None;
                                        app.eng.seek(anchor_frame);
                                        app.eng.status_msg = app.selection_status_text();
                                        app.eng.status_ok = true;
                                        app.eng.sem_log.log_human(
                                            ts,
                                            semantic::ID_WAVEFORM,
                                            "wave.seek",
                                            "Waveform Viewport",
                                            &app.eng.status_msg.clone(),
                                        );
                                        redraw = true;
                                    }
                                    Some(DragMode::WaveSelect { moved: true, .. }) => {
                                        app.eng.sem_log.log_human(
                                            ts,
                                            semantic::ID_WAVEFORM,
                                            "wave.select",
                                            "Waveform Viewport",
                                            &app.eng.status_msg.clone(),
                                        );
                                    }
                                    Some(DragMode::RulerScrub) => {
                                        app.eng.sem_log.log_human(
                                            ts,
                                            semantic::ID_WAVEFORM,
                                            "ruler.scrub",
                                            "Playhead",
                                            &format_timecode(
                                                app.eng.clip.frame_to_ms(app.eng.playhead),
                                            ),
                                        );
                                    }
                                    Some(DragMode::MinimapScrub) => {
                                        app.eng.sem_log.log_human(
                                            ts,
                                            semantic::ID_MINIMAP,
                                            "minimap.scrub",
                                            "Overview Minimap",
                                            &format!("start={}", app.eng.view_start),
                                        );
                                    }
                                    _ => {}
                                }
                                app.drag = None;
                            }
                            POINTER_KIND_WHEEL => {
                                let ts = now_ms();
                                let wr = layout::waveform_rect();
                                if wr.contains_point(p.x, p.y) {
                                    let anchor = app.eng.x_to_frame(p.x, wr.left, wr.width());
                                    if p.wheel > 0 {
                                        app.eng.zoom_in(Some(anchor));
                                    } else if p.wheel < 0 {
                                        app.eng.zoom_out(Some(anchor));
                                    }
                                    app.eng.sem_log.log_human(
                                        ts,
                                        semantic::ID_WAVEFORM,
                                        "wheel.zoom",
                                        "Waveform Viewport",
                                        &format!("{}x", app.eng.zoom_factor()),
                                    );
                                    redraw = true;
                                } else if app.eng.active_tab == SidebarTab::Files
                                    && layout::file_list_box_rect().contains_point(p.x, p.y)
                                {
                                    let max_scroll = app
                                        .eng
                                        .file_entries
                                        .len()
                                        .saturating_sub(FILE_VISIBLE_ROWS);
                                    if p.wheel > 0 {
                                        app.eng.file_scroll = app.eng.file_scroll.saturating_sub(1);
                                    } else if p.wheel < 0 {
                                        app.eng.file_scroll =
                                            (app.eng.file_scroll + 1).min(max_scroll);
                                    }
                                    app.eng.sem_log.log_human(
                                        ts,
                                        semantic::ID_FILE_LIST,
                                        "wheel.scroll",
                                        "WAV File List",
                                        &format!("offset={}", app.eng.file_scroll),
                                    );
                                    redraw = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
                app.publish_semantic(&mut client, &win);
            } else if (win.x, win.y) != app.last_win_pos {
                app.publish_semantic(&mut client, &win);
            }
            let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                app.close_audio();
                return 0;
            }
            let wait_res = if app.eng.playing {
                client.wait_next(&[], 33_000_000).map(|_| ())
            } else {
                client.wait_forever()
            };
            if wait_res.is_err() {
                app.close_audio();
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let eng = engine::SoundLabEngine::new_demo();
        println!("{}", semantic::schema_json(&eng));
    }
}
