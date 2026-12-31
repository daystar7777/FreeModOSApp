//! Cross-target OS-Native Semantic UI v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` dispatcher for SoundLab.
//! Compiles on BOTH host (`cargo test`) and bare-metal `x86_64-unknown-none` (`no_std + alloc`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::String;
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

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
// Stable Semantic Node IDs (`NID_APP_CTL = 1` is reserved)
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

/// Complete declarative Semantic Control v3 command surface for SoundLab.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "play",
        args: "[toggle|on|off]",
        summary: "Play, pause, or toggle playback",
    },
    CommandSpec {
        verb: "stop",
        args: "",
        summary: "Stop playback and rewind",
    },
    CommandSpec {
        verb: "loop",
        args: "[on|off|toggle]",
        summary: "Toggle or set loop playback",
    },
    CommandSpec {
        verb: "seek",
        args: "<TIME>",
        summary: "Seek playhead (e.g. 1.25s or 500ms)",
    },
    CommandSpec {
        verb: "select",
        args: "<start-end|all|clear>",
        summary: "Select waveform range, all, or clear",
    },
    CommandSpec {
        verb: "zoom",
        args: "<in|out|fit|+N|-N|=0..5>",
        summary: "Adjust or reset waveform zoom",
    },
    CommandSpec {
        verb: "pan",
        args: "<left|right|start|end|0..100%>",
        summary: "Pan zoomed waveform viewport",
    },
    CommandSpec {
        verb: "edit",
        args: "<trim|cut|silence|fade_in|fade_out|normalize|gain_down|gain_up|reverse>",
        summary: "Apply waveform edit to selection/clip",
    },
    CommandSpec {
        verb: "gain",
        args: "<+3|-3|+6|-6>",
        summary: "Apply gain change in dB",
    },
    CommandSpec {
        verb: "normalize",
        args: "[0|-1|-3]",
        summary: "Peak-normalize audio to dBFS target",
    },
    CommandSpec {
        verb: "fx",
        args: "<dc|lowpass|highpass|echo|softclip|invert|mono|widen>",
        summary: "Apply DSP filter or audio effect",
    },
    CommandSpec {
        verb: "synth.wave",
        args: "<sine|square|saw|tri|chord|chirp>",
        summary: "Select oscillator waveform",
    },
    CommandSpec {
        verb: "synth.freq",
        args: "<55..4000|+N|-N>",
        summary: "Set or adjust oscillator Hz",
    },
    CommandSpec {
        verb: "synth.dur",
        args: "<0.5s..6s|+N|-N>",
        summary: "Set or adjust oscillator duration",
    },
    CommandSpec {
        verb: "synth.amp",
        args: "<10..100|+N|-N>",
        summary: "Set or adjust oscillator amplitude %",
    },
    CommandSpec {
        verb: "synth.rate",
        args: "<22050|44100|48000>",
        summary: "Select oscillator sample rate",
    },
    CommandSpec {
        verb: "synth.generate",
        args: "",
        summary: "Generate new synthesized audio clip",
    },
    CommandSpec {
        verb: "synth.mix",
        args: "",
        summary: "Mix oscillator tone over selection",
    },
    CommandSpec {
        verb: "preset",
        args: "<0..3>",
        summary: "Load starter studio audio preset",
    },
    CommandSpec {
        verb: "channels",
        args: "<split|merged|toggle>",
        summary: "Switch stereo L/R channel view",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last audio edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone audio edit",
    },
    CommandSpec {
        verb: "tab",
        args: "<synth|fx|files>",
        summary: "Switch left sidebar tab",
    },
    CommandSpec {
        verb: "files.dir",
        args: "<home|appdata>",
        summary: "Browse /home or AppData WAV folder",
    },
    CommandSpec {
        verb: "files.scan",
        args: "",
        summary: "Refresh WAV file listing",
    },
    CommandSpec {
        verb: "files.select",
        args: "<idx|name>",
        summary: "Select WAV file entry",
    },
    CommandSpec {
        verb: "files.load",
        args: "[idx|name]",
        summary: "Load selected or named WAV file",
    },
    CommandSpec {
        verb: "files.delete",
        args: "",
        summary: "Delete selected AppData WAV file",
    },
    CommandSpec {
        verb: "export",
        args: "[name=<FILE.wav>]",
        summary: "Save 16-bit PCM WAV file",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List SoundLab commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full audio clip status",
    },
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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SoundLab.
pub fn schema_json(eng: &SoundLabEngine) -> String {
    let tree = build_semantic_tree(eng);
    app_semantic::format_schema_json("soundlab", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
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
    }
}

