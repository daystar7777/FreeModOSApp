//! Cross-target OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for SoundLab.
//! Compiles on BOTH host (`cargo test`) and bare-metal `x86_64-unknown-none` (`no_std + alloc`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::{
    engine::{
        amp_to_db_tenths, format_db_tenths, format_file_size, format_short_sec, format_timecode,
        freq_note_hint, FocusedInput, SoundLabEngine, PRESET_NAMES, SAMPLE_RATES,
    },
    layout::{
        self, BrowseDir, DspEffect, EditAction, SidebarTab, WaveShape, EDIT_BUTTONS,
        FILE_VISIBLE_ROWS,
    },
};

// ============================================================================
// Stable Semantic Node IDs (1..=u32::MAX, unique across active tree)
// ============================================================================

// Sidebar Tabs (10..19)
pub const ID_TAB_SYNTH: u32 = 10;
pub const ID_TAB_FX_INFO: u32 = 11;
pub const ID_TAB_FILES: u32 = 12;

// Top Transport & History Toolbar (20..29)
pub const ID_BTN_PLAY_PAUSE: u32 = 20;
pub const ID_BTN_STOP: u32 = 21;
pub const ID_CHK_LOOP: u32 = 22;
pub const ID_BTN_ZOOM_OUT: u32 = 23;
pub const ID_BTN_ZOOM_FIT: u32 = 24;
pub const ID_BTN_ZOOM_IN: u32 = 25;
pub const ID_BTN_UNDO: u32 = 26;
pub const ID_BTN_REDO: u32 = 27;

// Edit Ribbon & Channel View (30..45)
pub const ID_EDIT_TRIM: u32 = 30;
pub const ID_EDIT_CUT: u32 = 31;
pub const ID_EDIT_SILENCE: u32 = 32;
pub const ID_EDIT_FADE_IN: u32 = 33;
pub const ID_EDIT_FADE_OUT: u32 = 34;
pub const ID_EDIT_NORMALIZE: u32 = 35;
pub const ID_EDIT_GAIN_DOWN: u32 = 36;
pub const ID_EDIT_GAIN_UP: u32 = 37;
pub const ID_EDIT_REVERSE: u32 = 38;
pub const ID_EDIT_SELECT_ALL: u32 = 39;
pub const ID_EDIT_CLEAR_SEL: u32 = 40;
pub const ID_CHK_SPLIT_STEREO: u32 = 41;

// Synth Tab Controls (50..79)
pub const ID_WAVE_BASE: u32 = 50; // 50..55 (WaveShape::ALL)
pub const ID_FREQ_DOWN: u32 = 56;
pub const ID_FREQ_INPUT: u32 = 57;
pub const ID_FREQ_UP: u32 = 58;
pub const ID_DUR_DOWN: u32 = 59;
pub const ID_DUR_INPUT: u32 = 60;
pub const ID_DUR_UP: u32 = 61;
pub const ID_AMP_DOWN: u32 = 62;
pub const ID_AMP_INPUT: u32 = 63;
pub const ID_AMP_UP: u32 = 64;
pub const ID_RATE_BASE: u32 = 65; // 65..67 (22k, 44.1k, 48k)
pub const ID_BTN_GENERATE: u32 = 68;
pub const ID_BTN_MIX_OVER: u32 = 69;
pub const ID_PRESET_BASE: u32 = 70; // 70..73 (PRESET_NAMES)

// FX / Info Tab Controls (80..95)
pub const ID_FX_TELEMETRY: u32 = 80;
pub const ID_DSP_BASE: u32 = 81; // 81..88 (DspEffect::ALL)
pub const ID_BTN_QUICK_EXPORT: u32 = 89;

// Files Tab Controls (96..119)
pub const ID_BROWSE_HOME: u32 = 96;
pub const ID_BROWSE_APPDATA: u32 = 97;
pub const ID_FILES_REFRESH: u32 = 98;
pub const ID_FILE_LIST: u32 = 99;
pub const ID_FILE_ROW_BASE: u32 = 100; // 100..107 (FILE_VISIBLE_ROWS)
pub const ID_FILE_SCROLL_UP: u32 = 108;
pub const ID_FILE_SCROLL_DOWN: u32 = 109;
pub const ID_BTN_FILE_LOAD: u32 = 110;
pub const ID_BTN_FILE_DELETE: u32 = 111;
pub const ID_FILENAME_INPUT: u32 = 112;
pub const ID_BTN_SAVE_WAV: u32 = 113;

// Main Stage Outputs, Viewport & Status (120..139)
pub const ID_TIMECODE: u32 = 120;
pub const ID_VU_METER: u32 = 121;
pub const ID_TRACK_INFO: u32 = 122;
pub const ID_WAVEFORM: u32 = 123;
pub const ID_MINIMAP: u32 = 124;
pub const ID_SPECTRUM: u32 = 125;
pub const ID_METRICS_PEAK_RMS: u32 = 126;
pub const ID_METRICS_SELECTION: u32 = 127;
pub const ID_STATUS: u32 = 128;

const PRESET_SUMMARIES: [&str; 4] = [
    "Stereo 22050 Hz 3.20s",
    "Mono 44100 Hz 2.00s",
    "Stereo 22050 Hz 2.40s",
    "Stereo 22050 Hz 3.00s",
];

const RATE_LABELS: [&str; 3] = [
    "Sample Rate 22.05 kHz",
    "Sample Rate 44.1 kHz",
    "Sample Rate 48 kHz",
];

/// Side effects requested by a semantic action that bare-metal `main.rs` executes
/// (audio stream sync, VFS file list/read/write/delete, session persistence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    SyncAudio,
    StopAudio,
    StopAudioAndPersist,
    PersistSession,
    RefreshFiles,
    SaveWav,
    QuickExport,
    LoadSelectedFile,
    DeleteSelectedFile,
}

