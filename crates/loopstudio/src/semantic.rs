//! OS-Native Semantic Control v3 tree builder, declarative command catalog,
//! and full 8-action `OP_SEMANTIC_ACT` dispatcher for LoopStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Exposes reserved `NID_APP_CTL` (`id=1`), `CAP_*` bits on every interactive control,
//! `Role::Canvas` (Sequencer/Piano Roll), `Role::Slider` (Tempo/Swing/LPF/Delay),
//! `Role::ScrollArea` (Files list) + `parent_id` links, and complete `COMMANDS`.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::dsp::WaveTables;
use crate::io_ops;
use crate::layout::{
    app_control_rect, piano_cell_rect, step_pad_rect, Layout, FILES_VISIBLE,
};
use crate::model::{
    format_pan, is_melodic_track, note_label, BeatPreset, PlayMode, Project, StepLevel, SynthWave,
    ViewMode, NUM_PATTERNS, NUM_PIANO_NOTES, NUM_STEPS, NUM_TRACKS, PATTERN_NAMES, PIANO_BASE_MIDI,
    TRACK_LEAD, TRACK_NAMES,
};

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
// ============================================================================

// Transport & File/Export Toolbar (10..=27)
pub const NID_PLAY_STOP: u32 = 10;
pub const NID_PLAY_MODE: u32 = 11;
pub const NID_BPM_DEC: u32 = 12;
pub const NID_BPM_INC: u32 = 13;
pub const NID_SWING_DEC: u32 = 14;
pub const NID_SWING_INC: u32 = 15;
pub const NID_UNDO: u32 = 16;
pub const NID_REDO: u32 = 17;
pub const NID_CLEAR_PAT: u32 = 18;
pub const NID_RAND_PAT: u32 = 19;
pub const NID_SAMPLE_RATE: u32 = 20;
pub const NID_EXPORT_WAV: u32 = 21;
pub const NID_EXPORT_MIDI: u32 = 22;
pub const NID_IMPORT_MIDI: u32 = 23;
pub const NID_SAVE_PROJ: u32 = 24;
pub const NID_LOAD_PROJ: u32 = 25;
pub const NID_BPM_SLIDER: u32 = 26;
pub const NID_SWING_SLIDER: u32 = 27;

// Pattern Bank, Arrangement, View Tabs, Presets & Filename (30..=44)
pub const NID_PAT_BASE: u32 = 30;    // 30..=33 (Pattern A..D)
pub const NID_ARR_BASE: u32 = 34;    // 34..=37 (Arrangement slots 1..4)
pub const NID_TAB_SEQ: u32 = 38;
pub const NID_TAB_PIANO: u32 = 39;
pub const NID_PRESET_BASE: u32 = 40; // 40..=43 (4 beat presets)
pub const NID_FILENAME: u32 = 44;

// Track Mixer Strip (49..=73: List container + 8 tracks × Select/Mute/Solo)
pub const NID_MIXER_LIST: u32 = 49;
pub const NID_TRACK_SEL_BASE: u32 = 50;  // 50..=57
pub const NID_TRACK_MUTE_BASE: u32 = 58; // 58..=65
pub const NID_TRACK_SOLO_BASE: u32 = 66; // 66..=73

// Active Track 16 Step Pads & Sequencer/PianoRoll Canvas (80..=96)
pub const NID_STEP_BASE: u32 = 80; // 80..=95 (Steps 1..16 of selected track, parent = NID_GRID_DOC)
pub const NID_GRID_DOC: u32 = 96;

// Selected Track & Master DSP FX Controls (100..=118)
pub const NID_SEL_WAVE: u32 = 100;
pub const NID_SEL_VOL_DEC: u32 = 101;
pub const NID_SEL_VOL_INC: u32 = 102;
pub const NID_SEL_PAN_DEC: u32 = 103;
pub const NID_SEL_PAN_INC: u32 = 104;

pub const NID_LPF_TOGGLE: u32 = 105;
pub const NID_LPF_CUT_DEC: u32 = 106;
pub const NID_LPF_CUT_INC: u32 = 107;
pub const NID_LPF_RES_DEC: u32 = 108;
pub const NID_LPF_RES_INC: u32 = 109;

pub const NID_DLY_TOGGLE: u32 = 110;
pub const NID_DLY_MIX_DEC: u32 = 111;
pub const NID_DLY_MIX_INC: u32 = 112;
pub const NID_DLY_FB_DEC: u32 = 113;
pub const NID_DLY_FB_INC: u32 = 114;

pub const NID_LPF_CUT_SLIDER: u32 = 115;
pub const NID_LPF_RES_SLIDER: u32 = 116;
pub const NID_DLY_MIX_SLIDER: u32 = 117;
pub const NID_DLY_FB_SLIDER: u32 = 118;

// Telemetry, Files ScrollArea & Status Readouts (120..=126)
pub const NID_SCOPE_PANEL: u32 = 120;
pub const NID_STATUS: u32 = 121;
pub const NID_FILES_SCROLL: u32 = 122;
pub const NID_REFRESH_FILES: u32 = 123;
pub const NID_FILE_ROW_BASE: u32 = 124; // 124..=126 (up to FILES_VISIBLE rows, parent = NID_FILES_SCROLL)

