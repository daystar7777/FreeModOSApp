//! Host unit tests & interop artifact verification for LoopStudio Pro.

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
    SCHEMA_JSON_MAX, ST_INTERACTIVE,
};
use studio_io::{decode_midi, decode_wav, encode_wav_stereo_i16, FsBackend, MemoryFs};

use crate::dsp::{
    apply_resonant_lowpass, apply_stereo_delay, render_bars, render_project, synth_clap,
    synth_hihat, synth_kick, synth_melodic_note, synth_perc, synth_snare, WaveTables,
};
use crate::io_ops;
use crate::layout::{build_layout, WIN_H, WIN_W};
use crate::model::{
    Adsr, BeatPreset, MasterFx, PlayMode, Project, StepLevel, SynthWave, ViewMode, NUM_PATTERNS,
    TRACK_BASS, TRACK_KICK, TRACK_LEAD, TRACK_PAD, TRACK_SNARE,
};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL, NID_ARR_BASE,
    NID_BPM_DEC, NID_BPM_INC, NID_BPM_SLIDER, NID_CLEAR_PAT, NID_DLY_FB_SLIDER, NID_DLY_MIX_INC,
    NID_DLY_MIX_SLIDER, NID_DLY_TOGGLE, NID_EXPORT_MIDI, NID_EXPORT_WAV, NID_FILENAME,
    NID_FILES_SCROLL, NID_GRID_DOC, NID_IMPORT_MIDI, NID_LOAD_PROJ, NID_LPF_CUT_DEC,
    NID_LPF_CUT_SLIDER, NID_LPF_RES_SLIDER, NID_LPF_TOGGLE, NID_MIXER_LIST, NID_PAT_BASE,
    NID_PLAY_MODE, NID_PLAY_STOP, NID_PRESET_BASE, NID_RAND_PAT, NID_REDO, NID_SAMPLE_RATE,
    NID_SAVE_PROJ, NID_SEL_PAN_INC, NID_SEL_VOL_DEC, NID_SEL_WAVE, NID_STATUS, NID_STEP_BASE,
    NID_SWING_INC, NID_SWING_SLIDER, NID_TAB_PIANO, NID_TAB_SEQ, NID_TRACK_MUTE_BASE,
    NID_TRACK_SEL_BASE, NID_TRACK_SOLO_BASE, NID_UNDO,
};

fn peak_i32(buf: &[i32]) -> i32 {
    buf.iter().map(|&s| s.abs()).max().unwrap_or(0)
}

#[test]
fn test_drum_and_melodic_dsp_synthesis_non_silent_peaks() {
    let wt = WaveTables::new();
    let sr = 22_050;

    // 5 drum synthesizers
    let kick = synth_kick(&wt, sr, 255);
    let snare = synth_snare(&wt, sr, 255, 42);
    let hat = synth_hihat(sr, 255, true, 99);
    let clap = synth_clap(sr, 255, 7);
    let perc = synth_perc(&wt, sr, 255);

    assert!(peak_i32(&kick) > 8_000, "Kick peak too weak: {}", peak_i32(&kick));
    assert!(peak_i32(&snare) > 5_000, "Snare peak too weak: {}", peak_i32(&snare));
    assert!(peak_i32(&hat) > 2_000, "Hi-Hat peak too weak: {}", peak_i32(&hat));
    assert!(peak_i32(&clap) > 3_000, "Clap peak too weak: {}", peak_i32(&clap));
    assert!(peak_i32(&perc) > 5_000, "Perc peak too weak: {}", peak_i32(&perc));

    // All 4 tonal oscillator waveforms across Bass, Lead, and polyphonic Chord Pad
    let adsr = Adsr { attack_ms: 6, decay_ms: 100, sustain_pct: 65, release_ms: 80 };
    for wave in SynthWave::ALL {
        let bass = synth_melodic_note(&wt, sr, TRACK_BASS, wave, adsr, 1 << 9, 240, 4000);
        let lead = synth_melodic_note(&wt, sr, TRACK_LEAD, wave, adsr, 1 << 16, 240, 4000);
        let chord = synth_melodic_note(&wt, sr, TRACK_PAD, wave, adsr, (1 << 9) | (1 << 12) | (1 << 16), 240, 6000);
        assert!(peak_i32(&bass) > 4_000, "Bass {:?} too quiet", wave);
        assert!(peak_i32(&lead) > 4_000, "Lead {:?} too quiet", wave);
        assert!(peak_i32(&chord) > 3_000, "Chord {:?} too quiet", wave);
    }
}