fn edit_action_id(action: EditAction) -> u32 {
    match action {
        EditAction::Trim => ID_EDIT_TRIM,
        EditAction::Cut => ID_EDIT_CUT,
        EditAction::Silence => ID_EDIT_SILENCE,
        EditAction::FadeIn => ID_EDIT_FADE_IN,
        EditAction::FadeOut => ID_EDIT_FADE_OUT,
        EditAction::Normalize => ID_EDIT_NORMALIZE,
        EditAction::GainDown => ID_EDIT_GAIN_DOWN,
        EditAction::GainUp => ID_EDIT_GAIN_UP,
        EditAction::Reverse => ID_EDIT_REVERSE,
        EditAction::SelectAll => ID_EDIT_SELECT_ALL,
        EditAction::ClearSel => ID_EDIT_CLEAR_SEL,
    }
}

fn edit_action_semantic_label(action: EditAction) -> &'static str {
    match action {
        EditAction::Trim => "Trim",
        EditAction::Cut => "Cut Selection",
        EditAction::Silence => "Silence",
        EditAction::FadeIn => "Fade In",
        EditAction::FadeOut => "Fade Out",
        EditAction::Normalize => "Normalize (-1 dB)",
        EditAction::GainDown => "Gain -3 dB",
        EditAction::GainUp => "Gain +3 dB",
        EditAction::Reverse => "Reverse",
        EditAction::SelectAll => "Select All",
        EditAction::ClearSel => "Clear Selection",
    }
}

fn wave_semantic_label(shape: WaveShape) -> &'static str {
    match shape {
        WaveShape::Sine => "Waveform Sine",
        WaveShape::Square => "Waveform Square",
        WaveShape::Saw => "Waveform Saw",
        WaveShape::Triangle => "Waveform Triangle",
        WaveShape::Chord => "Waveform Chord",
        WaveShape::Chirp => "Waveform Chirp",
    }
}

fn dsp_semantic_label(fx: DspEffect) -> &'static str {
    match fx {
        DspEffect::DcRemove => "DSP: DC Remove",
        DspEffect::LowPass => "DSP: Low-Pass",
        DspEffect::HighPass => "DSP: High-Pass",
        DspEffect::Echo => "DSP: Echo 180ms",
        DspEffect::SoftClip => "DSP: Soft Clip",
        DspEffect::InvertPhase => "DSP: Invert Phase",
        DspEffect::MonoMix => "DSP: Mono Mix",
        DspEffect::StereoWiden => "DSP: Stereo Wide",
    }
}