/// Complete declarative Semantic Control v3 command surface for LoopStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "transport",
        args: "<play|stop|toggle>",
        summary: "Start, stop, or toggle DAW audio playback",
    },
    CommandSpec {
        verb: "mode",
        args: "<pattern|song|toggle>",
        summary: "Switch Pattern or Song arrangement playback mode",
    },
    CommandSpec {
        verb: "view",
        args: "<sequencer|piano|toggle>",
        summary: "Switch 16-Step Sequencer or 2-Octave Piano Roll",
    },
    CommandSpec {
        verb: "bpm",
        args: "<60..200|+N|-N|=N|inc|dec>",
        summary: "Set or adjust master tempo in BPM",
    },
    CommandSpec {
        verb: "swing",
        args: "<0..50|+N|-N|=N|inc|dec>",
        summary: "Set or adjust groove swing percentage",
    },
    CommandSpec {
        verb: "pattern",
        args: "<A|B|C|D|clear|randomize>",
        summary: "Select, clear, or randomize pattern bank",
    },
    CommandSpec {
        verb: "chain",
        args: "<A-B-C-D>",
        summary: "Set 4-bar song pattern arrangement",
    },
    CommandSpec {
        verb: "preset",
        args: "<synthwave|lofi|techno|chiptune|0..3>",
        summary: "Load curated multi-track beat preset",
    },
    CommandSpec {
        verb: "track",
        args: "<0..7|name> [mute|solo|vol=N|pan=N]",
        summary: "Select track or adjust mute, solo, volume, and pan",
    },
    CommandSpec {
        verb: "wave",
        args: "<saw|square|triangle|sine|cycle>",
        summary: "Set synth oscillator waveform for active melodic track",
    },
    CommandSpec {
        verb: "step",
        args: "<track> <step> <off|soft|normal|accent|toggle>",
        summary: "Set or cycle sequencer step velocity",
    },
    CommandSpec {
        verb: "note",
        args: "<track> <step> <midi_48..71>",
        summary: "Toggle Piano Roll note on melodic track",
    },
    CommandSpec {
        verb: "filter",
        args: "<on|off|toggle|cutoff=N|res=N>",
        summary: "Control master resonant lowpass filter",
    },
    CommandSpec {
        verb: "delay",
        args: "<on|off|toggle|mix=N|fb=N>",
        summary: "Control master stereo feedback delay",
    },
    CommandSpec {
        verb: "samplerate",
        args: "<22050|44100|toggle>",
        summary: "Set audio DSP render sample rate",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last DAW edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "filename",
        args: "<stem>",
        summary: "Set project and export file stem",
    },
    CommandSpec {
        verb: "export.wav",
        args: "[stem]",
        summary: "Render and export 16-bit stereo PCM WAV",
    },
    CommandSpec {
        verb: "export.midi",
        args: "[stem]",
        summary: "Export Standard MIDI File (.mid)",
    },
    CommandSpec {
        verb: "import.midi",
        args: "[stem]",
        summary: "Import Standard MIDI File (.mid)",
    },
    CommandSpec {
        verb: "save",
        args: "[stem]",
        summary: "Save .loop.json project file",
    },
    CommandSpec {
        verb: "load",
        args: "[stem]",
        summary: "Load .loop.json project file",
    },
    CommandSpec {
        verb: "files.refresh",
        args: "",
        summary: "Rescan /home audio and project files",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available LoopStudio commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full DAW transport, mixer, and FX summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for LoopStudio Pro.
pub fn schema_json(proj: &Project, l: &Layout) -> String {
    let tree = build_semantic_tree(proj, l);
    format_schema_json("loopstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete deterministic OS-Native Semantic Control v3 tree for LoopStudio Pro.
pub fn build_semantic_tree(proj: &Project, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {} BPM | Swg {}% | Pat {} | {} | {}",
        proj.name,
        proj.bpm,
        proj.swing,
        PATTERN_NAMES[proj.active_pattern],
        if proj.playing { "PLAY" } else { "STOP" },
        proj.tracks[proj.selected_track].name
    );
    tree.app_control(app_control_rect(), "LoopStudio Control", &ctl_summary);

    // 1. Transport, Tempo/Swing Sliders & File/Export Toolbar
    let play_lbl = if proj.playing { "Stop Playback" } else { "Play Groove" };
    let play_val = format!("{} BPM | Swing {}%", proj.bpm, proj.swing);
    tree.push(
        NID_PLAY_STOP,
        Role::Button,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_TOGGLE
            | if proj.playing { ST_SELECTED } else { 0 },
        l.btn_play,
        play_lbl,
        &play_val,
    );
    let mode_val = match proj.play_mode {
        PlayMode::Pattern => format!("Pattern {}", PATTERN_NAMES[proj.active_pattern]),
        PlayMode::Song => format!("Song {}", proj.arrangement_label()),
    };
    tree.push(
        NID_PLAY_MODE,
        Role::Button,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_TOGGLE
            | CAP_SET_VALUE
            | if proj.play_mode == PlayMode::Song { ST_SELECTED } else { 0 },
        l.btn_mode,
        "Play Mode (Pattern/Song)",
        &mode_val,
    );
    tree.button(NID_BPM_DEC, l.btn_bpm_dec, "Decrease BPM", proj.bpm > 60, false);
    let bpm_val = format!("{} BPM", proj.bpm);
    tree.slider(NID_BPM_SLIDER, l.bpm_pill, "Tempo (BPM)", &bpm_val, true, false);
    tree.button(NID_BPM_INC, l.btn_bpm_inc, "Increase BPM", proj.bpm < 200, false);

    tree.button(NID_SWING_DEC, l.btn_swg_dec, "Decrease Swing", proj.swing > 0, false);
    let swg_val = format!("{}%", proj.swing);
    tree.slider(NID_SWING_SLIDER, l.swg_pill, "Swing (%)", &swg_val, true, false);
    tree.button(NID_SWING_INC, l.btn_swg_inc, "Increase Swing", proj.swing < 50, false);

    tree.button(NID_UNDO, l.btn_undo, "Undo", proj.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", proj.redo_len() > 0, false);
    tree.button(NID_CLEAR_PAT, l.btn_clear, "Clear Pattern", true, false);
    tree.button(NID_RAND_PAT, l.btn_rand, "Randomize Pattern", true, false);
    let sr_val = format!("{} Hz", proj.sample_rate);
    tree.push(
        NID_SAMPLE_RATE,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE,
        l.btn_rate,
        "Toggle Sample Rate",
        &sr_val,
    );
    tree.button(NID_EXPORT_WAV, l.btn_exp_wav, "Export Stereo WAV", true, false);
    tree.button(NID_EXPORT_MIDI, l.btn_exp_mid, "Export MIDI (.mid)", true, false);
    tree.button(NID_IMPORT_MIDI, l.btn_imp_mid, "Import MIDI (.mid)", true, false);
    tree.button(NID_SAVE_PROJ, l.btn_save, "Save Project (.loop.json)", true, false);
    tree.button(NID_LOAD_PROJ, l.btn_load, "Load Project (.loop.json)", true, false);

    // 2. Pattern Bank, Arrangement Chain, View Tabs, Beat Presets & Filename
    for i in 0..NUM_PATTERNS {
        let lbl = format!("Pattern {}", PATTERN_NAMES[i]);
        tree.button(NID_PAT_BASE + i as u32, l.btn_pat[i], &lbl, true, proj.active_pattern == i);
    }
    for i in 0..4 {
        let pat_name = PATTERN_NAMES[(proj.arrangement[i] as usize) % NUM_PATTERNS];
        let lbl = format!("Arrangement Slot {}", i + 1);
        tree.push(
            NID_ARR_BASE + i as u32,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            l.btn_arr[i],
            &lbl,
            pat_name,
        );
    }
    tree.tab(
        NID_TAB_SEQ,
        l.tab_seq,
        "Sequencer View",
        proj.view_mode == ViewMode::Sequencer,
        false,
    );
    tree.tab(
        NID_TAB_PIANO,
        l.tab_piano,
        "Piano Roll View",
        proj.view_mode == ViewMode::PianoRoll,
        false,
    );
    for (i, &preset) in BeatPreset::ALL.iter().enumerate() {
        let lbl = format!("Preset: {}", preset.label());
        tree.button(
            NID_PRESET_BASE + i as u32,
            l.btn_preset[i],
            &lbl,
            true,
            proj.active_preset == Some(preset),
        );
    }
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Project Filename",
        &proj.filename,
        proj.filename_focused,
    );

    // 3. 8-Track Mixer List & Strip (parent = NID_MIXER_LIST)
    let mixer_val = format!("{} tracks | Sel: {}", NUM_TRACKS, proj.tracks[proj.selected_track].name);
    tree.list(NID_MIXER_LIST, l.mixer_panel, "Track Mixer", &mixer_val);

    for tr in 0..NUM_TRACKS {
        let tc = &proj.tracks[tr];
        let sel_lbl = format!("Select Track: {}", tc.name);
        let sel_val = format!(
            "Vol {}% | Pan {} | VU {}%{}",
            tc.volume,
            format_pan(tc.pan),
            proj.track_vu[tr],
            if is_melodic_track(tr) {
                format!(" | {}", tc.wave.short_label())
            } else {
                String::new()
            }
        );
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE;
        if proj.selected_track == tr {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_TRACK_SEL_BASE + tr as u32,
            NID_MIXER_LIST,
            Role::Button,
            st,
            l.track_sel[tr],
            &sel_lbl,
            &sel_val,
        );
        let m_lbl = format!("Mute {}", tc.name);
        tree.push_child(
            NID_TRACK_MUTE_BASE + tr as u32,
            NID_MIXER_LIST,
            Role::Checkbox,
            ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | CAP_TOGGLE
                | if tc.muted { app_semantic::ST_CHECKED } else { 0 },
            l.track_mute[tr],
            &m_lbl,
            "",
        );
        let s_lbl = format!("Solo {}", tc.name);
        tree.push_child(
            NID_TRACK_SOLO_BASE + tr as u32,
            NID_MIXER_LIST,
            Role::Checkbox,
            ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | CAP_TOGGLE
                | if tc.solo { app_semantic::ST_CHECKED } else { 0 },
            l.track_solo[tr],
            &s_lbl,
            "",
        );
    }

    // 4. Sequencer / PianoRoll Canvas (`Role::Canvas`) & 16 Step Controls (`parent_id = NID_GRID_DOC`)
    let active_tr = if proj.view_mode == ViewMode::PianoRoll && !is_melodic_track(proj.selected_track) {
        TRACK_LEAD
    } else {
        proj.selected_track
    };
    let pat = proj.pattern();
    let grid_val = format!(
        "Pat {} ({} steps) | Track: {} | View: {} | Step {}/16",
        PATTERN_NAMES[proj.active_pattern],
        pat.active_step_count(),
        proj.tracks[active_tr].name,
        match proj.view_mode {
            ViewMode::Sequencer => "Sequencer",
            ViewMode::PianoRoll => "PianoRoll C3-B4",
        },
        proj.current_step + 1
    );
    let mut grid_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_SET_VALUE;
    if !proj.filename_focused {
        grid_st |= ST_FOCUSED;
    }
    tree.push(
        NID_GRID_DOC,
        Role::Canvas,
        grid_st,
        l.grid_panel,
        "Sequencer & Piano Roll Grid",
        &grid_val,
    );

    for st_idx in 0..NUM_STEPS {
        let cell = pat.steps[active_tr][st_idx];
        let rect = match proj.view_mode {
            ViewMode::Sequencer => step_pad_rect(active_tr, st_idx),
            ViewMode::PianoRoll => {
                let semi = first_set_note(cell.notes_mask).unwrap_or(12);
                piano_cell_rect(st_idx, semi)
            }
        };
        let lbl = format!("Toggle {} Step {}", proj.tracks[active_tr].name, st_idx + 1);
        let val = if cell.level == StepLevel::Off {
            String::from("Off")
        } else if is_melodic_track(active_tr) {
            if let Some(semi) = first_set_note(cell.notes_mask) {
                format!("{} ({})", cell.level.label(), note_label(semi))
            } else {
                String::from(cell.level.label())
            }
        } else {
            String::from(cell.level.label())
        };
        let mut flags = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE | CAP_SET_VALUE;
        if cell.level != StepLevel::Off {
            flags |= ST_SELECTED;
        }
        tree.push_child(
            NID_STEP_BASE + st_idx as u32,
            NID_GRID_DOC,
            Role::Button,
            flags,
            rect,
            &lbl,
            &val,
        );
    }

    // 5. Selected Track Controls & Master DSP FX (with Sliders)
    let sel_tc = &proj.tracks[proj.selected_track];
    let wave_val = format!("{} ({})", sel_tc.wave.label(), sel_tc.name);
    tree.push(
        NID_SEL_WAVE,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SET_VALUE,
        l.btn_sel_wave,
        "Cycle Synth Waveform",
        &wave_val,
    );
    tree.button(NID_SEL_VOL_DEC, l.btn_sel_vol_dec, "Track Volume -", sel_tc.volume > 0, false);
    tree.button(NID_SEL_VOL_INC, l.btn_sel_vol_inc, "Track Volume +", sel_tc.volume < 100, false);
    tree.button(NID_SEL_PAN_DEC, l.btn_sel_pan_dec, "Track Pan Left", sel_tc.pan > -50, false);
    tree.button(NID_SEL_PAN_INC, l.btn_sel_pan_inc, "Track Pan Right", sel_tc.pan < 50, false);

    tree.checkbox(
        NID_LPF_TOGGLE,
        l.btn_lpf_toggle,
        "Resonant Lowpass Filter",
        proj.fx.filter_enabled,
        true,
    );
    tree.button(NID_LPF_CUT_DEC, l.btn_cut_dec, "Filter Cutoff -", proj.fx.filter_cutoff > 10, false);
    let cut_val = format!("{}%", proj.fx.filter_cutoff);
    tree.slider(NID_LPF_CUT_SLIDER, l.cut_pill, "Filter Cutoff", &cut_val, true, false);
    tree.button(NID_LPF_CUT_INC, l.btn_cut_inc, "Filter Cutoff +", proj.fx.filter_cutoff < 100, false);
    tree.button(NID_LPF_RES_DEC, l.btn_res_dec, "Filter Resonance -", proj.fx.filter_res > 0, false);
    let res_val = format!("{}%", proj.fx.filter_res);
    tree.slider(NID_LPF_RES_SLIDER, l.res_pill, "Filter Resonance", &res_val, true, false);
    tree.button(NID_LPF_RES_INC, l.btn_res_inc, "Filter Resonance +", proj.fx.filter_res < 85, false);

    tree.checkbox(
        NID_DLY_TOGGLE,
        l.btn_dly_toggle,
        "Stereo Feedback Delay",
        proj.fx.delay_enabled,
        true,
    );
    tree.button(NID_DLY_MIX_DEC, l.btn_mix_dec, "Delay Mix -", proj.fx.delay_mix > 0, false);
    let mix_val = format!("{}%", proj.fx.delay_mix);
    tree.slider(NID_DLY_MIX_SLIDER, l.mix_pill, "Delay Mix", &mix_val, true, false);
    tree.button(NID_DLY_MIX_INC, l.btn_mix_inc, "Delay Mix +", proj.fx.delay_mix < 70, false);
    tree.button(NID_DLY_FB_DEC, l.btn_fb_dec, "Delay Feedback -", proj.fx.delay_feedback > 0, false);
    let fb_val = format!("{}%", proj.fx.delay_feedback);
    tree.slider(NID_DLY_FB_SLIDER, l.fb_pill, "Delay Feedback", &fb_val, true, false);
    tree.button(NID_DLY_FB_INC, l.btn_fb_inc, "Delay Feedback +", proj.fx.delay_feedback < 75, false);

    // 6. Files Quick Panel (`Role::ScrollArea` + child rows)
    let files_val = format!("{} file(s) (offset {})", proj.home_files.len(), proj.file_scroll);
    tree.scrollarea(NID_FILES_SCROLL, l.files_card, "Home Audio Files", &files_val);
    tree.button(NID_REFRESH_FILES, l.btn_refresh_files, "Refresh Files", true, false);
    let vis_files = proj
        .home_files
        .len()
        .saturating_sub(proj.file_scroll)
        .min(FILES_VISIBLE);
    for slot in 0..vis_files {
        let idx = proj.file_scroll + slot;
        let f = &proj.home_files[idx];
        let val = format!("{} B", f.size);
        tree.list_item_in(
            NID_FILE_ROW_BASE + slot as u32,
            NID_FILES_SCROLL,
            l.file_rows[slot],
            &f.name,
            &val,
            proj.selected_file == Some(idx),
        );
    }

    // 7. Master Oscilloscope & Status Readouts
    let scope_val = format!(
        "Peak {} | RMS {} | LPF {}%/{}% | DLY {}%/{}%",
        proj.master_peak,
        proj.master_rms,
        proj.fx.filter_cutoff,
        proj.fx.filter_res,
        proj.fx.delay_mix,
        proj.fx.delay_feedback
    );
    tree.panel(NID_SCOPE_PANEL, l.scope_card, "Master Oscilloscope & FX", &scope_val);
    tree.label_val(NID_STATUS, l.status_bar, "Status", &proj.status);

    tree
}

fn first_set_note(mask: u32) -> Option<usize> {
    if mask == 0 {
        return None;
    }
    for s in 0..NUM_PIANO_NOTES {
        if (mask & (1u32 << s)) != 0 {
            return Some(s);
        }
    }
    None
}

fn sanitize_stem_input(val: &str) -> String {
    let mut clean = String::new();
    for ch in val.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
            clean.push(ch);
            if clean.len() >= 32 {
                break;
            }
        }
    }
    clean
}