#[test]
fn test_lowpass_filter_and_stereo_feedback_delay_fx() {
    let sr = 22_050;
    // Generate bright alternating +/-16000 high-frequency signal (Nyquist/2)
    let mut left_hi: Vec<i32> = (0..1024).map(|i| if (i & 1) == 0 { 16_000 } else { -16_000 }).collect();
    let mut right_hi = left_hi.clone();
    apply_resonant_lowpass(&mut left_hi, &mut right_hi, sr, 20, 20);
    // Low cutoff must strongly attenuate high-frequency content
    let post_peak = peak_i32(&left_hi[128..]);
    assert!(post_peak < 4_000, "Lowpass failed to attenuate HF: peak={post_peak}");

    // Stereo feedback delay: impulse at start, silence afterward -> echoes must appear in tail!
    let step_samples = 1000;
    let mut dl = vec![0i32; step_samples * 8];
    let mut dr = vec![0i32; step_samples * 8];
    for i in 0..64 {
        dl[i] = 18_000;
        dr[i] = 12_000;
    }
    apply_stereo_delay(&mut dl, &mut dr, sr, step_samples, 50, 55);
    // Right delay tap at 2*step_samples, Left delay tap at 3*step_samples
    let echo_r = peak_i32(&dr[step_samples * 2..step_samples * 2 + 128]);
    let echo_l = peak_i32(&dl[step_samples * 3..step_samples * 3 + 128]);
    let ping_pong_tail = peak_i32(&dl[step_samples * 5..step_samples * 6]);
    assert!(echo_r > 2_000, "Right delay echo missing: {echo_r}");
    assert!(echo_l > 2_000, "Left delay echo missing: {echo_l}");
    assert!(ping_pong_tail > 500, "Feedback ping-pong tail missing: {ping_pong_tail}");
}

#[test]
fn test_wav_stereo_encode_decode_roundtrip_22k_and_44k() {
    let wt = WaveTables::new();
    for sr in [22_050u32, 44_100u32] {
        let mut proj = Project::new_default();
        proj.sample_rate = sr;
        let rendered = render_project(&proj, &wt, false);
        assert!(rendered.peak > 4_000, "Rendered beat peak too low at {sr} Hz: {}", rendered.peak);
        assert!(rendered.rms > 800, "Rendered beat RMS too low at {sr} Hz: {}", rendered.rms);

        let wav = encode_wav_stereo_i16(&rendered.left, &rendered.right, sr);
        assert!(wav.starts_with(b"RIFF"));
        assert_eq!(&wav[8..12], b"WAVE");

        let dec = decode_wav(&wav).expect("decode_wav must succeed");
        assert_eq!(dec.sample_rate, sr);
        assert_eq!(dec.channels, 2);
        assert_eq!(dec.samples_mono.len(), rendered.frames());
        let mono_peak = dec.samples_mono.iter().map(|&s| s.saturating_abs()).max().unwrap_or(0);
        assert!(mono_peak > 3_000, "Decoded WAV peak too low: {mono_peak}");
    }
}