/// Builds the complete, window-local OS-Native Semantic UI tree from engine state.
pub fn build_semantic_tree(eng: &SoundLabEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_audio = eng.clip.frames() > 0;
    let has_sel = eng.selection_range().is_some();

    // --- Top Transport & History Toolbar ---
    let play_label = if eng.playing { "Pause" } else { "Play" };
    tree.button(
        ID_BTN_PLAY_PAUSE,
        layout::play_btn_rect(),
        play_label,
        has_audio,
        eng.playing,
    );
    tree.button(ID_BTN_STOP, layout::stop_btn_rect(), "Stop", true, false);
    tree.checkbox(
        ID_CHK_LOOP,
        layout::loop_btn_rect(),
        "Loop Playback",
        eng.loop_enabled,
        true,
    );

    let cur_ms = eng.clip.frame_to_ms(eng.playhead);
    let tot_ms = eng.clip.duration_ms();
    let tc_val = format!(
        "{} / {} ({})",
        format_timecode(cur_ms),
        format_short_sec(tot_ms),
        if eng.playing { "Playing" } else { "Paused" }
    );
    tree.label_val(ID_TIMECODE, layout::timecode_rect(), "Timecode", &tc_val);

    tree.button(
        ID_BTN_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Zoom Out",
        eng.zoom_level > 0,
        false,
    );
    tree.button(
        ID_BTN_ZOOM_FIT,
        layout::zoom_fit_rect(),
        "Reset Zoom",
        true,
        eng.zoom_level > 0,
    );
    tree.button(
        ID_BTN_ZOOM_IN,
        layout::zoom_in_rect(),
        "Zoom In",
        eng.zoom_level < 5,
        false,
    );
    tree.button(
        ID_BTN_UNDO,
        layout::undo_btn_rect(),
        "Undo",
        eng.undo_count() > 0,
        false,
    );
    tree.button(
        ID_BTN_REDO,
        layout::redo_btn_rect(),
        "Redo",
        eng.redo_count() > 0,
        false,
    );

    let live_peak_db = amp_to_db_tenths(eng.live_peak as u32);
    let live_rms_db = amp_to_db_tenths(eng.live_rms as u32);
    let vu_val = format!(
        "Peak {}, RMS {}",
        format_db_tenths(live_peak_db),
        format_db_tenths(live_rms_db)
    );
    tree.label_val(ID_VU_METER, layout::vu_meter_rect(), "VU Meter", &vu_val);

    // --- Edit Ribbon ---
    for &(action, _, bx, bw) in &EDIT_BUTTONS {
        let enabled = match action {
            EditAction::Cut | EditAction::ClearSel => has_sel,
            _ => has_audio,
        };
        let selected = matches!(action, EditAction::Normalize) && has_audio;
        tree.button(
            edit_action_id(action),
            layout::edit_btn_rect(bx, bw),
            edit_action_semantic_label(action),
            enabled,
            selected,
        );
    }

    // --- Sidebar Tabs ---
    tree.tab(
        ID_TAB_SYNTH,
        layout::sidebar_tab_rect(SidebarTab::Synth),
        "Synth Tab",
        eng.active_tab == SidebarTab::Synth,
        eng.focused_semantic_id == Some(ID_TAB_SYNTH),
    );
    tree.tab(
        ID_TAB_FX_INFO,
        layout::sidebar_tab_rect(SidebarTab::FxInfo),
        "FX / Info Tab",
        eng.active_tab == SidebarTab::FxInfo,
        eng.focused_semantic_id == Some(ID_TAB_FX_INFO),
    );
    tree.tab(
        ID_TAB_FILES,
        layout::sidebar_tab_rect(SidebarTab::Files),
        "Files Tab",
        eng.active_tab == SidebarTab::Files,
        eng.focused_semantic_id == Some(ID_TAB_FILES),
    );

    // --- Active Sidebar Tab Content ---
    match eng.active_tab {
        SidebarTab::Synth => {
            for shape in WaveShape::ALL {
                tree.button(
                    ID_WAVE_BASE + shape.index() as u32,
                    layout::synth_wave_rect(shape),
                    wave_semantic_label(shape),
                    true,
                    eng.synth.shape == shape,
                );
            }

            let note = freq_note_hint(eng.synth.freq_hz);
            let freq_val = if eng.focused_input == FocusedInput::SynthFreq {
                eng.param_edit_buf.clone()
            } else if note.is_empty() {
                format!("{} Hz", eng.synth.freq_hz)
            } else {
                format!("{} Hz ({note})", eng.synth.freq_hz)
            };
            tree.button(
                ID_FREQ_DOWN,
                layout::freq_minus_rect(),
                "Decrease Frequency",
                true,
                false,
            );
            tree.textbox(
                ID_FREQ_INPUT,
                layout::freq_value_rect(),
                "Frequency (Hz)",
                &freq_val,
                eng.focused_input == FocusedInput::SynthFreq,
            );
            tree.button(
                ID_FREQ_UP,
                layout::freq_plus_rect(),
                "Increase Frequency",
                true,
                false,
            );

            let dur_val = if eng.focused_input == FocusedInput::SynthDur {
                eng.param_edit_buf.clone()
            } else {
                format_short_sec(eng.synth.duration_ms as u64)
            };
            tree.button(
                ID_DUR_DOWN,
                layout::dur_minus_rect(),
                "Decrease Duration",
                true,
                false,
            );
            tree.textbox(
                ID_DUR_INPUT,
                layout::dur_value_rect(),
                "Duration (s)",
                &dur_val,
                eng.focused_input == FocusedInput::SynthDur,
            );
            tree.button(
                ID_DUR_UP,
                layout::dur_plus_rect(),
                "Increase Duration",
                true,
                false,
            );

            let amp_val = if eng.focused_input == FocusedInput::SynthAmp {
                eng.param_edit_buf.clone()
            } else {
                format!("{}%", eng.synth.amplitude_pct)
            };
            tree.button(
                ID_AMP_DOWN,
                layout::amp_minus_rect(),
                "Decrease Amplitude",
                true,
                false,
            );
            tree.textbox(
                ID_AMP_INPUT,
                layout::amp_value_rect(),
                "Amplitude (%)",
                &amp_val,
                eng.focused_input == FocusedInput::SynthAmp,
            );
            tree.button(
                ID_AMP_UP,
                layout::amp_plus_rect(),
                "Increase Amplitude",
                true,
                false,
            );

            for (i, &lbl) in RATE_LABELS.iter().enumerate() {
                tree.button(
                    ID_RATE_BASE + i as u32,
                    layout::rate_option_rect(i),
                    lbl,
                    true,
                    eng.synth.rate_index == i,
                );
            }

            tree.button(
                ID_BTN_GENERATE,
                layout::synth_generate_rect(),
                "Generate Tone",
                true,
                false,
            );
            tree.button(
                ID_BTN_MIX_OVER,
                layout::synth_mix_rect(),
                "Mix Tone Over",
                true,
                false,
            );

            for (i, &name) in PRESET_NAMES.iter().enumerate() {
                tree.list_item(
                    ID_PRESET_BASE + i as u32,
                    layout::preset_btn_rect(i),
                    name,
                    PRESET_SUMMARIES[i],
                    eng.active_preset == Some(i),
                );
            }
        }
        SidebarTab::FxInfo => {
            let m = &eng.metrics;
            let ch_txt = if eng.clip.channels == 2 {
                "Stereo"
            } else {
                "Mono"
            };
            let tele_val = format!(
                "{}Hz {} {}f Peak:{} RMS:{} Crest:{}.{}dB DC:{}{}.{}%",
                eng.clip.sample_rate,
                ch_txt,
                eng.clip.frames(),
                format_db_tenths(m.peak_db_tenths),
                format_db_tenths(m.rms_db_tenths),
                m.crest_db_tenths / 10,
                m.crest_db_tenths.abs() % 10,
                if m.dc_offset_permille >= 0 { "+" } else { "-" },
                m.dc_offset_permille.abs() / 10,
                m.dc_offset_permille.abs() % 10,
            );
            tree.panel(
                ID_FX_TELEMETRY,
                layout::telemetry_card_rect(),
                "Track Telemetry",
                &tele_val,
            );

            for (i, &fx) in DspEffect::ALL.iter().enumerate() {
                tree.button(
                    ID_DSP_BASE + i as u32,
                    layout::dsp_btn_rect(i),
                    dsp_semantic_label(fx),
                    has_audio,
                    false,
                );
            }

            tree.button(
                ID_BTN_QUICK_EXPORT,
                layout::quick_export_rect(),
                "Export WAV to AppData",
                has_audio,
                false,
            );
        }
        SidebarTab::Files => {
            tree.button(
                ID_BROWSE_HOME,
                layout::browse_home_rect(),
                "Browse /home",
                true,
                eng.browse_dir == BrowseDir::Home,
            );
            tree.button(
                ID_BROWSE_APPDATA,
                layout::browse_appdata_rect(),
                "Browse AppData",
                true,
                eng.browse_dir == BrowseDir::AppData,
            );
            tree.button(
                ID_FILES_REFRESH,
                layout::files_refresh_rect(),
                "Scan WAV Files",
                true,
                false,
            );

            let list_summary = format!(
                "{} ({} WAV files)",
                eng.browse_dir.path(),
                eng.file_entries.len()
            );
            tree.list(
                ID_FILE_LIST,
                layout::file_list_box_rect(),
                "WAV File List",
                &list_summary,
            );

            let start = eng.file_scroll;
            for vis in 0..FILE_VISIBLE_ROWS {
                let idx = start + vis;
                let Some(entry) = eng.file_entries.get(idx) else {
                    break;
                };
                let sz = format_file_size(entry.size);
                tree.list_item(
                    ID_FILE_ROW_BASE + vis as u32,
                    layout::file_row_rect(vis),
                    &entry.name,
                    &sz,
                    eng.selected_file == Some(idx),
                );
            }

            tree.button(
                ID_FILE_SCROLL_UP,
                layout::file_scroll_up_rect(),
                "Scroll Files Up",
                eng.file_scroll > 0,
                false,
            );
            let can_down = eng.file_scroll + FILE_VISIBLE_ROWS < eng.file_entries.len();
            tree.button(
                ID_FILE_SCROLL_DOWN,
                layout::file_scroll_down_rect(),
                "Scroll Files Down",
                can_down,
                false,
            );

            tree.button(
                ID_BTN_FILE_LOAD,
                layout::file_load_rect(),
                "Load WAV",
                eng.selected_file.is_some(),
                false,
            );
            tree.button(
                ID_BTN_FILE_DELETE,
                layout::file_delete_rect(),
                "Delete WAV",
                eng.selected_file.is_some() && eng.browse_dir == BrowseDir::AppData,
                false,
            );

            tree.textbox(
                ID_FILENAME_INPUT,
                layout::filename_input_rect(),
                "Export Filename",
                &eng.export_name,
                eng.focused_input == FocusedInput::Filename || eng.export_focused,
            );
            tree.button(
                ID_BTN_SAVE_WAV,
                layout::save_wav_rect(),
                "Save PCM WAV",
                has_audio,
                false,
            );
        }
    }

    // --- Main Stage Readouts & Interactive Viewport ---
    let ch_str = if eng.clip.channels == 2 {
        "Stereo"
    } else {
        "Mono"
    };
    let dirty_mark = if eng.dirty { "*" } else { "" };
    let track_val = format!(
        "{}{} · {} {}Hz 16-bit {} ({}f)",
        eng.clip_name,
        dirty_mark,
        ch_str,
        eng.clip.sample_rate,
        format_short_sec(tot_ms),
        eng.clip.frames()
    );
    tree.label_val(
        ID_TRACK_INFO,
        layout::track_info_rect(),
        "Track Info",
        &track_val,
    );

    tree.checkbox(
        ID_CHK_SPLIT_STEREO,
        layout::channel_view_btn_rect(),
        "Split L/R Channels",
        eng.split_stereo && eng.clip.channels == 2,
        eng.clip.channels == 2,
    );

    let v0_ms = eng.clip.frame_to_ms(eng.view_start);
    let v1_ms = eng
        .clip
        .frame_to_ms(eng.view_start.saturating_add(eng.view_len()));
    let sel_desc = if let Some((lo, hi)) = eng.selection_range() {
        format!(
            "Sel {}-{}",
            format_short_sec(eng.clip.frame_to_ms(lo)),
            format_short_sec(eng.clip.frame_to_ms(hi))
        )
    } else {
        format!("Full clip")
    };
    let wave_val = format!(
        "View {}-{} ({}x) · Head {} · {}",
        format_short_sec(v0_ms),
        format_short_sec(v1_ms),
        eng.zoom_factor(),
        format_short_sec(cur_ms),
        sel_desc
    );
    tree.document(
        ID_WAVEFORM,
        layout::waveform_rect(),
        "Waveform Viewport",
        &wave_val,
        eng.focused_semantic_id == Some(ID_WAVEFORM),
    );

    let total_f = eng.clip.frames().max(1);
    let p0 = (eng.view_start as u64 * 100) / total_f as u64;
    let p1 = ((eng.view_start + eng.view_len()) as u64 * 100 / total_f as u64).min(100);
    let mini_val = format!("Viewport {}%..{}% ({}x)", p0, p1, eng.zoom_factor());
    tree.panel(
        ID_MINIMAP,
        layout::minimap_rect(),
        "Overview Minimap",
        &mini_val,
    );

    let spec_val = eng.spectrum_summary();
    tree.panel(
        ID_SPECTRUM,
        layout::spectrum_card_rect(),
        "Spectrum Analyzer",
        &spec_val,
    );

    let m = &eng.metrics;
    let metrics_val = format!(
        "Peak {} ({} clip) · RMS {} · Crest +{}.{}dB",
        format_db_tenths(m.peak_db_tenths),
        m.clipped_samples,
        format_db_tenths(m.rms_db_tenths),
        m.crest_db_tenths / 10,
        m.crest_db_tenths.abs() % 10
    );
    tree.label_val(
        ID_METRICS_PEAK_RMS,
        layout::stats_top_rect(),
        "Audio Metrics",
        &metrics_val,
    );

    let sel_hist_val = if let Some((lo, hi)) = eng.selection_range() {
        format!(
            "Sel {}-{} ({}) · U:{} R:{} · {}x",
            format_short_sec(eng.clip.frame_to_ms(lo)),
            format_short_sec(eng.clip.frame_to_ms(hi)),
            format_short_sec(eng.clip.frame_to_ms(hi - lo)),
            eng.undo_count(),
            eng.redo_count(),
            eng.zoom_factor()
        )
    } else {
        format!(
            "Full Clip ({}) · U:{} R:{} · {}x",
            format_short_sec(tot_ms),
            eng.undo_count(),
            eng.redo_count(),
            eng.zoom_factor()
        )
    };
    tree.label_val(
        ID_METRICS_SELECTION,
        layout::stats_bottom_rect(),
        "Selection & History",
        &sel_hist_val,
    );

    tree.label_val(
        ID_STATUS,
        layout::status_rect(),
        "Status",
        &eng.status_msg,
    );

    tree
}

