//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for LoopStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Exposes 85+ labeled interactive controls (strictly <= `MAX_NODES = 96`), unique non-zero IDs,
//! in-bounds window rects, and direct agentic control over transport, BPM/Swing, patterns A-D,
//! song arrangement, Sequencer & Piano Roll views, all 4 beat presets, per-track Mute/Solo/Select/
//! Vol/Pan/Wave, step toggles, Master Lowpass/Delay FX, WAV/MIDI export, MIDI import, and Save/Load.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{format, string::String};
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::dsp::WaveTables;
use crate::io_ops;
use crate::layout::{piano_cell_rect, step_pad_rect, Layout};
use crate::model::{
    format_pan, is_melodic_track, note_label, BeatPreset, PlayMode, Project, StepLevel, SynthWave,
    ViewMode, NUM_PATTERNS, NUM_PIANO_NOTES, NUM_STEPS, NUM_TRACKS, PATTERN_NAMES, PIANO_BASE_MIDI,
    TRACK_LEAD,
};

// ============================================================================
// Stable Semantic Node IDs (1..=u32::MAX, unique, total <= 96)
// ============================================================================

// Transport & File/Export Toolbar (10..=25)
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

// Pattern Bank, Arrangement, View Tabs, Presets & Filename (30..=44)
pub const NID_PAT_BASE: u32 = 30;    // 30..=33 (Pattern A..D)
pub const NID_ARR_BASE: u32 = 34;    // 34..=37 (Arrangement slots 1..4)
pub const NID_TAB_SEQ: u32 = 38;
pub const NID_TAB_PIANO: u32 = 39;
pub const NID_PRESET_BASE: u32 = 40; // 40..=43 (4 beat presets)
pub const NID_FILENAME: u32 = 44;

// Track Mixer Strip (50..=73: 8 tracks × Select/Mute/Solo)
pub const NID_TRACK_SEL_BASE: u32 = 50;  // 50..=57
pub const NID_TRACK_MUTE_BASE: u32 = 58; // 58..=65
pub const NID_TRACK_SOLO_BASE: u32 = 66; // 66..=73

// Active Track 16 Step Pads & Grid Document (80..=96)
pub const NID_STEP_BASE: u32 = 80; // 80..=95 (Steps 1..16 of selected track)
pub const NID_GRID_DOC: u32 = 96;

// Selected Track & Master DSP FX Controls (100..=114)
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