#[test]
fn test_midi_smf_encode_decode_and_import_roundtrip() {
    let proj = Project::new_default();
    let midi_bytes = proj.export_midi_bytes(true); // full A-A-B-C song chain
    assert!(midi_bytes.starts_with(b"MThd"));
    let (bpm, ppq, notes) = decode_midi(&midi_bytes).expect("decode_midi must succeed");
    assert_eq!(bpm, 118);
    assert_eq!(ppq, 480);
    assert!(notes.len() >= 40, "Expected rich multi-track MIDI notes, got {}", notes.len());
    assert!(notes.iter().any(|n| n.channel == 9 && n.pitch == 36), "Missing GM Kick");
    assert!(notes.iter().any(|n| n.channel == 0), "Missing Sub Bass channel 0");
    assert!(notes.iter().any(|n| n.channel == 1), "Missing Synth Lead channel 1");
    assert!(notes.iter().any(|n| n.channel == 2), "Missing Chord Pad channel 2");

    // Import back into a cleared project and verify restoration
    let mut dest = Project::new_default();
    for p in 0..NUM_PATTERNS {
        dest.select_pattern(p);
        dest.clear_current_pattern();
    }
    dest.set_bpm(90);
    let imported = dest.import_midi_bytes(&midi_bytes).expect("MIDI import must succeed");
    assert_eq!(imported, notes.len());
    assert_eq!(dest.bpm, 118);
    assert_ne!(dest.patterns[0].steps[TRACK_KICK][0].level, StepLevel::Off);
    assert_ne!(dest.patterns[0].steps[TRACK_SNARE][4].level, StepLevel::Off);
    assert_ne!(dest.patterns[0].steps[TRACK_LEAD][0].notes_mask, 0);
    assert!(dest.patterns[0].steps[TRACK_PAD][0].notes_mask.count_ones() >= 3);
}

#[test]
fn test_all_four_curated_presets_render_rich_audio() {
    let wt = WaveTables::new();
    let expected = [
        (BeatPreset::Synthwave, 118u16),
        (BeatPreset::LoFi, 86u16),
        (BeatPreset::Techno, 128u16),
        (BeatPreset::Chiptune, 140u16),
    ];
    for (preset, expected_bpm) in expected {
        let mut proj = Project::new_default();
        proj.load_preset(preset);
        assert_eq!(proj.bpm, expected_bpm);
        for pat_idx in 0..NUM_PATTERNS {
            assert!(
                proj.patterns[pat_idx].active_step_count() >= 4,
                "Preset {:?} pattern {} has too few active steps",
                preset,
                pat_idx
            );
        }
        let rendered = render_project(&proj, &wt, false);
        assert!(
            rendered.peak > 4_000,
            "Preset {:?} rendered audio too quiet: peak={}",
            preset,
            rendered.peak
        );
        // Ensure multiple tracks produced measurable VU energy
        let mut active_tracks = 0usize;
        for tr in 0..8 {
            if rendered.step_vu.iter().any(|v| v[tr] > 5) {
                active_tracks += 1;
            }
        }
        assert!(active_tracks >= 5, "Preset {:?} only had {active_tracks} sounding tracks", preset);
    }
}

#[test]
fn test_loop_json_project_roundtrip() {
    let mut proj = Project::new_default();
    proj.load_preset(BeatPreset::Techno);
    proj.adjust_bpm(4);
    proj.adjust_swing(12);
    proj.set_arrangement_from_str("A-B-C-D");
    proj.toggle_mute(TRACK_SNARE);
    proj.adjust_track_pan(TRACK_LEAD, -25);
    proj.toggle_piano_note(TRACK_PAD, 5, 16);

    let json = proj.serialize_json();
    assert!(json.contains("\"loopstudio-project\""));

    let mut loaded = Project::new_default();
    loaded.deserialize_json(&json).expect("deserialize_json must succeed");
    assert_eq!(loaded.name, proj.name);
    assert_eq!(loaded.bpm, proj.bpm);
    assert_eq!(loaded.swing, proj.swing);
    assert_eq!(loaded.sample_rate, proj.sample_rate);
    assert_eq!(loaded.arrangement, proj.arrangement);
    assert_eq!(loaded.fx, proj.fx);
    assert_eq!(loaded.tracks, proj.tracks);
    assert_eq!(loaded.patterns, proj.patterns);
}