fn parse_track_token(tok: &str) -> Option<usize> {
    let t = tok.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < NUM_TRACKS).then_some(idx);
    }
    let low = t.to_ascii_lowercase();
    for (i, name) in TRACK_NAMES.iter().enumerate() {
        let nlow = name.to_ascii_lowercase();
        if nlow == low || nlow.replace(' ', "") == low || nlow.replace('-', "") == low {
            return Some(i);
        }
    }
    match low.as_str() {
        "hat" | "hihat" => Some(2),
        "bass" | "sub" => Some(4),
        "lead" | "synth" => Some(5),
        "pad" | "chord" => Some(6),
        _ => None,
    }
}

fn parse_pattern_token(tok: &str) -> Option<usize> {
    match tok.trim().to_ascii_uppercase().as_str() {
        "A" | "0" => Some(0),
        "B" | "1" => Some(1),
        "C" | "2" => Some(2),
        "D" | "3" => Some(3),
        _ => None,
    }
}

fn parse_preset_token(tok: &str) -> Option<BeatPreset> {
    match tok.trim().to_ascii_lowercase().as_str() {
        "0" | "synthwave" | "synth" => Some(BeatPreset::Synthwave),
        "1" | "lofi" | "lo-fi" | "hiphop" => Some(BeatPreset::LoFi),
        "2" | "techno" | "berlin" => Some(BeatPreset::Techno),
        "3" | "chiptune" | "8bit" | "arcade" => Some(BeatPreset::Chiptune),
        _ => None,
    }
}