/// Pure host-testable semantic action handler returning outcome + target side effects.
pub fn handle_semantic_act_with_effects(
    eng: &mut SoundLabEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    let has_audio = eng.clip.frames() > 0;
    let has_sel = eng.selection_range().is_some();

    // --- Sidebar Tabs (always present) ---
    match node_id {
        ID_TAB_SYNTH | ID_TAB_FX_INFO | ID_TAB_FILES => {
            let target_tab = match node_id {
                ID_TAB_SYNTH => SidebarTab::Synth,
                ID_TAB_FX_INFO => SidebarTab::FxInfo,
                _ => SidebarTab::Files,
            };
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.clear_input_focus();
                    eng.active_tab = target_tab;
                    eng.focused_semantic_id = Some(node_id);
                    let (msg, eff) = match target_tab {
                        SidebarTab::Synth => ("Switched to Synth tab", SemanticEffect::None),
                        SidebarTab::FxInfo => ("Switched to FX / Info tab", SemanticEffect::None),
                        SidebarTab::Files => ("Switched to Files tab", SemanticEffect::RefreshFiles),
                    };
                    eng.status_msg = alloc::string::String::from(msg);
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, eff)
                }
                SemanticAction::Focus => {
                    eng.clear_input_focus();
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        _ => {}
    }

    // --- Transport & History Toolbar (always present) ---
    match node_id {
        ID_BTN_PLAY_PAUSE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    if !has_audio {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    eng.toggle_play();
                    (SemanticOutcome::Ok, SemanticEffect::SyncAudio)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        ID_BTN_STOP => {
            return match action {
                SemanticAction::Invoke => {
                    eng.clear_input_focus();
                    eng.stop_playback();
                    (SemanticOutcome::Ok, SemanticEffect::StopAudio)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        ID_CHK_LOOP => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    eng.clear_input_focus();
                    eng.loop_enabled = !eng.loop_enabled;
                    eng.status_msg = alloc::string::String::from(if eng.loop_enabled {
                        "Loop playback ON"
                    } else {
                        "Loop playback OFF"
                    });
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                }
                SemanticAction::Select => {
                    eng.clear_input_focus();
                    eng.loop_enabled = true;
                    eng.status_msg = alloc::string::String::from("Loop playback ON");
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        ID_BTN_ZOOM_OUT => {
            return match action {
                SemanticAction::Invoke => {
                    if eng.zoom_level == 0 {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    eng.zoom_out(None);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        ID_BTN_ZOOM_FIT => {
            return match action {
                SemanticAction::Invoke => {
                    eng.clear_input_focus();
                    eng.zoom_fit();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        ID_BTN_ZOOM_IN => {
            return match action {
                SemanticAction::Invoke => {
                    if eng.zoom_level >= 5 {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    eng.zoom_in(None);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        ID_BTN_UNDO => {
            return match action {
                SemanticAction::Invoke => {
                    if eng.undo_count() == 0 {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    eng.playing = false;
                    eng.undo();
                    (SemanticOutcome::Ok, SemanticEffect::StopAudio)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        ID_BTN_REDO => {
            return match action {
                SemanticAction::Invoke => {
                    if eng.redo_count() == 0 {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    eng.playing = false;
                    eng.redo();
                    (SemanticOutcome::Ok, SemanticEffect::StopAudio)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        _ => {}
    }

    // --- Edit Ribbon (always present) ---
    for &(edit_act, _, _, _) in &EDIT_BUTTONS {
        if node_id == edit_action_id(edit_act) {
            let enabled = match edit_act {
                EditAction::Cut | EditAction::ClearSel => has_sel,
                _ => has_audio,
            };
            return match action {
                SemanticAction::Invoke => {
                    if !enabled {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    eng.playing = false;
                    eng.apply_edit(edit_act);
                    (SemanticOutcome::Ok, SemanticEffect::StopAudio)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
    }

    // --- Split L/R Channels Checkbox (always present) ---
    if node_id == ID_CHK_SPLIT_STEREO {
        return match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.clear_input_focus();
                if eng.toggle_split_stereo() {
                    (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Select => {
                if eng.clip.channels != 2 {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                eng.clear_input_focus();
                eng.split_stereo = true;
                eng.status_msg = alloc::string::String::from("View: Split L / R channels");
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::PersistSession)
            }
            SemanticAction::Focus => {
                eng.focused_semantic_id = Some(node_id);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // --- Waveform Viewport Document (always present) ---
    if node_id == ID_WAVEFORM {
        return match action {
            SemanticAction::Focus => {
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                eng.status_msg =
                    alloc::string::String::from("Waveform focused — Space Play, Left/Right Seek");
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Select => {
                if !has_audio {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                eng.select_all();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(spec) => {
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                if eng.apply_waveform_spec(spec) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // --- Non-interactive always-present readouts (exist in tree -> Unsupported) ---
    if matches!(
        node_id,
        ID_TIMECODE
            | ID_VU_METER
            | ID_TRACK_INFO
            | ID_MINIMAP
            | ID_SPECTRUM
            | ID_METRICS_PEAK_RMS
            | ID_METRICS_SELECTION
            | ID_STATUS
    ) {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    // --- Active Tab-Specific Controls ---
    match eng.active_tab {
        SidebarTab::Synth => {
            if (ID_WAVE_BASE..ID_WAVE_BASE + WaveShape::ALL.len() as u32).contains(&node_id) {
                let idx = (node_id - ID_WAVE_BASE) as usize;
                let shape = WaveShape::from_index(idx);
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        eng.clear_input_focus();
                        eng.synth.shape = shape;
                        eng.status_msg = format!("Oscillator waveform: {}", shape.label());
                        eng.status_ok = true;
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            match node_id {
                ID_FREQ_DOWN => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.step_freq(-1);
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_FREQ_INPUT => match action {
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        eng.focus_input(FocusedInput::SynthFreq);
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    SemanticAction::SetValue(val) => {
                        eng.clear_input_focus();
                        eng.focused_semantic_id = Some(node_id);
                        if eng.set_freq_from_str(val) {
                            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                        } else {
                            (SemanticOutcome::Unsupported, SemanticEffect::None)
                        }
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_FREQ_UP => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.step_freq(1);
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_DUR_DOWN => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.step_duration(-1);
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_DUR_INPUT => match action {
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        eng.focus_input(FocusedInput::SynthDur);
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    SemanticAction::SetValue(val) => {
                        eng.clear_input_focus();
                        eng.focused_semantic_id = Some(node_id);
                        if eng.set_duration_from_str(val) {
                            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                        } else {
                            (SemanticOutcome::Unsupported, SemanticEffect::None)
                        }
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_DUR_UP => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.step_duration(1);
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_AMP_DOWN => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.step_amp(-1);
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_AMP_INPUT => match action {
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        eng.focus_input(FocusedInput::SynthAmp);
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    SemanticAction::SetValue(val) => {
                        eng.clear_input_focus();
                        eng.focused_semantic_id = Some(node_id);
                        if eng.set_amp_from_str(val) {
                            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                        } else {
                            (SemanticOutcome::Unsupported, SemanticEffect::None)
                        }
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_AMP_UP => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.step_amp(1);
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                n if (ID_RATE_BASE..ID_RATE_BASE + SAMPLE_RATES.len() as u32).contains(&n) => {
                    let idx = (n - ID_RATE_BASE) as usize;
                    match action {
                        SemanticAction::Invoke | SemanticAction::Select => {
                            eng.clear_input_focus();
                            eng.synth.rate_index = idx;
                            eng.status_msg = format!("Synth rate: {} Hz", SAMPLE_RATES[idx]);
                            eng.status_ok = true;
                            (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                        }
                        SemanticAction::Focus => {
                            eng.focused_semantic_id = Some(node_id);
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    }
                }
                ID_BTN_GENERATE => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.generate_synth();
                        (SemanticOutcome::Ok, SemanticEffect::StopAudioAndPersist)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                ID_BTN_MIX_OVER => match action {
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.playing = false;
                        eng.mix_synth_over();
                        (SemanticOutcome::Ok, SemanticEffect::StopAudio)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                },
                n if (ID_PRESET_BASE..ID_PRESET_BASE + PRESET_NAMES.len() as u32).contains(&n) => {
                    let idx = (n - ID_PRESET_BASE) as usize;
                    match action {
                        SemanticAction::Invoke | SemanticAction::Select => {
                            eng.clear_input_focus();
                            eng.load_preset(idx);
                            (SemanticOutcome::Ok, SemanticEffect::StopAudioAndPersist)
                        }
                        SemanticAction::Focus => {
                            eng.focused_semantic_id = Some(node_id);
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    }
                }
                _ => (SemanticOutcome::NotFound, SemanticEffect::None),
            }
        }
        SidebarTab::FxInfo => {
            if node_id == ID_FX_TELEMETRY {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            if (ID_DSP_BASE..ID_DSP_BASE + DspEffect::ALL.len() as u32).contains(&node_id) {
                let fx = DspEffect::ALL[(node_id - ID_DSP_BASE) as usize];
                return match action {
                    SemanticAction::Invoke => {
                        if !has_audio {
                            return (SemanticOutcome::Unsupported, SemanticEffect::None);
                        }
                        eng.clear_input_focus();
                        eng.playing = false;
                        eng.apply_dsp(fx);
                        (SemanticOutcome::Ok, SemanticEffect::StopAudio)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            if node_id == ID_BTN_QUICK_EXPORT {
                return match action {
                    SemanticAction::Invoke => {
                        if !has_audio {
                            return (SemanticOutcome::Unsupported, SemanticEffect::None);
                        }
                        eng.clear_input_focus();
                        eng.browse_dir = BrowseDir::AppData;
                        eng.status_msg = format!("Exporting {}...", eng.formatted_export_path());
                        eng.status_ok = true;
                        (SemanticOutcome::Ok, SemanticEffect::QuickExport)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            (SemanticOutcome::NotFound, SemanticEffect::None)
        }
        SidebarTab::Files => match node_id {
            ID_BROWSE_HOME | ID_BROWSE_APPDATA => {
                let dir = if node_id == ID_BROWSE_HOME {
                    BrowseDir::Home
                } else {
                    BrowseDir::AppData
                };
                match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        eng.clear_input_focus();
                        eng.browse_dir = dir;
                        eng.selected_file = None;
                        eng.file_scroll = 0;
                        eng.status_msg = format!("Browsing {}", dir.path());
                        eng.status_ok = true;
                        (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
                    }
                    SemanticAction::Focus => {
                        eng.focused_semantic_id = Some(node_id);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                }
            }
            ID_FILES_REFRESH => match action {
                SemanticAction::Invoke => {
                    eng.clear_input_focus();
                    eng.status_msg = format!("Scanning {}...", eng.browse_dir.path());
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::RefreshFiles)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            ID_FILE_LIST => match action {
                SemanticAction::Focus => {
                    eng.clear_input_focus();
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            n if (ID_FILE_ROW_BASE..ID_FILE_ROW_BASE + FILE_VISIBLE_ROWS as u32).contains(&n) => {
                let vis = (n - ID_FILE_ROW_BASE) as usize;
                let idx = eng.file_scroll + vis;
                if idx >= eng.file_entries.len() {
                    return (SemanticOutcome::NotFound, SemanticEffect::None);
                }
                match action {
                    SemanticAction::Select | SemanticAction::Focus => {
                        eng.clear_input_focus();
                        eng.selected_file = Some(idx);
                        let name = eng.file_entries[idx].name.clone();
                        eng.export_name = name.clone();
                        eng.status_msg =
                            format!("Selected {name} — press Enter or Load WAV to open");
                        eng.status_ok = true;
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    SemanticAction::Invoke => {
                        eng.clear_input_focus();
                        eng.selected_file = Some(idx);
                        let name = eng.file_entries[idx].name.clone();
                        eng.export_name = name.clone();
                        eng.status_msg = format!("Loading {name}...");
                        eng.status_ok = true;
                        (SemanticOutcome::Ok, SemanticEffect::LoadSelectedFile)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                }
            }
            ID_FILE_SCROLL_UP => match action {
                SemanticAction::Invoke => {
                    if eng.file_scroll == 0 {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.file_scroll = eng.file_scroll.saturating_sub(1);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            ID_FILE_SCROLL_DOWN => match action {
                SemanticAction::Invoke => {
                    let max_scroll = eng.file_entries.len().saturating_sub(FILE_VISIBLE_ROWS);
                    if eng.file_scroll >= max_scroll {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.file_scroll = (eng.file_scroll + 1).min(max_scroll);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            ID_BTN_FILE_LOAD => match action {
                SemanticAction::Invoke => {
                    if eng.selected_file.is_none() {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    (SemanticOutcome::Ok, SemanticEffect::LoadSelectedFile)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            ID_BTN_FILE_DELETE => match action {
                SemanticAction::Invoke => {
                    if eng.selected_file.is_none() || eng.browse_dir != BrowseDir::AppData {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    (SemanticOutcome::Ok, SemanticEffect::DeleteSelectedFile)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            ID_FILENAME_INPUT => match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    eng.focus_input(FocusedInput::Filename);
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    eng.focused_semantic_id = Some(node_id);
                    if eng.set_export_name_sanitized(val) {
                        (SemanticOutcome::Ok, SemanticEffect::PersistSession)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            ID_BTN_SAVE_WAV => match action {
                SemanticAction::Invoke => {
                    if !has_audio {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.clear_input_focus();
                    eng.status_msg = format!("Saving {}...", eng.formatted_export_path());
                    eng.status_ok = true;
                    (SemanticOutcome::Ok, SemanticEffect::SaveWav)
                }
                SemanticAction::Focus => {
                    eng.focused_semantic_id = Some(node_id);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            _ => (SemanticOutcome::NotFound, SemanticEffect::None),
        },
    }
}

/// Pure semantic action entry point (convenience wrapper for host tests).
#[allow(dead_code)]
pub fn handle_semantic_act(
    eng: &mut SoundLabEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effects(eng, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::WavFileEntry;
    use crate::layout::{WIN_H, WIN_W};
    use alloc::{string::String, vec::Vec};
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_SELECTED};

    #[test]
    fn test_semantic_tree_valid_across_all_tabs_and_states() {
        let mut eng = SoundLabEngine::new_demo();

        // Default state (Synth tab)
        let t_synth = build_semantic_tree(&eng);
        t_synth.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_synth.len() >= 45 && t_synth.len() <= app_semantic::MAX_NODES);
        assert_eq!(t_synth.find(ID_TAB_SYNTH).unwrap().role, Role::Tab);
        assert_ne!(t_synth.find(ID_TAB_SYNTH).unwrap().states & ST_SELECTED, 0);
        assert!(t_synth.find(ID_STATUS).unwrap().value.contains("Synth Arpeggio"));
        assert!(t_synth.find(ID_METRICS_PEAK_RMS).unwrap().value.contains("Peak"));
        assert!(t_synth.find(ID_SPECTRUM).unwrap().value.contains("Peak"));
        assert!(t_synth.find(ID_FREQ_INPUT).unwrap().value.contains("440 Hz"));

        // FX / Info tab
        eng.active_tab = SidebarTab::FxInfo;
        let t_fx = build_semantic_tree(&eng);
        t_fx.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_fx.find(ID_FX_TELEMETRY).unwrap().value.contains("22050Hz"));
        assert!(t_fx.find(ID_DSP_BASE).is_some());
        assert!(t_fx.find(ID_BTN_GENERATE).is_none());

        // Files tab (empty)
        eng.active_tab = SidebarTab::Files;
        let t_files_empty = build_semantic_tree(&eng);
        t_files_empty.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_files_empty.find(ID_FILE_ROW_BASE).is_none());
        assert_eq!(
            t_files_empty.find(ID_FILENAME_INPUT).unwrap().value,
            "soundlab_mix.wav"
        );

        // Files tab (populated with 12 WAV files + scrolled)
        eng.file_entries = (0..12)
            .map(|i| WavFileEntry {
                name: format!("take_{i:02}.wav"),
                path: format!("/home/.appdata/soundlab/take_{i:02}.wav"),
                size: 44_100 * (i as u64 + 1),
            })
            .collect();
        eng.file_scroll = 2;
        eng.selected_file = Some(3);
        let t_files_full = build_semantic_tree(&eng);
        t_files_full.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_files_full.find(ID_FILE_ROW_BASE).unwrap().label, "take_02.wav");
        assert_ne!(
            t_files_full.find(ID_FILE_ROW_BASE + 1).unwrap().states & ST_SELECTED,
            0
        );

        // Mono preset + zoomed + playing state
        eng.active_tab = SidebarTab::Synth;
        eng.load_preset(1); // Mono 44.1kHz A440
        eng.zoom_in(None);
        eng.toggle_play();
        let t_mono = build_semantic_tree(&eng);
        t_mono.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_mono.find(ID_BTN_PLAY_PAUSE).unwrap().label, "Pause");
        assert!(t_mono.find(ID_TRACK_INFO).unwrap().value.contains("Mono"));
    }

    #[test]
    fn test_semantic_act_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut eng = SoundLabEngine::new_demo();

        // Unknown / invalid IDs -> NotFound
        assert_eq!(
            handle_semantic_act(&mut eng, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut eng, 0, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive tab node -> NotFound
        assert_eq!(
            handle_semantic_act(&mut eng, ID_DSP_BASE, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Toggle Loop Playback checkbox
        assert!(eng.loop_enabled);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CHK_LOOP, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!eng.loop_enabled);
        let t = build_semantic_tree(&eng);
        assert_eq!(t.find(ID_CHK_LOOP).unwrap().states & ST_CHECKED, 0);

        // Toggle Split L/R Channels checkbox
        assert!(eng.split_stereo);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_CHK_SPLIT_STEREO, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!eng.split_stereo);

        // SetValue on Synth parameters (Frequency, Duration, Amplitude)
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FREQ_INPUT, SemanticAction::SetValue("880 Hz")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.freq_hz, 880);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_DUR_INPUT, SemanticAction::SetValue("3.5s")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.duration_ms, 3500);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_AMP_INPUT, SemanticAction::SetValue("65%")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.amplitude_pct, 65);
        // Bad value -> Unsupported
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FREQ_INPUT, SemanticAction::SetValue("abc")),
            SemanticOutcome::Unsupported
        );

        // Select Waveform shape + Sample rate + Invoke Generate Tone
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVE_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.shape, WaveShape::Square);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_RATE_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.rate_index, 1);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_GENERATE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.clip.sample_rate, 44_100);
        assert!(eng.clip_name.contains("880hz"));

        // Waveform Viewport SetValue (select range) & Focus
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVEFORM, SemanticAction::SetValue("0.5s-1.5s")),
            SemanticOutcome::Ok
        );
        assert!(eng.selection_range().is_some());
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVEFORM, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_ne!(
            build_semantic_tree(&eng).find(ID_WAVEFORM).unwrap().states & ST_FOCUSED,
            0
        );

        // Invoke Edit action (Fade Out) + Undo + Redo
        assert_eq!(
            handle_semantic_act(&mut eng, ID_EDIT_FADE_OUT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(eng.undo_count() >= 1);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.redo_count(), 1);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Switch to FX / Info tab via Select & invoke DSP Echo
        assert_eq!(
            handle_semantic_act(&mut eng, ID_TAB_FX_INFO, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_tab, SidebarTab::FxInfo);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_DSP_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Echo"));

        // Switch to Files tab, Focus & SetValue on Export Filename, Select file row
        assert_eq!(
            handle_semantic_act(&mut eng, ID_TAB_FILES, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_tab, SidebarTab::Files);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FILENAME_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert!(eng.export_focused);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                ID_FILENAME_INPUT,
                SemanticAction::SetValue("master_v2.wav")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.export_name, "master_v2.wav");

        eng.file_entries = Vec::from([WavFileEntry {
            name: String::from("master_v2.wav"),
            path: String::from("/home/.appdata/soundlab/master_v2.wav"),
            size: 128_000,
        }]);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FILE_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.selected_file, Some(0));
        let (out, eff) =
            handle_semantic_act_with_effects(&mut eng, ID_BTN_SAVE_WAV, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::SaveWav);

        // Unsupported action on existing node
        assert_eq!(
            handle_semantic_act(&mut eng, ID_BTN_STOP, SemanticAction::SetValue("x")),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut eng, ID_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
    }

    #[test]
    fn test_unique_interactive_labels_per_tab() {
        let mut eng = SoundLabEngine::new_demo();
        eng.file_entries = (0..5)
            .map(|i| WavFileEntry {
                name: format!("clip_{i}.wav"),
                path: format!("/home/.appdata/soundlab/clip_{i}.wav"),
                size: 8192,
            })
            .collect();

        for tab in [SidebarTab::Synth, SidebarTab::FxInfo, SidebarTab::Files] {
            eng.active_tab = tab;
            let tree = build_semantic_tree(&eng);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            let mut seen_labels: Vec<String> = Vec::new();
            for n in tree.nodes() {
                if (n.states & app_semantic::ST_INTERACTIVE) != 0 {
                    assert!(
                        !seen_labels.contains(&n.label),
                        "duplicate interactive label '{}' on tab {:?}",
                        n.label,
                        tab
                    );
                    seen_labels.push(n.label.clone());
                }
            }
        }
    }

    #[test]
    fn test_semantic_fingerprint_and_readouts_track_mutations() {
        let mut eng = SoundLabEngine::new_demo();
        let t0 = build_semantic_tree(&eng);
        let fp0 = t0.fingerprint();
        assert_eq!(t0.len(), 56);

        // Waveform seek via SetValue
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVEFORM, SemanticAction::SetValue("1.25s")),
            SemanticOutcome::Ok
        );
        let t1 = build_semantic_tree(&eng);
        assert_ne!(t1.fingerprint(), fp0);
        assert!(t1.find(ID_TIMECODE).unwrap().value.contains("00:01.2"));

        // Switch to FX / Info tab via Invoke (also verifies semantic_act_hint "FX / Info")
        assert_eq!(
            handle_semantic_act(&mut eng, ID_TAB_FX_INFO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let t2 = build_semantic_tree(&eng);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t2.len(), 42);
        assert!(t2.find(ID_STATUS).unwrap().value.contains("FX / Info"));
    }
}