#[test]
fn test_mute_solo_pan_randomize_and_16_level_undo_redo() {
    let wt = WaveTables::new();
    let mut proj = Project::new_default();

    // Soloing Kick silences all other tracks in VU telemetry
    proj.toggle_solo(TRACK_KICK);
    let solo_rend = render_bars(&proj, &wt, &[0], MasterFx { filter_enabled: false, delay_enabled: false, ..MasterFx::default() });
    assert!(solo_rend.step_vu.iter().any(|v| v[TRACK_KICK] > 10));
    assert!(solo_rend.step_vu.iter().all(|v| v[TRACK_SNARE] == 0 && v[TRACK_LEAD] == 0));

    // Undo restores non-solo state
    assert!(proj.undo());
    assert!(!proj.tracks[TRACK_KICK].solo);
    assert!(proj.redo());
    assert!(proj.tracks[TRACK_KICK].solo);
    assert!(proj.undo());

    // Push 20 edits -> capped at 16-level Undo stack
    let base_bpm = proj.bpm;
    for _ in 0..20 {
        proj.adjust_bpm(1);
    }
    assert_eq!(proj.undo_len(), 16);
    assert_eq!(proj.bpm, base_bpm + 20);
    for _ in 0..16 {
        assert!(proj.undo());
    }
    assert_eq!(proj.bpm, base_bpm + 4);
    assert!(!proj.undo());

    // Clear & deterministic Randomize
    proj.clear_current_pattern();
    assert_eq!(proj.pattern().active_step_count(), 0);
    proj.randomize_current_pattern();
    assert!(proj.pattern().active_step_count() >= 14);
}

#[test]
fn test_semantic_tree_and_all_actions_with_memory_fs() {
    let wt = WaveTables::new();
    let l = build_layout();
    let mut fs = MemoryFs::new();
    let mut proj = Project::new_default();

    // Validate Sequencer tree v3: NID_APP_CTL, CAP_* bits, parents, <= MAX_NODES, in-bounds
    let seq_tree = build_semantic_tree(&proj, &l);
    seq_tree.assert_valid_v3(WIN_W, WIN_H);
    let ctl = seq_tree.find(NID_APP_CTL).expect("NID_APP_CTL");
    assert_eq!(ctl.role, Role::Command);
    assert_eq!(ctl.label, "LoopStudio Control");
    assert_ne!(ctl.states & CAP_COMMAND, 0);
    assert_ne!(ctl.states & CAP_SET_VALUE, 0);
    assert_eq!(seq_tree.find(NID_GRID_DOC).unwrap().role, Role::Canvas);
    assert_eq!(seq_tree.find(NID_STEP_BASE).unwrap().parent_id, NID_GRID_DOC);
    assert_eq!(seq_tree.find(NID_TRACK_SEL_BASE).unwrap().parent_id, NID_MIXER_LIST);
    assert_eq!(seq_tree.find(NID_BPM_SLIDER).unwrap().role, Role::Slider);
    assert_ne!(seq_tree.find(NID_BPM_SLIDER).unwrap().states & CAP_ADJUST, 0);
    assert_eq!(seq_tree.find(NID_FILES_SCROLL).unwrap().role, Role::ScrollArea);
    assert_ne!(seq_tree.find(NID_FILES_SCROLL).unwrap().states & CAP_SCROLL, 0);
    let interactive_cnt = seq_tree
        .nodes()
        .iter()
        .filter(|n| (n.states & ST_INTERACTIVE) != 0)
        .count();
    assert!(
        interactive_cnt >= 60,
        "Expected >= 60 interactive controls, found {interactive_cnt}"
    );

    // Switch to Piano Roll and validate tree v3 there too
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_TAB_PIANO, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.view_mode, ViewMode::PianoRoll);
    let piano_tree = build_semantic_tree(&proj, &l);
    piano_tree.assert_valid_v3(WIN_W, WIN_H);

    // Exercise transport, tempo, swing, pattern, arrangement, preset, track & FX actions
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_TAB_SEQ, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_PLAY_STOP, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(proj.playing);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_PLAY_MODE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.play_mode, PlayMode::Song);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_BPM_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.bpm, 123);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_BPM_DEC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.bpm, 118);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_SWING_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.swing, 5);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_PAT_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.active_pattern, 1);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_ARR_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_PRESET_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.bpm, 140);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_TRACK_SEL_BASE + TRACK_BASS as u32, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_TRACK_MUTE_BASE + TRACK_BASS as u32, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_TRACK_SOLO_BASE + TRACK_LEAD as u32, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_SEL_VOL_DEC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_SEL_PAN_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_SEL_WAVE, SemanticAction::SetValue("square")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_STEP_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_LPF_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_LPF_CUT_DEC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_DLY_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_DLY_MIX_INC, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_GRID_DOC, SemanticAction::SetValue("note 5 2 64")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_SAMPLE_RATE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_CLEAR_PAT, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_RAND_PAT, SemanticAction::Invoke), SemanticOutcome::Ok);

    // File I/O actions via semantic API on MemoryFs
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_PRESET_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_FILENAME, SemanticAction::SetValue("test_groove")), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_EXPORT_WAV, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_EXPORT_MIDI, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_SAVE_PROJ, SemanticAction::Invoke), SemanticOutcome::Ok);

    assert!(fs.read_file("/home/test_groove.wav", 64).is_ok());
    assert!(fs.read_file("/home/test_groove.mid", 64).is_ok());
    assert!(fs.read_file("/home/test_groove.loop.json", 64).is_ok());

    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_IMPORT_MIDI, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut proj, &wt, &mut fs, NID_LOAD_PROJ, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(proj.bpm, 118);

    // Verify io_ops direct export helpers as well
    let wav_path = io_ops::export_wav_to_fs(&mut proj, &wt, &mut fs).unwrap();
    assert_eq!(wav_path, "/home/test_groove.wav");
}