fn parse_step_level_token(tok: &str) -> Option<StepLevel> {
    match tok.trim().to_ascii_lowercase().as_str() {
        "0" | "off" => Some(StepLevel::Off),
        "1" | "soft" => Some(StepLevel::Soft),
        "2" | "normal" | "on" => Some(StepLevel::Normal),
        "3" | "accent" => Some(StepLevel::Accent),
        _ => None,
    }
}

fn handle_bpm_adjust(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().strip_suffix("bpm").or_else(|| raw.trim().strip_suffix("BPM")).unwrap_or(raw.trim()).trim();
    let Some(next) = parse_adjust_delta(clean, proj.bpm as i32, 5, 60, 200) else {
        return SemanticOutcome::Unsupported;
    };
    proj.set_bpm(next as u16);
    SemanticOutcome::Ok
}

fn handle_swing_adjust(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().strip_suffix('%').unwrap_or(raw.trim()).trim();
    let Some(next) = parse_adjust_delta(clean, proj.swing as i32, 5, 0, 50) else {
        return SemanticOutcome::Unsupported;
    };
    proj.set_swing(next as u8);
    SemanticOutcome::Ok
}

fn handle_lpf_cut_adjust(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().strip_suffix('%').unwrap_or(raw.trim()).trim();
    let Some(next) = parse_adjust_delta(clean, proj.fx.filter_cutoff as i32, 8, 10, 100) else {
        return SemanticOutcome::Unsupported;
    };
    proj.set_filter_cutoff(next as u8);
    SemanticOutcome::Ok
}