// Telemetry Readouts (120..=121)
pub const NID_SCOPE_PANEL: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Build the complete deterministic OS-Native `SemanticTree` for LoopStudio Pro (89 nodes <= 96).
pub fn build_semantic_tree(proj: &Project, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Transport & File/Export Toolbar (16 interactive controls)
    let play_lbl = if proj.playing { "Stop Playback" } else { "Play Groove" };
    let play_val = format!("{} BPM | Swing {}%", proj.bpm, proj.swing);
    tree.push(
        NID_PLAY_STOP,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | if proj.playing { ST_SELECTED } else { 0 },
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
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | if proj.play_mode == PlayMode::Song { ST_SELECTED } else { 0 },
        l.btn_mode,
        "Play Mode (Pattern/Song)",
        &mode_val,
    );
    tree.button(NID_BPM_DEC, l.btn_bpm_dec, "Decrease BPM", proj.bpm > 60, false);
    tree.button(NID_BPM_INC, l.btn_bpm_inc, "Increase BPM", proj.bpm < 200, false);
    tree.button(NID_SWING_DEC, l.btn_swg_dec, "Decrease Swing", proj.swing > 0, false);
    tree.button(NID_SWING_INC, l.btn_swg_inc, "Increase Swing", proj.swing < 50, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", proj.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", proj.redo_len() > 0, false);
    tree.button(NID_CLEAR_PAT, l.btn_clear, "Clear Pattern", true, false);
    tree.button(NID_RAND_PAT, l.btn_rand, "Randomize Pattern", true, false);
    let sr_val = format!("{} Hz", proj.sample_rate);
    tree.push(
        NID_SAMPLE_RATE,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_rate,
        "Toggle Sample Rate",
        &sr_val,
    );
    tree.button(NID_EXPORT_WAV, l.btn_exp_wav, "Export Stereo WAV", true, false);
    tree.button(NID_EXPORT_MIDI, l.btn_exp_mid, "Export MIDI (.mid)", true, false);
    tree.button(NID_IMPORT_MIDI, l.btn_imp_mid, "Import MIDI (.mid)", true, false);
    tree.button(NID_SAVE_PROJ, l.btn_save, "Save Project (.loop.json)", true, false);
    tree.button(NID_LOAD_PROJ, l.btn_load, "Load Project (.loop.json)", true, false);

    // 2. Pattern Bank, Arrangement Chain, View Tabs, Beat Presets & Filename (15 interactive controls)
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
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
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

    // 3. 8-Track Mixer Strip (24 interactive controls)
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
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if proj.selected_track == tr {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_TRACK_SEL_BASE + tr as u32,
            Role::Button,
            st,
            l.track_sel[tr],
            &sel_lbl,
            &sel_val,
        );
        let m_lbl = format!("Mute {}", tc.name);
        tree.checkbox(NID_TRACK_MUTE_BASE + tr as u32, l.track_mute[tr], &m_lbl, tc.muted, true);
        let s_lbl = format!("Solo {}", tc.name);
        tree.checkbox(NID_TRACK_SOLO_BASE + tr as u32, l.track_solo[tr], &s_lbl, tc.solo, true);
    }

    // 4. Active Track 16 Step Controls + Sequencer/PianoRoll Document (17 interactive controls)
    let active_tr = if proj.view_mode == ViewMode::PianoRoll && !is_melodic_track(proj.selected_track) {
        TRACK_LEAD
    } else {
        proj.selected_track
    };
    let pat = proj.pattern();
    for st_idx in 0..NUM_STEPS {
        let cell = pat.steps[active_tr][st_idx];
        let rect = match proj.view_mode {
            ViewMode::Sequencer => step_pad_rect(active_tr, st_idx),
            ViewMode::PianoRoll => {
                // Anchor on first active note in this column or C4 (semitone 12)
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
        let mut flags = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if cell.level != StepLevel::Off {
            flags |= ST_SELECTED;
        }
        tree.push(NID_STEP_BASE + st_idx as u32, Role::Button, flags, rect, &lbl, &val);
    }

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
    tree.document(
        NID_GRID_DOC,
        l.grid_panel,
        "Sequencer & Piano Roll Grid",
        &grid_val,
        !proj.filename_focused,
    );

    // 5. Selected Track Controls & Master DSP FX (15 interactive controls)
    let sel_tc = &proj.tracks[proj.selected_track];
    let wave_val = format!("{} ({})", sel_tc.wave.label(), sel_tc.name);
    tree.push(
        NID_SEL_WAVE,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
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
    tree.button(NID_LPF_CUT_INC, l.btn_cut_inc, "Filter Cutoff +", proj.fx.filter_cutoff < 100, false);
    tree.button(NID_LPF_RES_DEC, l.btn_res_dec, "Filter Resonance -", proj.fx.filter_res > 0, false);
    tree.button(NID_LPF_RES_INC, l.btn_res_inc, "Filter Resonance +", proj.fx.filter_res < 85, false);

    tree.checkbox(
        NID_DLY_TOGGLE,
        l.btn_dly_toggle,
        "Stereo Feedback Delay",
        proj.fx.delay_enabled,
        true,
    );
    tree.button(NID_DLY_MIX_DEC, l.btn_mix_dec, "Delay Mix -", proj.fx.delay_mix > 0, false);
    tree.button(NID_DLY_MIX_INC, l.btn_mix_inc, "Delay Mix +", proj.fx.delay_mix < 70, false);
    tree.button(NID_DLY_FB_DEC, l.btn_fb_dec, "Delay Feedback -", proj.fx.delay_feedback > 0, false);
    tree.button(NID_DLY_FB_INC, l.btn_fb_inc, "Delay Feedback +", proj.fx.delay_feedback < 75, false);

    // 6. Master Oscilloscope & Status Readouts (2 panels/labels)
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

/// Dispatch an incoming `SemanticAction` against `Project` and `FsBackend`.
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_BPM_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_bpm(5);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWING_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_swing(-5);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWING_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_swing(5);
                SemanticOutcome::Ok
            }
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
                let mut clean = String::new();
                for ch in val.chars() {
                    if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                        clean.push(ch);
                        if clean.len() >= 32 {
                            break;
                        }
                    }
                }
                if !clean.is_empty() {
                    proj.filename = clean;
                    proj.status = format!("Filename: {}", proj.filename);
                    proj.status_ok = true;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TRACK_SEL_BASE..NID_TRACK_SEL_BASE + NUM_TRACKS as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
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
                    let lvl = match val.trim().to_ascii_lowercase().as_str() {
                        "0" | "off" => StepLevel::Off,
                        "1" | "soft" => StepLevel::Soft,
                        "2" | "normal" | "on" => StepLevel::Normal,
                        "3" | "accent" => StepLevel::Accent,
                        _ => return SemanticOutcome::Unsupported,
                    };
                    proj.set_step_level(tr, st, lvl);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_GRID_DOC => match action {
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::SetValue(cmd) => execute_grid_command(proj, cmd),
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_CUT_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_filter_cutoff(8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_RES_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_filter_res(-8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LPF_RES_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_filter_res(8);
                SemanticOutcome::Ok
            }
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_MIX_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_delay_mix(8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_FB_DEC => match action {
            SemanticAction::Invoke => {
                proj.adjust_delay_feedback(-8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DLY_FB_INC => match action {
            SemanticAction::Invoke => {
                proj.adjust_delay_feedback(8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCOPE_PANEL | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

/// Direct text command parser for `NID_GRID_DOC` (`SetValue`):
/// - `"toggle <track> <step>"`
/// - `"step <track> <step> <0..3>"`
/// - `"note <track> <step> <midi_48..71>"`
/// - `"bpm <60..200>"`
/// - `"swing <0..50>"`
/// - `"chain <A-B-C-D>"`
fn execute_grid_command(proj: &mut Project, cmd: &str) -> SemanticOutcome {
    let mut parts = cmd.split_whitespace();
    let Some(op) = parts.next() else {
        return SemanticOutcome::Unsupported;
    };
    match op.to_ascii_lowercase().as_str() {
        "toggle" => {
            let Some(tr) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            let Some(st) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            if tr < NUM_TRACKS && st < NUM_STEPS {
                proj.cycle_step(tr, st);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        "step" => {
            let Some(tr) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            let Some(st) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            let Some(lv) = parts.next().and_then(|s| s.parse::<u8>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            if tr < NUM_TRACKS && st < NUM_STEPS {
                proj.set_step_level(tr, st, StepLevel::from_u8(lv));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        "note" => {
            let Some(tr) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            let Some(st) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            let Some(midi) = parts.next().and_then(|s| s.parse::<u8>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            if is_melodic_track(tr)
                && st < NUM_STEPS
                && midi >= PIANO_BASE_MIDI
                && (midi - PIANO_BASE_MIDI) < NUM_PIANO_NOTES as u8
            {
                proj.toggle_piano_note(tr, st, (midi - PIANO_BASE_MIDI) as usize);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        "bpm" => {
            if let Some(b) = parts.next().and_then(|s| s.parse::<u16>().ok()) {
                proj.set_bpm(b);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        "swing" => {
            if let Some(sw) = parts.next().and_then(|s| s.parse::<i32>().ok()) {
                let delta = sw - proj.swing as i32;
                proj.adjust_swing(delta);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        "chain" => {
            if let Some(c) = parts.next() {
                if proj.set_arrangement_from_str(c) {
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::Unsupported,
    }
}