#[test]
fn test_generate_verified_interop_artifacts() {
    let wt = WaveTables::new();
    let mut proj = Project::new_default(); // Synthwave 118 BPM
    proj.play_mode = PlayMode::Pattern;
    proj.sample_rate = 22_050;

    let rendered = render_project(&proj, &wt, false);
    let wav_bytes = encode_wav_stereo_i16(&rendered.left, &rendered.right, rendered.sample_rate);
    let mid_bytes = proj.export_midi_bytes(true);
    let json_text = proj.serialize_json();

    let out_dir = std::path::Path::new("/tmp/fmos_interop_v05/loopstudio");
    std::fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v05/loopstudio");
    std::fs::write(out_dir.join("beat.wav"), &wav_bytes).expect("write beat.wav");
    std::fs::write(out_dir.join("beat.mid"), &mid_bytes).expect("write beat.mid");
    std::fs::write(out_dir.join("beat.loop.json"), json_text.as_bytes()).expect("write beat.loop.json");

    // Self-check artifacts round-trip
    let dec_wav = decode_wav(&wav_bytes).expect("valid wav");
    assert_eq!(dec_wav.channels, 2);
    assert_eq!(dec_wav.sample_rate, 22_050);
    let (bpm, ppq, notes) = decode_midi(&mid_bytes).expect("valid midi");
    assert_eq!(bpm, 118);
    assert_eq!(ppq, 480);
    assert!(!notes.is_empty());
    let mut probe = Project::new_default();
    probe.deserialize_json(&json_text).expect("valid loop.json");
}