fn handle_lpf_res_adjust(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().strip_suffix('%').unwrap_or(raw.trim()).trim();
    let Some(next) = parse_adjust_delta(clean, proj.fx.filter_res as i32, 8, 0, 85) else {
        return SemanticOutcome::Unsupported;
    };
    proj.set_filter_res(next as u8);
    SemanticOutcome::Ok
}

fn handle_dly_mix_adjust(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().strip_suffix('%').unwrap_or(raw.trim()).trim();
    let Some(next) = parse_adjust_delta(clean, proj.fx.delay_mix as i32, 8, 0, 70) else {
        return SemanticOutcome::Unsupported;
    };
    proj.set_delay_mix(next as u8);
    SemanticOutcome::Ok
}

fn handle_dly_fb_adjust(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().strip_suffix('%').unwrap_or(raw.trim()).trim();
    let Some(next) = parse_adjust_delta(clean, proj.fx.delay_feedback as i32, 8, 0, 75) else {
        return SemanticOutcome::Unsupported;
    };
    proj.set_delay_feedback(next as u8);
    SemanticOutcome::Ok
}

fn handle_files_scroll(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = proj.home_files.len().saturating_sub(FILES_VISIBLE);
    if verb_eq(s, "up") {
        proj.file_scroll = proj.file_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        proj.file_scroll = (proj.file_scroll + 1).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        proj.file_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        proj.file_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, proj.file_scroll as i32, 1, 0, max_s as i32) {
        proj.file_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    proj.status = format!("Files scroll {}/{}", proj.file_scroll, max_s);
    proj.status_ok = true;
    SemanticOutcome::Ok
}

fn handle_grid_scroll(proj: &mut Project, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        proj.select_track(proj.selected_track.saturating_sub(1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        proj.select_track((proj.selected_track + 1).min(NUM_TRACKS - 1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        proj.select_pattern(proj.active_pattern.saturating_sub(1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        proj.select_pattern((proj.active_pattern + 1).min(NUM_PATTERNS - 1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") {
        proj.select_track(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") {
        proj.select_track(NUM_TRACKS - 1);
        return SemanticOutcome::Ok;
    }
    if let Some(next) = parse_adjust_delta(s, proj.selected_track as i32, 1, 0, (NUM_TRACKS - 1) as i32) {
        proj.select_track(next as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a full Semantic Control v3 command on `NID_APP_CTL` or `NID_GRID_DOC`.
pub fn execute_command<F: FsBackend>(
    proj: &mut Project,
    wt: &WaveTables,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "transport") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            proj.toggle_play();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "play") || verb_eq(a, "start") {
            if !proj.playing {
                proj.toggle_play();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "stop") || verb_eq(a, "pause") {
            proj.stop();
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "play") {
        if !proj.playing {
            proj.toggle_play();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "stop") {
        proj.stop();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mode") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            proj.toggle_play_mode();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "pattern") || verb_eq(a, "pat") {
            proj.play_mode = PlayMode::Pattern;
            proj.audio_dirty = true;
            proj.status = format!("Mode: Pattern {}", PATTERN_NAMES[proj.active_pattern]);
            proj.status_ok = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "song") {
            proj.play_mode = PlayMode::Song;
            proj.current_bar = 0;
            proj.audio_dirty = true;
            proj.status = format!("Mode: Song ({})", proj.arrangement_label());
            proj.status_ok = true;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "view") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            let next = match proj.view_mode {
                ViewMode::Sequencer => ViewMode::PianoRoll,
                ViewMode::PianoRoll => ViewMode::Sequencer,
            };
            proj.set_view_mode(next);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "sequencer") || verb_eq(a, "seq") {
            proj.set_view_mode(ViewMode::Sequencer);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "piano") || verb_eq(a, "pianoroll") || verb_eq(a, "roll") {
            proj.set_view_mode(ViewMode::PianoRoll);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "bpm") {
        return handle_bpm_adjust(proj, args);
    }

    if verb_eq(verb, "swing") {
        return handle_swing_adjust(proj, args);
    }

    if verb_eq(verb, "pattern") {
        let a = args.trim();
        if verb_eq(a, "clear") {
            proj.clear_current_pattern();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "randomize") || verb_eq(a, "rand") {
            proj.randomize_current_pattern();
            return SemanticOutcome::Ok;
        }
        if let Some(p) = parse_pattern_token(a) {
            proj.select_pattern(p);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "chain") {
        return if proj.set_arrangement_from_str(args.trim()) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "preset") {
        let Some(p) = parse_preset_token(args) else {
            return SemanticOutcome::Unsupported;
        };
        proj.load_preset(p);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "track") {
        let (first, rest) = parse_command_line(args);
        if first.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let Some(tr) = parse_track_token(first) else {
            return SemanticOutcome::Unsupported;
        };
        proj.select_track(tr);
        if rest.is_empty() {
            return SemanticOutcome::Ok;
        }
        let mut applied = false;
        if let Some(vol_s) = parse_kv_arg(rest, "vol").or_else(|| parse_kv_arg(rest, "volume")) {
            let clean = vol_s.strip_suffix('%').unwrap_or(vol_s);
            let Some(next) = parse_adjust_delta(clean, proj.tracks[tr].volume as i32, 10, 0, 100) else {
                return SemanticOutcome::Unsupported;
            };
            proj.set_track_volume(tr, next as u8);
            applied = true;
        }
        if let Some(pan_s) = parse_kv_arg(rest, "pan") {
            let next = if verb_eq(pan_s, "center") || verb_eq(pan_s, "c") {
                0
            } else {
                match parse_adjust_delta(pan_s, proj.tracks[tr].pan as i32, 10, -50, 50) {
                    Some(v) => v,
                    None => return SemanticOutcome::Unsupported,
                }
            };
            proj.set_track_pan(tr, next as i8);
            applied = true;
        }
        for tok in rest.split_whitespace() {
            if tok.contains('=') {
                continue;
            }
            if verb_eq(tok, "mute") {
                proj.toggle_mute(tr);
                applied = true;
            } else if verb_eq(tok, "solo") {
                proj.toggle_solo(tr);
                applied = true;
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        return if applied {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "wave") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") {
            proj.cycle_selected_wave();
            return SemanticOutcome::Ok;
        }
        let Some(w) = SynthWave::from_str(a) else {
            return SemanticOutcome::Unsupported;
        };
        let tr = if is_melodic_track(proj.selected_track) {
            proj.selected_track
        } else {
            TRACK_LEAD
        };
        proj.set_track_wave(tr, w);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "toggle") {
        let mut parts = args.split_whitespace();
        let Some(tr) = parts.next().and_then(parse_track_token) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(st) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        return if tr < NUM_TRACKS && st < NUM_STEPS {
            proj.cycle_step(tr, st);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "step") {
        let mut parts = args.split_whitespace();
        let Some(tr) = parts.next().and_then(parse_track_token) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(st) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        if tr >= NUM_TRACKS || st >= NUM_STEPS {
            return SemanticOutcome::Unsupported;
        }
        match parts.next() {
            None => {
                proj.cycle_step(tr, st);
                return SemanticOutcome::Ok;
            }
            Some(tok) if verb_eq(tok, "toggle") => {
                proj.cycle_step(tr, st);
                return SemanticOutcome::Ok;
            }
            Some(tok) => {
                let Some(lv) = parse_step_level_token(tok) else {
                    return SemanticOutcome::Unsupported;
                };
                proj.set_step_level(tr, st, lv);
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "note") {
        let mut parts = args.split_whitespace();
        let Some(tr) = parts.next().and_then(parse_track_token) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(st) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(midi) = parts.next().and_then(|s| s.parse::<u8>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        return if is_melodic_track(tr)
            && st < NUM_STEPS
            && midi >= PIANO_BASE_MIDI
            && (midi - PIANO_BASE_MIDI) < NUM_PIANO_NOTES as u8
        {
            proj.toggle_piano_note(tr, st, (midi - PIANO_BASE_MIDI) as usize);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "filter") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            proj.toggle_filter();
            return SemanticOutcome::Ok;
        }
        let mut applied = false;
        if let Some(cut) = parse_kv_arg(a, "cutoff") {
            if handle_lpf_cut_adjust(proj, cut) != SemanticOutcome::Ok {
                return SemanticOutcome::Unsupported;
            }
            applied = true;
        }
        if let Some(res) = parse_kv_arg(a, "res").or_else(|| parse_kv_arg(a, "resonance")) {
            if handle_lpf_res_adjust(proj, res) != SemanticOutcome::Ok {
                return SemanticOutcome::Unsupported;
            }
            applied = true;
        }
        for tok in a.split_whitespace() {
            if tok.contains('=') {
                continue;
            }
            if verb_eq(tok, "on") {
                if !proj.fx.filter_enabled {
                    proj.toggle_filter();
                }
                applied = true;
            } else if verb_eq(tok, "off") {
                if proj.fx.filter_enabled {
                    proj.toggle_filter();
                }
                applied = true;
            } else if verb_eq(tok, "toggle") {
                proj.toggle_filter();
                applied = true;
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        return if applied { SemanticOutcome::Ok } else { SemanticOutcome::Unsupported };
    }

    if verb_eq(verb, "delay") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            proj.toggle_delay();
            return SemanticOutcome::Ok;
        }
        let mut applied = false;
        if let Some(mix) = parse_kv_arg(a, "mix") {
            if handle_dly_mix_adjust(proj, mix) != SemanticOutcome::Ok {
                return SemanticOutcome::Unsupported;
            }
            applied = true;
        }
        if let Some(fb) = parse_kv_arg(a, "fb").or_else(|| parse_kv_arg(a, "feedback")) {
            if handle_dly_fb_adjust(proj, fb) != SemanticOutcome::Ok {
                return SemanticOutcome::Unsupported;
            }
            applied = true;
        }
        for tok in a.split_whitespace() {
            if tok.contains('=') {
                continue;
            }
            if verb_eq(tok, "on") {
                if !proj.fx.delay_enabled {
                    proj.toggle_delay();
                }
                applied = true;
            } else if verb_eq(tok, "off") {
                if proj.fx.delay_enabled {
                    proj.toggle_delay();
                }
                applied = true;
            } else if verb_eq(tok, "toggle") {
                proj.toggle_delay();
                applied = true;
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        return if applied { SemanticOutcome::Ok } else { SemanticOutcome::Unsupported };
    }

    if verb_eq(verb, "samplerate") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            proj.toggle_sample_rate();
            return SemanticOutcome::Ok;
        }
        if a == "22050" || verb_eq(a, "22k") {
            proj.sample_rate = 22_050;
            proj.audio_dirty = true;
            proj.status = String::from("Audio sample rate: 22050 Hz");
            proj.status_ok = true;
            return SemanticOutcome::Ok;
        }
        if a == "44100" || verb_eq(a, "44k") {
            proj.sample_rate = 44_100;
            proj.audio_dirty = true;
            proj.status = String::from("Audio sample rate: 44100 Hz");
            proj.status_ok = true;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "undo") {
        proj.undo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        proj.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filename") {
        let clean = sanitize_stem_input(args.trim());
        if clean.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        proj.filename = clean;
        proj.status = format!("Filename: {}", proj.filename);
        proj.status_ok = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.wav") {
        let stem = sanitize_stem_input(args.trim());
        if !stem.is_empty() {
            proj.filename = stem;
        }
        if let Err(e) = io_ops::export_wav_to_fs(proj, wt, fs) {
            proj.status = format!("WAV export failed: {}", e);
            proj.status_ok = false;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.midi") {
        let stem = sanitize_stem_input(args.trim());
        if !stem.is_empty() {
            proj.filename = stem;
        }
        if let Err(e) = io_ops::export_midi_to_fs(proj, fs) {
            proj.status = format!("MIDI export failed: {}", e);
            proj.status_ok = false;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "import.midi") {
        let stem = sanitize_stem_input(args.trim());
        if !stem.is_empty() {
            proj.filename = stem;
        }
        if let Err(e) = io_ops::import_midi_from_fs(proj, fs) {
            proj.status = format!("MIDI import failed: {}", e);
            proj.status_ok = false;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let stem = sanitize_stem_input(args.trim());
        if !stem.is_empty() {
            proj.filename = stem;
        }
        if let Err(e) = io_ops::save_project_to_fs(proj, fs) {
            proj.status = format!("Save failed: {}", e);
            proj.status_ok = false;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let stem = sanitize_stem_input(args.trim());
        if !stem.is_empty() {
            proj.filename = stem;
        }
        if let Err(e) = io_ops::load_project_from_fs(proj, fs) {
            proj.status = format!("Load failed: {}", e);
            proj.status_ok = false;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.refresh") {
        io_ops::refresh_files(proj, fs);
        proj.status = format!("Scanned {} file(s)", proj.home_files.len());
        proj.status_ok = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        proj.status = String::from(
            "Cmds: transport mode view bpm swing pattern chain preset track wave step note filter delay export.wav/midi save/load status",
        );
        proj.status_ok = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let l = crate::layout::build_layout();
        let js = schema_json(proj, &l);
        proj.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        proj.status_ok = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        proj.status = format!(
            "{} | {} BPM | Swg {}% | Pat {} ({} steps) | {} Hz | LPF:{} DLY:{}",
            proj.name,
            proj.bpm,
            proj.swing,
            PATTERN_NAMES[proj.active_pattern],
            proj.pattern().active_step_count(),
            proj.sample_rate,
            if proj.fx.filter_enabled { "ON" } else { "OFF" },
            if proj.fx.delay_enabled { "ON" } else { "OFF" }
        );
        proj.status_ok = true;
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `SemanticAction` (all 8 variants) against `Project` and `FsBackend`.
/// Compiles and runs identically in host unit tests and on bare-metal FreeModOS.
pub fn handle_semantic_act<F: FsBackend>(
    proj: &mut Project,
    wt: &WaveTables,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    if node_id != NID_FILENAME {
        proj.filename_focused = false;
    }

    // Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(proj, wt, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_PLAY_STOP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                proj.toggle_play();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLAY_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                proj.toggle_play_mode();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                let low = v.trim().to_ascii_lowercase();
                if low == "song" {
                    proj.play_mode = PlayMode::Song;
                    proj.audio_dirty = true;
                    SemanticOutcome::Ok
                } else if low == "pattern" || low == "pat" {
                    proj.play_mode = PlayMode::Pattern;
                    proj.audio_dirty = true;
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BPM_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_bpm(-5);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_bpm_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_BPM_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_bpm_adjust(proj, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BPM_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_bpm(5);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_bpm_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWING_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_swing(-5);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_swing_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWING_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_swing_adjust(proj, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWING_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_swing(5);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_swing_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                proj.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                proj.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_PAT => match action {
            SemanticAction::Invoke => {
                proj.clear_current_pattern();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RAND_PAT => match action {
            SemanticAction::Invoke => {
                proj.randomize_current_pattern();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAMPLE_RATE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                proj.toggle_sample_rate();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_WAV => match action {
            SemanticAction::Invoke => {
                if let Err(e) = io_ops::export_wav_to_fs(proj, wt, fs) {
                    proj.status = format!("WAV export failed: {}", e);
                    proj.status_ok = false;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_MIDI => match action {
            SemanticAction::Invoke => {
                if let Err(e) = io_ops::export_midi_to_fs(proj, fs) {
                    proj.status = format!("MIDI export failed: {}", e);
                    proj.status_ok = false;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IMPORT_MIDI => match action {
            SemanticAction::Invoke => {
                if let Err(e) = io_ops::import_midi_from_fs(proj, fs) {
                    proj.status = format!("MIDI import failed: {}", e);
                    proj.status_ok = false;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_PROJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = io_ops::save_project_to_fs(proj, fs) {
                    proj.status = format!("Save failed: {}", e);
                    proj.status_ok = false;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_PROJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = io_ops::load_project_from_fs(proj, fs) {
                    proj.status = format!("Load failed: {}", e);
                    proj.status_ok = false;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PAT_BASE..NID_PAT_BASE + NUM_PATTERNS as u32).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                proj.select_pattern((id - NID_PAT_BASE) as usize);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ARR_BASE..NID_ARR_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke => {
                proj.cycle_arrangement_slot((id - NID_ARR_BASE) as usize);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_SEQ => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                proj.set_view_mode(ViewMode::Sequencer);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_PIANO => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                proj.set_view_mode(ViewMode::PianoRoll);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                proj.load_preset(BeatPreset::from_idx((id - NID_PRESET_BASE) as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::Focus => {
                proj.filename_focused = true;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let clean = sanitize_stem_input(val);
                if !clean.is_empty() {
                    proj.filename = clean;
                    proj.status = format!("Filename: {}", proj.filename);
                    proj.status_ok = true;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_MIXER_LIST => match action {
            SemanticAction::Scroll(arg) => handle_grid_scroll(proj, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TRACK_SEL_BASE..NID_TRACK_SEL_BASE + NUM_TRACKS as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    proj.select_track((id - NID_TRACK_SEL_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_TRACK_MUTE_BASE..NID_TRACK_MUTE_BASE + NUM_TRACKS as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    proj.toggle_mute((id - NID_TRACK_MUTE_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_TRACK_SOLO_BASE..NID_TRACK_SOLO_BASE + NUM_TRACKS as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    proj.toggle_solo((id - NID_TRACK_SOLO_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_STEP_BASE..NID_STEP_BASE + NUM_STEPS as u32).contains(&id) => {
            let st = (id - NID_STEP_BASE) as usize;
            let tr = if proj.view_mode == ViewMode::PianoRoll && !is_melodic_track(proj.selected_track) {
                TRACK_LEAD
            } else {
                proj.selected_track
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    proj.cycle_step(tr, st);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(val) => {
                    let Some(lvl) = parse_step_level_token(val) else {
                        return SemanticOutcome::Unsupported;
                    };
                    proj.set_step_level(tr, st, lvl);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_GRID_DOC => match action {
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(proj, wt, fs, cmd)
            }
            SemanticAction::Scroll(arg) => handle_grid_scroll(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEL_WAVE => match action {
            SemanticAction::Invoke => {
                proj.cycle_selected_wave();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                if let Some(w) = SynthWave::from_str(val) {
                    let tr = if is_melodic_track(proj.selected_track) {
                        proj.selected_track
                    } else {
                        TRACK_LEAD
                    };
                    proj.set_track_wave(tr, w);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEL_VOL_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_track_volume(proj.selected_track, -10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEL_VOL_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_track_volume(proj.selected_track, 10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEL_PAN_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_track_pan(proj.selected_track, -10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEL_PAN_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_track_pan(proj.selected_track, 10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                proj.toggle_filter();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_CUT_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_filter_cutoff(-8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_lpf_cut_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_CUT_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_lpf_cut_adjust(proj, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_CUT_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_filter_cutoff(8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_lpf_cut_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_RES_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_filter_res(-8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_lpf_res_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_RES_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_lpf_res_adjust(proj, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_RES_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_filter_res(8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_lpf_res_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                proj.toggle_delay();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_MIX_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_delay_mix(-8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_dly_mix_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_MIX_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_dly_mix_adjust(proj, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_MIX_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_delay_mix(8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_dly_mix_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_FB_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_delay_feedback(-8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_dly_fb_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_FB_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_dly_fb_adjust(proj, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_FB_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_delay_feedback(8);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_dly_fb_adjust(proj, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILES_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_files_scroll(proj, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_REFRESH_FILES => match action {
            SemanticAction::Invoke => {
                io_ops::refresh_files(proj, fs);
                proj.status = format!("Scanned {} file(s)", proj.home_files.len());
                proj.status_ok = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + FILES_VISIBLE as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_files_scroll(proj, arg);
            }
            let slot = (id - NID_FILE_ROW_BASE) as usize;
            let idx = proj.file_scroll + slot;
            if idx >= proj.home_files.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    if let Err(e) = io_ops::open_listed_file(proj, idx, fs) {
                        proj.status = format!("Open failed: {}", e);
                        proj.status_ok = false;
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_SCOPE_PANEL | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