fn format_status_summary(eng: &SoundLabEngine) -> String {
    let ch = if eng.clip.channels == 2 { "Stereo" } else { "Mono" };
    format!(
        "{} | {} {}Hz {} | {} | Peak {} | Zoom {}x",
        eng.clip_name,
        ch,
        eng.clip.sample_rate,
        format_short_sec(eng.clip.duration_ms()),
        if eng.playing { "Playing" } else { "Paused" },
        format_db_tenths(eng.metrics.peak_db_tenths),
        eng.zoom_factor()
    )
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

/// Builds the complete, window-local OS-Native Semantic UI v3 tree from engine state.
pub fn build_semantic_tree(eng: &SoundLabEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_audio = eng.clip.frames() > 0;
    let has_sel = eng.selection_range().is_some();

    // --- Root Command/Action Controller (`NID_APP_CTL = 1`, `Role::Command`) ---
    let ctl_summary = format_status_summary(eng);
    tree.app_control(layout::app_control_rect(), "SoundLab Control", &ctl_summary);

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
            tree.push(
                ID_FREQ_INPUT,
                Role::Textbox,
                ST_VISIBLE
                    | ST_ENABLED
                    | ST_INTERACTIVE
                    | CAP_SET_VALUE
                    | CAP_ADJUST
                    | if eng.focused_input == FocusedInput::SynthFreq {
                        ST_FOCUSED
                    } else {
                        0
                    },
                layout::freq_value_rect(),
                "Frequency (Hz)",
                &freq_val,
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
            tree.push(
                ID_DUR_INPUT,
                Role::Textbox,
                ST_VISIBLE
                    | ST_ENABLED
                    | ST_INTERACTIVE
                    | CAP_SET_VALUE
                    | CAP_ADJUST
                    | if eng.focused_input == FocusedInput::SynthDur {
                        ST_FOCUSED
                    } else {
                        0
                    },
                layout::dur_value_rect(),
                "Duration (s)",
                &dur_val,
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
            tree.push(
                ID_AMP_INPUT,
                Role::Textbox,
                ST_VISIBLE
                    | ST_ENABLED
                    | ST_INTERACTIVE
                    | CAP_SET_VALUE
                    | CAP_ADJUST
                    | if eng.focused_input == FocusedInput::SynthAmp {
                        ST_FOCUSED
                    } else {
                        0
                    },
                layout::amp_value_rect(),
                "Amplitude (%)",
                &amp_val,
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
            tree.push(
                ID_FILE_LIST,
                Role::ScrollArea,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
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
                tree.list_item_in(
                    ID_FILE_ROW_BASE + vis as u32,
                    ID_FILE_LIST,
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

    // --- Main Stage Readouts & Interactive Canvas / Slider ---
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
    tree.push(
        ID_WAVEFORM,
        Role::Canvas,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SCROLL
            | CAP_ADJUST
            | CAP_SET_VALUE
            | CAP_SELECT
            | if eng.focused_semantic_id == Some(ID_WAVEFORM) {
                ST_FOCUSED
            } else {
                0
            },
        layout::waveform_rect(),
        "Waveform Viewport",
        &wave_val,
    );

    let total_f = eng.clip.frames().max(1);
    let p0 = (eng.view_start as u64 * 100) / total_f as u64;
    let p1 = ((eng.view_start + eng.view_len()) as u64 * 100 / total_f as u64).min(100);
    let mini_val = format!("Viewport {}%..{}% ({}x)", p0, p1, eng.zoom_factor());
    tree.push(
        ID_MINIMAP,
        Role::Slider,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_ADJUST
            | CAP_SET_VALUE
            | CAP_SCROLL,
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

fn parse_wave_shape(s: &str) -> Option<WaveShape> {
    let t = s.trim();
    if verb_eq(t, "sine") {
        Some(WaveShape::Sine)
    } else if verb_eq(t, "square") || verb_eq(t, "sq") {
        Some(WaveShape::Square)
    } else if verb_eq(t, "saw") || verb_eq(t, "sawtooth") {
        Some(WaveShape::Saw)
    } else if verb_eq(t, "tri") || verb_eq(t, "triangle") {
        Some(WaveShape::Triangle)
    } else if verb_eq(t, "chord") {
        Some(WaveShape::Chord)
    } else if verb_eq(t, "chirp") || verb_eq(t, "sweep") {
        Some(WaveShape::Chirp)
    } else {
        None
    }
}

fn parse_edit_action(s: &str) -> Option<EditAction> {
    let t = s.trim();
    if verb_eq(t, "trim") {
        Some(EditAction::Trim)
    } else if verb_eq(t, "cut") {
        Some(EditAction::Cut)
    } else if verb_eq(t, "silence") {
        Some(EditAction::Silence)
    } else if verb_eq(t, "fade_in") || verb_eq(t, "fadein") {
        Some(EditAction::FadeIn)
    } else if verb_eq(t, "fade_out") || verb_eq(t, "fadeout") {
        Some(EditAction::FadeOut)
    } else if verb_eq(t, "normalize") || verb_eq(t, "norm") {
        Some(EditAction::Normalize)
    } else if verb_eq(t, "gain_down") || verb_eq(t, "-3db") {
        Some(EditAction::GainDown)
    } else if verb_eq(t, "gain_up") || verb_eq(t, "+3db") {
        Some(EditAction::GainUp)
    } else if verb_eq(t, "reverse") || verb_eq(t, "rev") {
        Some(EditAction::Reverse)
    } else if verb_eq(t, "select_all") || verb_eq(t, "all") {
        Some(EditAction::SelectAll)
    } else if verb_eq(t, "clear_sel") || verb_eq(t, "clear") {
        Some(EditAction::ClearSel)
    } else {
        None
    }
}

fn parse_dsp_effect(s: &str) -> Option<DspEffect> {
    let t = s.trim();
    if verb_eq(t, "dc") || verb_eq(t, "dc_remove") || verb_eq(t, "dcremove") {
        Some(DspEffect::DcRemove)
    } else if verb_eq(t, "lowpass") || verb_eq(t, "low_pass") || verb_eq(t, "lp") || verb_eq(t, "lpf") {
        Some(DspEffect::LowPass)
    } else if verb_eq(t, "highpass") || verb_eq(t, "high_pass") || verb_eq(t, "hp") || verb_eq(t, "hpf") {
        Some(DspEffect::HighPass)
    } else if verb_eq(t, "echo") || verb_eq(t, "delay") {
        Some(DspEffect::Echo)
    } else if verb_eq(t, "softclip") || verb_eq(t, "soft_clip") || verb_eq(t, "clip") || verb_eq(t, "sat") {
        Some(DspEffect::SoftClip)
    } else if verb_eq(t, "invert") || verb_eq(t, "invert_phase") || verb_eq(t, "phase") {
        Some(DspEffect::InvertPhase)
    } else if verb_eq(t, "mono") || verb_eq(t, "mono_mix") {
        Some(DspEffect::MonoMix)
    } else if verb_eq(t, "widen") || verb_eq(t, "stereo_widen") || verb_eq(t, "wide") || verb_eq(t, "stereo") {
        Some(DspEffect::StereoWiden)
    } else {
        None
    }
}

fn handle_waveform_scroll(eng: &mut SoundLabEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let step = (eng.view_len() / 4).max(64) as isize;
    if verb_eq(s, "left") || verb_eq(s, "up") {
        eng.pan_view_frames(-step);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "down") {
        eng.pan_view_frames(step);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "start") || verb_eq(s, "home") || verb_eq(s, "top") {
        eng.view_start = 0;
        eng.clamp_view();
        eng.status_msg = String::from("Viewport at start");
        eng.status_ok = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "end") || verb_eq(s, "bottom") {
        eng.view_start = eng.clip.frames().saturating_sub(eng.view_len());
        eng.clamp_view();
        eng.status_msg = String::from("Viewport at end");
        eng.status_ok = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        eng.zoom_in(None);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        eng.zoom_out(None);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        eng.zoom_fit();
        return SemanticOutcome::Ok;
    }
    handle_minimap_adjust(eng, s)
}

fn handle_minimap_adjust(eng: &mut SoundLabEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim().trim_end_matches('%').trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = eng.clip.frames().max(1);
    let max_start = total.saturating_sub(eng.view_len());
    let cur_pct = if max_start == 0 {
        0
    } else {
        ((eng.view_start as u64 * 100) / max_start as u64) as i32
    };
    let Some(next_pct) = parse_adjust_delta(s, cur_pct, 10, 0, 100) else {
        return SemanticOutcome::Unsupported;
    };
    eng.view_start = ((max_start as u64 * next_pct as u64) / 100) as usize;
    eng.clamp_view();
    eng.status_msg = format!("Viewport position {}%", next_pct);
    eng.status_ok = true;
    SemanticOutcome::Ok
}

fn handle_zoom_arg(eng: &mut SoundLabEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "in") {
        eng.zoom_in(None);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        eng.zoom_out(None);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        eng.zoom_fit();
        return SemanticOutcome::Ok;
    }
    let Some(next) = parse_adjust_delta(s, eng.zoom_level as i32, 1, 0, 5) else {
        return SemanticOutcome::Unsupported;
    };
    eng.set_zoom_level(next as u8);
    SemanticOutcome::Ok
}

fn handle_file_scroll(eng: &mut SoundLabEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = eng.file_entries.len().saturating_sub(FILE_VISIBLE_ROWS);
    let next = if verb_eq(s, "up") {
        eng.file_scroll.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (eng.file_scroll + 1).min(max_s)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_s
    } else if let Some(v) = parse_adjust_delta(s, eng.file_scroll as i32, 1, 0, max_s as i32) {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    eng.file_scroll = next;
    eng.status_msg = format!("Files scroll {}/{}", eng.file_scroll, max_s);
    eng.status_ok = true;
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `SoundLabEngine`.
pub fn execute_command(eng: &mut SoundLabEngine, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "play") {
        if eng.clip.frames() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let a = args.trim();
        let want = if a.is_empty() || verb_eq(a, "toggle") {
            !eng.playing
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "start") {
            true
        } else if verb_eq(a, "off") || verb_eq(a, "pause") || a == "0" {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.clear_input_focus();
        if eng.playing != want {
            eng.toggle_play();
        }
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "play",
            "Transport",
            if eng.playing { "playing" } else { "paused" },
        );
        return (SemanticOutcome::Ok, SemanticEffect::SyncAudio);
    }

    if verb_eq(verb, "stop") {
        eng.clear_input_focus();
        eng.stop_playback();
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "stop", "Transport", "stopped");
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "loop") {
        let a = args.trim();
        let want = if a.is_empty() || verb_eq(a, "toggle") {
            !eng.loop_enabled
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            true
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.loop_enabled = want;
        eng.status_msg = String::from(if want { "Loop playback ON" } else { "Loop playback OFF" });
        eng.status_ok = true;
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "loop",
            "Loop Playback",
            if want { "on" } else { "off" },
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "seek") {
        let a = args.trim();
        if a.is_empty() || a.contains('-') || !eng.apply_waveform_spec(a) {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "seek", "Playhead", a);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "all") {
            if eng.clip.frames() == 0 {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            eng.select_all();
        } else if verb_eq(a, "clear") || verb_eq(a, "none") {
            eng.clear_selection();
        } else if a.contains('-') && eng.apply_waveform_spec(a) {
            // range selected
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "select", "Waveform", a);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "zoom") {
        let out = handle_zoom_arg(eng, args);
        if out == SemanticOutcome::Ok {
            eng.sem_log
                .log_cmd(0, LogActor::Agent, 0, "zoom", "Waveform", args.trim());
        }
        return (out, SemanticEffect::None);
    }

    if verb_eq(verb, "pan") {
        let out = handle_waveform_scroll(eng, args);
        if out == SemanticOutcome::Ok {
            eng.sem_log
                .log_cmd(0, LogActor::Agent, 0, "pan", "Waveform", args.trim());
        }
        return (out, SemanticEffect::None);
    }

    if verb_eq(verb, "edit") {
        let Some(act) = parse_edit_action(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if eng.clip.frames() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if matches!(act, EditAction::Cut | EditAction::ClearSel) && eng.selection_range().is_none()
        {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.clear_input_focus();
        eng.playing = false;
        eng.apply_edit(act);
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "edit",
            edit_action_semantic_label(act),
            &eng.status_msg.clone(),
        );
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "gain") {
        if eng.clip.frames() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let s = args.trim().trim_end_matches("dB").trim_end_matches("db").trim();
        let db_tenths = match s {
            "+3" | "3" => 30,
            "-3" => -30,
            "+6" | "6" => 60,
            "-6" => -60,
            _ => return (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
        eng.playing = false;
        eng.apply_gain_db_tenths(db_tenths);
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "gain", "Waveform", args.trim());
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "normalize") {
        if eng.clip.frames() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let s = args.trim().trim_end_matches("dB").trim_end_matches("db").trim();
        let target_tenths = match s {
            "" | "-1" | "-1.0" => -10,
            "-3" | "-3.0" => -30,
            "0" | "0.0" => 0,
            _ => return (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
        eng.playing = false;
        eng.normalize(target_tenths);
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "normalize", "Waveform", &eng.status_msg.clone());
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "fx") || verb_eq(verb, "dsp") {
        if eng.clip.frames() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let Some(fx) = parse_dsp_effect(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.clear_input_focus();
        eng.playing = false;
        eng.apply_dsp(fx);
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "fx", fx.label(), &eng.status_msg.clone());
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "synth.wave") {
        let Some(shape) = parse_wave_shape(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.synth.shape = shape;
        eng.status_msg = format!("Oscillator waveform: {}", shape.label());
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "synth.wave", shape.label(), "ok");
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "synth.freq") {
        let s = args.trim();
        let ok = if s.starts_with('+')
            || s.starts_with('-')
            || verb_eq(s, "inc")
            || verb_eq(s, "dec")
            || verb_eq(s, "min")
            || verb_eq(s, "max")
        {
            if let Some(next) =
                parse_adjust_delta(s, eng.synth.freq_hz as i32, 20, 55, 4000)
            {
                eng.set_freq_from_str(&format!("{}", next))
            } else {
                false
            }
        } else {
            eng.set_freq_from_str(s)
        };
        if !ok {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "synth.freq",
            "Frequency (Hz)",
            &format!("{} Hz", eng.synth.freq_hz),
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "synth.dur") {
        let s = args.trim();
        let ok = if s.starts_with('+')
            || s.starts_with('-')
            || verb_eq(s, "inc")
            || verb_eq(s, "dec")
            || verb_eq(s, "min")
            || verb_eq(s, "max")
        {
            if let Some(next) =
                parse_adjust_delta(s, eng.synth.duration_ms as i32, 250, 500, 6000)
            {
                eng.set_duration_from_str(&format!("{}ms", next))
            } else {
                false
            }
        } else {
            eng.set_duration_from_str(s)
        };
        if !ok {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "synth.dur",
            "Duration (s)",
            &format!("{}ms", eng.synth.duration_ms),
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "synth.amp") {
        let s = args.trim().trim_end_matches('%').trim();
        let ok = if s.starts_with('+')
            || s.starts_with('-')
            || verb_eq(s, "inc")
            || verb_eq(s, "dec")
            || verb_eq(s, "min")
            || verb_eq(s, "max")
        {
            if let Some(next) =
                parse_adjust_delta(s, eng.synth.amplitude_pct as i32, 5, 10, 100)
            {
                eng.set_amp_from_str(&format!("{}", next))
            } else {
                false
            }
        } else {
            eng.set_amp_from_str(s)
        };
        if !ok {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "synth.amp",
            "Amplitude (%)",
            &format!("{}%", eng.synth.amplitude_pct),
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "synth.rate") {
        let s = args.trim();
        let idx = match s {
            "0" | "22050" | "22k" | "22.05k" => Some(0),
            "1" | "44100" | "44.1k" | "44k" => Some(1),
            "2" | "48000" | "48k" => Some(2),
            _ => None,
        };
        let Some(i) = idx else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.synth.rate_index = i;
        eng.status_msg = format!("Synth rate: {} Hz", SAMPLE_RATES[i]);
        eng.status_ok = true;
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "synth.rate",
            "Sample Rate",
            &format!("{} Hz", SAMPLE_RATES[i]),
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "synth.generate") {
        eng.clear_input_focus();
        eng.generate_synth();
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "synth.generate",
            &eng.clip_name.clone(),
            "generated",
        );
        return (SemanticOutcome::Ok, SemanticEffect::StopAudioAndPersist);
    }

    if verb_eq(verb, "synth.mix") {
        eng.clear_input_focus();
        eng.playing = false;
        eng.mix_synth_over();
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "synth.mix",
            &eng.clip_name.clone(),
            "mixed",
        );
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "preset") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if idx >= PRESET_NAMES.len() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.clear_input_focus();
        eng.load_preset(idx);
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "preset", PRESET_NAMES[idx], "loaded");
        return (SemanticOutcome::Ok, SemanticEffect::StopAudioAndPersist);
    }

    if verb_eq(verb, "channels") {
        if eng.clip.channels != 2 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let a = args.trim();
        let want = if a.is_empty() || verb_eq(a, "toggle") {
            !eng.split_stereo
        } else if verb_eq(a, "split") {
            true
        } else if verb_eq(a, "merged") || verb_eq(a, "merge") {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.split_stereo = want;
        eng.status_msg = String::from(if want {
            "View: Split L / R channels"
        } else {
            "View: Merged stereo waveform"
        });
        eng.status_ok = true;
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "channels",
            "Split L/R Channels",
            if want { "split" } else { "merged" },
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistSession);
    }

    if verb_eq(verb, "undo") {
        if eng.undo_count() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.playing = false;
        eng.undo();
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "undo", "Audio", &eng.status_msg.clone());
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "redo") {
        if eng.redo_count() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.playing = false;
        eng.redo();
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "redo", "Audio", &eng.status_msg.clone());
        return (SemanticOutcome::Ok, SemanticEffect::StopAudio);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        let (tab, eff) = if verb_eq(a, "synth") {
            (SidebarTab::Synth, SemanticEffect::None)
        } else if verb_eq(a, "fx") || verb_eq(a, "info") || verb_eq(a, "fxinfo") {
            (SidebarTab::FxInfo, SemanticEffect::None)
        } else if verb_eq(a, "files") {
            (SidebarTab::Files, SemanticEffect::RefreshFiles)
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.clear_input_focus();
        eng.active_tab = tab;
        eng.status_msg = format!("Switched to {} tab", a);
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "tab", a, "switched");
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "files.dir") {
        let a = args.trim();
        let dir = if verb_eq(a, "home") || a == "/home" {
            BrowseDir::Home
        } else if verb_eq(a, "appdata") {
            BrowseDir::AppData
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.browse_dir = dir;
        eng.selected_file = None;
        eng.file_scroll = 0;
        eng.status_msg = format!("Browsing {}", dir.path());
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "files.dir", dir.path(), "browse");
        return (SemanticOutcome::Ok, SemanticEffect::RefreshFiles);
    }

    if verb_eq(verb, "files.scan") {
        eng.status_msg = format!("Scanning {}...", eng.browse_dir.path());
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "files.scan", eng.browse_dir.path(), "scan");
        return (SemanticOutcome::Ok, SemanticEffect::RefreshFiles);
    }

    if verb_eq(verb, "files.select") {
        let a = args.trim();
        let found = if let Ok(i) = a.parse::<usize>() {
            (i < eng.file_entries.len()).then_some(i)
        } else {
            let low = a.to_ascii_lowercase();
            eng.file_entries
                .iter()
                .position(|f| f.name.to_ascii_lowercase().contains(&low))
        };
        let Some(idx) = found else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.selected_file = Some(idx);
        let nm = eng.file_entries[idx].name.clone();
        eng.export_name = nm.clone();
        eng.status_msg = format!("Selected {nm}");
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "files.select", &nm, "selected");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "files.load") {
        let a = args.trim();
        if !a.is_empty() {
            let found = if let Ok(i) = a.parse::<usize>() {
                (i < eng.file_entries.len()).then_some(i)
            } else {
                let low = a.to_ascii_lowercase();
                eng.file_entries
                    .iter()
                    .position(|f| f.name.to_ascii_lowercase().contains(&low))
            };
            let Some(idx) = found else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            eng.selected_file = Some(idx);
        }
        if eng.selected_file.is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "files.load", "WAV", "requested");
        return (SemanticOutcome::Ok, SemanticEffect::LoadSelectedFile);
    }

    if verb_eq(verb, "files.delete") {
        if eng.selected_file.is_none() || eng.browse_dir != BrowseDir::AppData {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "files.delete", "WAV", "requested");
        return (SemanticOutcome::Ok, SemanticEffect::DeleteSelectedFile);
    }

    if verb_eq(verb, "export") || verb_eq(verb, "save") {
        if eng.clip.frames() == 0 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if let Some(name) = parse_kv_arg(args, "name") {
            if !eng.set_export_name_sanitized(name) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        } else if !args.trim().is_empty() {
            if !eng.set_export_name_sanitized(args.trim().trim_matches('"')) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        }
        let path = eng.formatted_export_path();
        eng.status_msg = format!("Saving {}...", path);
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "export", &path, "wav");
        return (SemanticOutcome::Ok, SemanticEffect::SaveWav);
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::from("Commands: ");
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        eng.status_msg = verbs;
        eng.status_ok = true;
        eng.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "help",
            "soundlab",
            &format!("{} commands", COMMANDS.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(eng);
        let msg = format!(
            "Schema v3: soundlab v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        eng.status_msg = msg.clone();
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "schema", "soundlab", &msg);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let summary = format_status_summary(eng);
        eng.status_msg = summary.clone();
        eng.status_ok = true;
        eng.sem_log
            .log_cmd(0, LogActor::Agent, 0, "status", "soundlab", &summary);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Pure host-testable semantic action handler returning outcome + target side effects.
pub fn handle_semantic_act_with_effects(
    eng: &mut SoundLabEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // --- Root Command/Action Controller (`NID_APP_CTL = 1`) ---
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(eng, cmd)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.status_msg = format_status_summary(eng);
                eng.status_ok = true;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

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
                    eng.status_msg = String::from(msg);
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
                    eng.status_msg = String::from(if eng.loop_enabled {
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
                    eng.status_msg = String::from("Loop playback ON");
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
                eng.status_msg = String::from("View: Split L / R channels");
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

    // --- Waveform Canvas & Overview Minimap Slider (always present) ---
    if node_id == ID_WAVEFORM {
        return match action {
            SemanticAction::Focus => {
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                eng.status_msg =
                    String::from("Waveform focused — Space Play, Left/Right Seek");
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
            SemanticAction::Scroll(arg) => {
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                (handle_waveform_scroll(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                (handle_zoom_arg(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Command(cmd) => {
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                if eng.apply_waveform_spec(cmd) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    execute_command(eng, cmd)
                }
            }
            SemanticAction::SetValue(spec) => {
                eng.clear_input_focus();
                eng.focused_semantic_id = Some(ID_WAVEFORM);
                if eng.apply_waveform_spec(spec) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    execute_command(eng, spec)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    if node_id == ID_MINIMAP {
        return match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_minimap_adjust(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) => {
                (handle_waveform_scroll(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Focus => {
                eng.focused_semantic_id = Some(ID_MINIMAP);
                (SemanticOutcome::Ok, SemanticEffect::None)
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
                    SemanticAction::Adjust(arg) => {
                        eng.clear_input_focus();
                        eng.focused_semantic_id = Some(node_id);
                        let Some(next) =
                            parse_adjust_delta(arg, eng.synth.freq_hz as i32, 20, 55, 4000)
                        else {
                            return (SemanticOutcome::Unsupported, SemanticEffect::None);
                        };
                        if eng.set_freq_from_str(&format!("{}", next)) {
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
                    SemanticAction::Adjust(arg) => {
                        eng.clear_input_focus();
                        eng.focused_semantic_id = Some(node_id);
                        let Some(next) = parse_adjust_delta(
                            arg,
                            eng.synth.duration_ms as i32,
                            250,
                            500,
                            6000,
                        ) else {
                            return (SemanticOutcome::Unsupported, SemanticEffect::None);
                        };
                        if eng.set_duration_from_str(&format!("{}ms", next)) {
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
                    SemanticAction::Adjust(arg) => {
                        eng.clear_input_focus();
                        eng.focused_semantic_id = Some(node_id);
                        let clean = arg.trim().trim_end_matches('%').trim();
                        let Some(next) = parse_adjust_delta(
                            clean,
                            eng.synth.amplitude_pct as i32,
                            5,
                            10,
                            100,
                        ) else {
                            return (SemanticOutcome::Unsupported, SemanticEffect::None);
                        };
                        if eng.set_amp_from_str(&format!("{}", next)) {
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
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    (handle_file_scroll(eng, arg), SemanticEffect::None)
                }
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
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, CAP_COMMAND,
        CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_SELECTED,
    };

    #[test]
    fn test_semantic_tree_valid_v3_across_all_tabs_and_states() {
        let mut eng = SoundLabEngine::new_demo();

        // Default state (Synth tab)
        let t_synth = build_semantic_tree(&eng);
        t_synth.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let ctl = t_synth.find(NID_APP_CTL).expect("NID_APP_CTL must exist");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "SoundLab Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(t_synth.find(ID_WAVEFORM).unwrap().role, Role::Canvas);
        assert_eq!(t_synth.find(ID_MINIMAP).unwrap().role, Role::Slider);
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
        t_fx.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_fx.find(ID_FX_TELEMETRY).unwrap().value.contains("22050Hz"));
        assert!(t_fx.find(ID_DSP_BASE).is_some());
        assert!(t_fx.find(ID_BTN_GENERATE).is_none());

        // Files tab (empty)
        eng.active_tab = SidebarTab::Files;
        let t_files_empty = build_semantic_tree(&eng);
        t_files_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_files_empty.find(ID_FILE_LIST).unwrap().role, Role::ScrollArea);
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
        t_files_full.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_files_full.find(ID_FILE_ROW_BASE).unwrap().label, "take_02.wav");
        assert_eq!(
            t_files_full.find(ID_FILE_ROW_BASE).unwrap().parent_id,
            ID_FILE_LIST
        );
        assert_ne!(
            t_files_full.find(ID_FILE_ROW_BASE + 1).unwrap().states & ST_SELECTED,
            0
        );

        // Mono preset + zoomed + playing state
        eng.active_tab = SidebarTab::Synth;
        eng.load_preset(1);
        eng.zoom_in(None);
        eng.toggle_play();
        let t_mono = build_semantic_tree(&eng);
        t_mono.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_mono.find(ID_BTN_PLAY_PAUSE).unwrap().label, "Pause");
        assert!(t_mono.find(ID_TRACK_INFO).unwrap().value.contains("Mono"));
    }

    #[test]
    fn test_semantic_act_all_eight_actions_and_not_found() {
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

        // SetValue & Adjust on Synth parameters (Frequency, Duration, Amplitude)
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FREQ_INPUT, SemanticAction::SetValue("880 Hz")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.freq_hz, 880);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FREQ_INPUT, SemanticAction::Adjust("+40")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.freq_hz, 920);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FREQ_INPUT, SemanticAction::SetValue("880 Hz")),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut eng, ID_DUR_INPUT, SemanticAction::SetValue("3.5s")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.duration_ms, 3500);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_DUR_INPUT, SemanticAction::Adjust("-500")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.duration_ms, 3000);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_DUR_INPUT, SemanticAction::SetValue("3.5s")),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut eng, ID_AMP_INPUT, SemanticAction::SetValue("65%")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.amplitude_pct, 65);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_AMP_INPUT, SemanticAction::Adjust("+10")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.amplitude_pct, 75);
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

        // Waveform Viewport SetValue (select range), Adjust (zoom), Scroll (pan), & Focus
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVEFORM, SemanticAction::SetValue("0.5s-1.5s")),
            SemanticOutcome::Ok
        );
        assert!(eng.selection_range().is_some());
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVEFORM, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_level, 2);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVEFORM, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, ID_MINIMAP, SemanticAction::Adjust("50%")),
            SemanticOutcome::Ok
        );
        assert!(eng.view_start > 0);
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

        // Switch to Files tab, Scroll file list, Focus & SetValue on Export Filename, Select file row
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

        eng.file_entries = (0..10)
            .map(|i| WavFileEntry {
                name: format!("master_v{i}.wav"),
                path: format!("/home/.appdata/soundlab/master_v{i}.wav"),
                size: 128_000,
            })
            .collect();
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FILE_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.file_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut eng, ID_FILE_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.selected_file, Some(1));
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
    fn test_app_ctl_commands_logger_and_schema_json() {
        let mut eng = SoundLabEngine::new_demo();
        assert!(eng.sem_log.entries().iter().any(|e| e.verb == "app.start"));

        // SetValue fallback + full Command suite on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::SetValue("play on")),
            SemanticOutcome::Ok
        );
        assert!(eng.playing);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("stop")),
            SemanticOutcome::Ok
        );
        assert!(!eng.playing);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("loop off")),
            SemanticOutcome::Ok
        );
        assert!(!eng.loop_enabled);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("seek 1.0s")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("select 0.25s-1.25s")
            ),
            SemanticOutcome::Ok
        );
        assert!(eng.selection_range().is_some());
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("zoom =2")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_level, 2);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("pan right")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("edit fade_in")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("gain +3")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("normalize -1")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("fx lowpass")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("fx echo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("edit trim")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("synth.wave saw")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.shape, WaveShape::Saw);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("synth.freq 660")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.freq_hz, 660);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("synth.dur 2.5s")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.duration_ms, 2500);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("synth.amp 80")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.amplitude_pct, 80);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("synth.rate 48000")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.synth.rate_index, 2);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("synth.generate")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.clip.sample_rate, 48_000);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("preset 0")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("channels merged")),
            SemanticOutcome::Ok
        );
        assert!(!eng.split_stereo);
        let (o_exp, e_exp) = handle_semantic_act_with_effects(
            &mut eng,
            NID_APP_CTL,
            SemanticAction::Command("export name=out_clip.wav"),
        );
        assert_eq!((o_exp, e_exp), (SemanticOutcome::Ok, SemanticEffect::SaveWav));
        assert_eq!(eng.export_name, "out_clip.wav");

        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Commands:"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("bogus_cmd")),
            SemanticOutcome::Unsupported
        );

        // dispatch_action_logged + bounded & redacted logger check
        let pre = build_semantic_tree(&eng);
        let mut outer = core::mem::replace(&mut eng.sem_log, SemanticLogger::new("soundlab"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            15,
            Some(SemanticAction::SetValue("fx highpass")),
            &mut outer,
            3000,
            Some(&pre),
            |nid, act| handle_semantic_act(&mut eng, nid, act),
        );
        merge_semantic_log(&mut outer, &eng.sem_log);
        eng.sem_log = outer;
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut eng.sem_log);

        // schema_json valid, <= 8 KiB, contains every command verb, matches checked-in file
        let fresh = SoundLabEngine::new_demo();
        let json = schema_json(&fresh);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json too large: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"soundlab\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&SoundLabEngine::new_demo())"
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
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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
        assert_eq!(t0.len(), 57);

        // Waveform seek via SetValue
        assert_eq!(
            handle_semantic_act(&mut eng, ID_WAVEFORM, SemanticAction::SetValue("1.25s")),
            SemanticOutcome::Ok
        );
        let t1 = build_semantic_tree(&eng);
        assert_ne!(t1.fingerprint(), fp0);
        assert!(t1.find(ID_TIMECODE).unwrap().value.contains("00:01.2"));

        // Switch to FX / Info tab via Invoke
        assert_eq!(
            handle_semantic_act(&mut eng, ID_TAB_FX_INFO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let t2 = build_semantic_tree(&eng);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t2.len(), 43);
        assert!(t2.find(ID_STATUS).unwrap().value.contains("FX / Info"));
    }
}