#[test]
fn test_v3_commands_sliders_scroll_logger_and_schema_json_synced() {
    let wt = WaveTables::new();
    let l = build_layout();
    let mut fs = MemoryFs::new();
    let mut proj = Project::new_default();
    assert!(!proj.sem_log.is_empty());
    assert_eq!(proj.sem_log.entries()[0].verb, "app.start");

    // SetValue fallback on NID_APP_CTL
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::SetValue("bpm 132")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.bpm, 132);

    // Full DAW command coverage on NID_APP_CTL
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("transport play")),
        SemanticOutcome::Ok
    );
    assert!(proj.playing);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("transport stop")),
        SemanticOutcome::Ok
    );
    assert!(!proj.playing);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("mode song")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.play_mode, PlayMode::Song);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("view piano")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.view_mode, ViewMode::PianoRoll);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("view sequencer")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("swing 18")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.swing, 18);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("pattern B")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.active_pattern, 1);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("chain A-B-C-D")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.arrangement, [0, 1, 2, 3]);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("track bass mute vol=75 pan=-20")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.selected_track, TRACK_BASS);
    assert!(proj.tracks[TRACK_BASS].muted);
    assert_eq!(proj.tracks[TRACK_BASS].volume, 75);
    assert_eq!(proj.tracks[TRACK_BASS].pan, -20);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("wave triangle")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.tracks[TRACK_BASS].wave, SynthWave::Triangle);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("step 0 3 accent")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.pattern().steps[0][3].level, StepLevel::Accent);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("filter cutoff=60 res=40")),
        SemanticOutcome::Ok
    );
    assert_eq!((proj.fx.filter_cutoff, proj.fx.filter_res), (60, 40));
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("delay mix=42 fb=50")),
        SemanticOutcome::Ok
    );
    assert_eq!((proj.fx.delay_mix, proj.fx.delay_feedback), (42, 50));
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("samplerate 44100")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.sample_rate, 44_100);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("export.wav v3_beat")),
        SemanticOutcome::Ok
    );
    assert!(fs.read_file("/home/v3_beat.wav", 64).is_ok());
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("export.midi v3_beat")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("save v3_beat")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("files.refresh")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
        SemanticOutcome::Ok
    );
    assert!(proj.status.contains("Schema v3"));
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
        SemanticOutcome::Ok
    );

    // Adjust & Scroll on Sliders, Canvas, and Files ScrollArea
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_BPM_SLIDER, SemanticAction::Adjust("+8")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.bpm, 140);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_SWING_SLIDER, SemanticAction::Adjust("dec")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.swing, 13);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_LPF_CUT_SLIDER, SemanticAction::Adjust("=80%")),
        SemanticOutcome::Ok
    );
    assert_eq!(proj.fx.filter_cutoff, 80);
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_LPF_RES_SLIDER, SemanticAction::Adjust("+5")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_DLY_MIX_SLIDER, SemanticAction::Adjust("-4")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_DLY_FB_SLIDER, SemanticAction::Adjust("=35")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_GRID_DOC, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_FILES_SCROLL, SemanticAction::Scroll("bottom")),
        SemanticOutcome::Ok
    );

    // Unsupported & NotFound
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_APP_CTL, SemanticAction::Command("bad_cmd")),
        SemanticOutcome::Unsupported
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, NID_STATUS, SemanticAction::Invoke),
        SemanticOutcome::Unsupported
    );
    assert_eq!(
        handle_semantic_act(&mut proj, &wt, &mut fs, 999999, SemanticAction::Invoke),
        SemanticOutcome::NotFound
    );

    // Logged dispatch + bounded/redacted semantic logger contract
    let tree = build_semantic_tree(&proj, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);
    let mut logger = SemanticLogger::new("loopstudio");
    let out = dispatch_action_logged(
        NID_APP_CTL,
        19,
        Some(SemanticAction::SetValue("preset techno")),
        &mut logger,
        2000,
        Some(&tree),
        |nid, act| handle_semantic_act(&mut proj, &wt, &mut fs, nid, act),
    );
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(proj.bpm, 128);
    assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(logger.last().unwrap().target, "LoopStudio Control");
    assert_logger_bounded_and_redacted(&mut logger);
    assert_logger_bounded_and_redacted(&mut proj.sem_log);

    // Schema JSON bounded <= 8 KiB, valid JSON, synced with disk
    let fresh = Project::new_default();
    let json = schema_json(&fresh, &l);
    assert!(json.len() <= SCHEMA_JSON_MAX, "schema_json too large: {}", json.len());
    assert!(json.contains("\"app_id\":\"loopstudio\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(json.contains(&needle), "schema_json missing verb {}", cmd.verb);
    }
    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(disk, json, "checked-in semantic.schema.json must match schema_json(&Project::new_default(), &build_layout())");
}
