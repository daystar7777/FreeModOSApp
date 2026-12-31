//! ScoreStudio — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! music notation, piano/fretboard theory & MIDI composition studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

#[cfg(target_os = "none")]
mod audio;
mod export;
mod layout;
mod model;
mod semantic;
mod synth;
mod theory;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = model::ScoreDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticAction,
        SemanticLogger, SemanticOutcome, MAX_NODES, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_midi, decode_wav, FsBackend, MemoryFs};

    use crate::export::{
        export_abc_text, export_midi_bytes, export_pdf_bytes, export_wav_bytes, import_midi_bytes,
        parse_score_json, serialize_score_json, MIDI_PPQ,
    };
    use crate::layout::{
        self, hit_fretboard, hit_piano_key, hit_staff_note, WIN_H, WIN_W,
    };
    use crate::model::{
        EntryTool, NoteDuration, ProgressionPreset, ScoreDoc, StepEvent, DEFAULT_ABC_PATH,
        DEFAULT_JSON_PATH, DEFAULT_MIDI_PATH, DEFAULT_PDF_PATH, DEFAULT_WAV_PATH, MAX_UNDO,
        NUM_BARS, NUM_STEPS,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APPEND_NOTE,
        NID_APP_CTL, NID_BAR_BASE, NID_BPM_DOWN, NID_BPM_UP, NID_BPM_VAL, NID_CLEAR_STEP,
        NID_CYCLE_CHORD, NID_DUR_BASE, NID_EXPORT_MID, NID_EXPORT_PDF, NID_EXPORT_WAV,
        NID_FRETBOARD, NID_IMPORT_MID, NID_KEY_BASE, NID_LOAD_JSON, NID_PIANO_BASE, NID_PLAY_PAUSE,
        NID_PROG_BASE, NID_REDO, NID_RELOAD_DEMO, NID_SAVE_JSON, NID_SCALE_BASE, NID_STAFF,
        NID_STEP_NEXT, NID_STEP_PREV, NID_TRANSPOSE_DOWN, NID_TRANSPOSE_UP, NID_UNDO,
    };
    use crate::synth::{midi_to_hz_rounded, render_note_preview, render_score_pcm, MIDI_HZ_Q16, SAMPLE_RATE, SINE_LUT};
    use crate::theory::{
        chord_guitar_voicing_low_to_high, circle_offset, diatonic_pos_and_accidental,
        format_voicing_tab, guitar_midi, is_in_scale, key_sig_accidentals, scale_mask,
        scale_notes_string, staff_diatonic_to_midi, ChordQuality, ChordSpec, ScaleKind,
        FIFTHS_ORDER, GUITAR_OPEN_MIDI, MAX_MIDI, MIN_MIDI,
    };

    #[test]
    fn showcase_initializes_dawn_prelude_paused_with_4_bars_and_c_g_am_f() {
        let doc = ScoreDoc::new();
        assert_eq!(doc.title, "Dawn Prelude");
        assert_eq!(doc.key_pc, 0, "must open in C");
        assert_eq!(doc.scale, ScaleKind::Major);
        assert_eq!(doc.bpm, 112);
        assert!(!doc.playing, "must open PAUSED on startup");
        assert_eq!(doc.selected_step, 0);
        assert_eq!(doc.chords_summary(), "C - G - Am - F");
        assert!(doc.note_count() >= 12, "Dawn Prelude must contain rich melodic phrase");

        // Verify mixed durations (Quarter, Eighth, Half) and Rests are all present
        let has_qtr = doc.steps.iter().any(|s| s.pitch.is_some() && s.duration == NoteDuration::Quarter);
        let has_8th = doc.steps.iter().any(|s| s.pitch.is_some() && s.duration == NoteDuration::Eighth);
        let has_half = doc.steps.iter().any(|s| s.pitch.is_some() && s.duration == NoteDuration::Half);
        let has_rest = doc.steps.iter().any(|s| s.pitch.is_none());
        assert!(has_qtr && has_8th && has_half && has_rest);

        // Every pitched note is strictly inside C4..=C6 and inside C Major
        for ev in doc.steps {
            if let Some(p) = ev.pitch {
                assert!((MIN_MIDI..=MAX_MIDI).contains(&p));
                assert!(is_in_scale(p, 0, ScaleKind::Major));
            }
        }
    }

    #[test]
    fn music_theory_12_keys_5_scales_circle_and_guitar_fretboard_calculations() {
        // 1. Verify all 5 scales across all 12 keys
        for key in 0..12u8 {
            for scale in ScaleKind::ALL {
                let mask = scale_mask(key, scale);
                assert_eq!(mask.count_ones() as usize, scale.intervals().len());
                assert!(is_in_scale(60 + key, key, scale), "tonic must be in scale");
                let names = scale_notes_string(key, scale);
                assert!(!names.is_empty());
            }
        }

        // Exact C Major, A Natural Minor, C Pentatonic, D Dorian, A Blues checks
        assert_eq!(scale_notes_string(0, ScaleKind::Major), "C D E F G A B");
        assert_eq!(scale_notes_string(9, ScaleKind::NaturalMinor), "A B C D E F G");
        assert_eq!(scale_notes_string(0, ScaleKind::Pentatonic), "C D E G A");
        assert_eq!(scale_notes_string(2, ScaleKind::Dorian), "D E F G A B C");
        assert_eq!(scale_notes_string(9, ScaleKind::Blues), "A C D D# E G");

        // Key signature sharps/flats checks
        assert_eq!(key_sig_accidentals(0, ScaleKind::Major), 0);
        assert_eq!(key_sig_accidentals(7, ScaleKind::Major), 1);  // G = 1#
        assert_eq!(key_sig_accidentals(5, ScaleKind::Major), -1); // F = 1b
        assert_eq!(key_sig_accidentals(3, ScaleKind::Major), -3); // Eb = 3b

        // 2. Guitar fretboard E-A-D-G-B-E tuning & frets 0..=12
        assert_eq!(GUITAR_OPEN_MIDI, [64, 59, 55, 50, 45, 40]); // e4, B3, G3, D3, A2, E2
        assert_eq!(guitar_midi(5, 0), 40);  // Low E open
        assert_eq!(guitar_midi(5, 12), 52); // Low E 12th fret = E3 (+12)
        assert_eq!(guitar_midi(0, 12), 76); // High e 12th fret = E5

        // Verify playable guitar chord voicings for C, G, Am, F & transposed barre chords
        let c_v = chord_guitar_voicing_low_to_high(ChordSpec::new(0, ChordQuality::Major));
        assert_eq!(format_voicing_tab(c_v), "x-3-2-0-1-0");
        let g_v = chord_guitar_voicing_low_to_high(ChordSpec::new(7, ChordQuality::Major));
        assert_eq!(format_voicing_tab(g_v), "3-2-0-0-0-3");
        let am_v = chord_guitar_voicing_low_to_high(ChordSpec::new(9, ChordQuality::Minor));
        assert_eq!(format_voicing_tab(am_v), "x-0-2-2-1-0");
        let f_v = chord_guitar_voicing_low_to_high(ChordSpec::new(5, ChordQuality::Major));
        assert_eq!(format_voicing_tab(f_v), "1-3-3-2-1-1");

        // Every root x quality voicing has >= 3 fretted/open notes within frets 0..=12
        for root in 0..12u8 {
            for qual in [
                ChordQuality::Major,
                ChordQuality::Minor,
                ChordQuality::Dom7,
                ChordQuality::Maj7,
                ChordQuality::Min7,
                ChordQuality::Dim,
            ] {
                let v = chord_guitar_voicing_low_to_high(ChordSpec::new(root, qual));
                let sounded: Vec<u8> = v.iter().flatten().copied().collect();
                assert!(sounded.len() >= 3, "voicing too sparse for root={root} qual={qual:?}");
                assert!(sounded.iter().all(|&f| f <= 12));
            }
        }

        // 3. Circle of Fifths covers all 12 pitch classes uniquely and symmetrically
        let pcs: BTreeSet<u8> = FIFTHS_ORDER.iter().copied().collect();
        assert_eq!(pcs.len(), 12);
        assert_eq!(circle_offset(0, 100), (0, -100));
        assert_eq!(circle_offset(3, 100), (100, 0));
        assert_eq!(circle_offset(6, 100), (0, 100));
        assert_eq!(circle_offset(9, 100), (-100, 0));

        // 4. Staff diatonic snapping respects key accidentals (G Major snaps F line -> F#)
        let f5_in_g = staff_diatonic_to_midi(10, 7, ScaleKind::Major);
        assert_eq!(f5_in_g, 78, "F5 line in G Major must snap to F#5 (78)");
        let (pos_c4, acc_c4) = diatonic_pos_and_accidental(60, false);
        assert_eq!((pos_c4, acc_c4), (0, 0));
        let (pos_c6, acc_c6) = diatonic_pos_and_accidental(84, false);
        assert_eq!((pos_c6, acc_c6), (14, 0));
    }

    #[test]
    fn all_4_chord_progression_generators_populate_harmony_and_melody_across_keys() {
        let mut doc = ScoreDoc::new();
        // Test in C (0) and G (7)
        for &key in &[0u8, 7u8] {
            doc.set_key(key);
            let mut melodies: Vec<[StepEvent; NUM_STEPS]> = Vec::new();
            for preset in ProgressionPreset::ALL {
                doc.apply_progression(preset);
                assert_eq!(doc.active_progression, Some(preset));
                assert!(doc.note_count() >= 10, "preset {:?} must populate melody", preset);
                for ev in doc.steps {
                    if let Some(p) = ev.pitch {
                        assert!((MIN_MIDI..=MAX_MIDI).contains(&p));
                    }
                }
                melodies.push(doc.steps);
            }
            // All 4 progression presets must produce distinct melodies
            for i in 0..melodies.len() {
                for j in (i + 1)..melodies.len() {
                    assert_ne!(melodies[i], melodies[j]);
                }
            }
        }

        // Verify exact chord symbols in C
        doc.set_key(0);
        doc.set_scale(ScaleKind::Major);
        doc.apply_progression(ProgressionPreset::Pop);
        assert_eq!(doc.chords_summary(), "C - G - Am - F");
        doc.apply_progression(ProgressionPreset::Jazz);
        assert_eq!(doc.chords_summary(), "Dm7 - G7 - Cmaj7 - Am7");
        doc.apply_progression(ProgressionPreset::Epic);
        assert_eq!(doc.chords_summary(), "Am - F - C - G");
        doc.apply_progression(ProgressionPreset::Canon);
        assert_eq!(doc.chords_summary(), "C - G - Am - Em");
    }

    #[test]
    fn note_editing_transpose_tempo_and_24_level_undo_redo() {
        let mut doc = ScoreDoc::new();
        let orig_steps = doc.steps;
        let orig_chords = doc.chords;

        // Transpose +2 semitones (C Major -> D Major) then -2 back
        doc.transpose(2);
        assert_eq!(doc.key_pc, 2);
        assert_eq!(doc.chords[0], ChordSpec::new(2, ChordQuality::Major));
        assert_eq!(doc.steps[0].pitch, Some(78)); // E5 -> F#5
        doc.transpose(-2);
        assert_eq!(doc.key_pc, 0);
        assert_eq!(doc.chords, orig_chords);
        assert_eq!(doc.steps, orig_steps);

        // Staff click, piano click, clear, append, tempo clamp
        doc.set_entry_tool(EntryTool::Half);
        doc.click_piano_key(72);
        assert_eq!(doc.steps[0], StepEvent::note(72, NoteDuration::Half));
        doc.clear_current_step();
        assert_eq!(doc.steps[0].pitch, None);
        doc.append_note();
        assert_eq!(doc.selected_step, 1);
        assert!(doc.steps[1].pitch.is_some());

        doc.set_bpm(300);
        assert_eq!(doc.bpm, 180);
        doc.set_bpm(20);
        assert_eq!(doc.bpm, 60);

        // Push > MAX_UNDO edits and verify 24-level undo/redo depth works cleanly
        let mut fresh = ScoreDoc::new();
        for i in 0..(MAX_UNDO + 6) {
            let p = MIN_MIDI + (i as u8 % 12);
            fresh.set_step_note(0, p, NoteDuration::Quarter);
        }
        let mut undone = 0usize;
        while fresh.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert!(!fresh.can_undo());
        let mut redone = 0usize;
        while fresh.redo() {
            redone += 1;
        }
        assert_eq!(redone, MAX_UNDO);
    }

    #[test]
    fn lossless_midi_roundtrip_via_studio_io_decode_midi() {
        let mut orig = ScoreDoc::new();
        orig.apply_progression(ProgressionPreset::Jazz);
        orig.set_bpm(126);
        orig.set_step_note(3, 84, NoteDuration::Eighth);
        orig.set_step_rest(5);

        let mid_bytes = export_midi_bytes(&orig);
        assert!(mid_bytes.starts_with(b"MThd"));

        // Verify direct studio_io::decode_midi validity
        let (bpm, ppq, notes) = decode_midi(&mid_bytes).expect("valid SMF");
        assert_eq!(bpm, 126);
        assert_eq!(ppq, MIDI_PPQ);
        assert!(notes.len() >= orig.note_count() + NUM_BARS * 3);

        // Import into a completely different document and verify exact lossless restoration
        let mut target = ScoreDoc::new();
        target.apply_progression(ProgressionPreset::Canon);
        target.set_bpm(72);
        let imported_count = import_midi_bytes(&mid_bytes, &mut target).expect("import ok");
        assert_eq!(imported_count, orig.note_count());
        assert_eq!(target.bpm, orig.bpm);
        assert_eq!(target.steps, orig.steps);
        assert_eq!(target.chords, orig.chords);

        // Also test via MemoryFs at /home/score.mid
        let mut fs = MemoryFs::new();
        orig.export_midi_to_fs(&mut fs).expect("write /home/score.mid");
        let mut from_fs = ScoreDoc::new();
        from_fs.set_bpm(80);
        from_fs.import_midi_from_fs(&fs).expect("read /home/score.mid");
        assert_eq!(from_fs.bpm, orig.bpm);
        assert_eq!(from_fs.steps, orig.steps);
        assert_eq!(from_fs.chords, orig.chords);
    }

    #[test]
    fn pure_integer_wav_synthesis_pdf_and_score_json_exports_via_memory_fs() {
        // 1. Verify integer LUT accuracy (A4 = 440 Hz, C4 = 262 Hz, sine symmetry)
        assert_eq!(midi_to_hz_rounded(69), 440);
        assert_eq!(midi_to_hz_rounded(60), 262);
        assert_eq!(MIDI_HZ_Q16[69], 28_835_840);
        assert_eq!(SINE_LUT[0], 0);
        assert_eq!(SINE_LUT[64], 32_767);
        assert_eq!(SINE_LUT[192], -32_767);

        let mut doc = ScoreDoc::new();
        let mut fs = MemoryFs::new();

        // 2. WAV synthesis round-trip via studio_io::decode_wav
        let preview = render_note_preview(69, Some(doc.chords[0]));
        assert!(preview.len() >= 4_000);
        assert!(preview.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0) > 8_000);

        let pcm = render_score_pcm(&doc);
        assert!(pcm.len() > SAMPLE_RATE as usize * 6);
        let wav_bytes = export_wav_bytes(&doc);
        let dec = decode_wav(&wav_bytes).expect("valid 16-bit PCM WAV");
        assert_eq!(dec.sample_rate, SAMPLE_RATE);
        assert_eq!(dec.channels, 1);
        assert_eq!(dec.samples_mono, pcm);
        let peak = dec.samples_mono.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak >= 12_000 && peak <= 32_767, "WAV peak out of range: {peak}");

        doc.export_wav_to_fs(&mut fs).expect("export /home/score.wav");
        assert_eq!(fs.read_file(DEFAULT_WAV_PATH, 4 * 1024 * 1024).unwrap(), wav_bytes);

        // 3. Printable A4 Sheet Music PDF 1.4 export
        let pdf_bytes = export_pdf_bytes(&doc);
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        assert!(pdf_bytes.len() > 1_200);
        doc.export_pdf_to_fs(&mut fs).expect("export /home/score.pdf");
        assert_eq!(fs.read_file(DEFAULT_PDF_PATH, 2 * 1024 * 1024).unwrap(), pdf_bytes);

        // 4. `.score.json` save & load lossless round-trip
        doc.set_key(7);
        doc.set_scale(ScaleKind::Dorian);
        doc.set_bpm(132);
        doc.set_step_note(2, 74, NoteDuration::Half);
        let json = serialize_score_json(&doc);
        let parsed = parse_score_json(&json).expect("valid .score.json");
        assert_eq!(parsed.title, doc.title);
        assert_eq!(parsed.key_pc, 7);
        assert_eq!(parsed.scale, ScaleKind::Dorian);
        assert_eq!(parsed.bpm, 132);
        assert_eq!(parsed.chords, doc.chords);
        assert_eq!(parsed.steps, doc.steps);

        doc.save_json_to_fs(&mut fs).expect("save /home/score.score.json");
        assert!(fs.read_file(DEFAULT_JSON_PATH, 256 * 1024).is_ok());
        let mut reloaded = ScoreDoc::new();
        reloaded.load_json_from_fs(&fs).expect("load /home/score.score.json");
        assert_eq!(reloaded.key_pc, 7);
        assert_eq!(reloaded.scale, ScaleKind::Dorian);
        assert_eq!(reloaded.bpm, 132);
        assert_eq!(reloaded.steps, doc.steps);
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_semantic_actions_mutate_state() {
        let mut doc = ScoreDoc::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        // Verify node bounds (`<= 96`, `35..=80` interactive controls)
        assert!(tree.len() <= MAX_NODES, "node count {} > {}", tree.len(), MAX_NODES);
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive_count),
            "interactive_count={interactive_count} must be in 35..=80"
        );

        // STRICT pairwise zero-overlap verification across ALL semantic nodes!
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let inter = nodes[i].rect.intersect(nodes[j].rect);
                assert!(
                    inter.is_empty(),
                    "OVERLAP between node {} ('{}' {:?}) and node {} ('{}' {:?}) -> {:?}",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect,
                    inter
                );
            }
        }

        // Hit-testing consistency for piano, staff, and fretboard
        let c4_r = layout::piano_key_semantic_rect(60);
        assert_eq!(hit_piano_key(c4_r.left + 4, c4_r.top + 4), Some(60));
        let cs4_r = layout::piano_key_semantic_rect(61);
        assert_eq!(hit_piano_key(cs4_r.left + 4, cs4_r.top + 4), Some(61));
        assert_eq!(hit_staff_note(layout::staff_x_for_step(5), layout::staff_y_for_diatonic(7)), Some((5, 7)));
        let (fx, fy) = layout::fret_dot_center(2, 5);
        assert_eq!(hit_fretboard(fx, fy), Some((2, 5)));

        // Exercise semantic actions end-to-end with MemoryFs
        let mut fs = MemoryFs::new();
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BPM_UP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.bpm, 116);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BPM_DOWN, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.bpm, 112);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TRANSPOSE_UP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.key_pc, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TRANSPOSE_DOWN, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.key_pc, 0);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_KEY_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.key_pc, 7); // G
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SCALE_BASE + 4, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.scale, ScaleKind::Blues);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PROG_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.active_progression, Some(ProgressionPreset::Jazz));

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUR_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.entry_tool, EntryTool::Half);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PIANO_BASE + 12, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.steps[0], StepEvent::note(72, NoteDuration::Half));

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_STEP_NEXT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_step, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_STEP_PREV, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_step, 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_STEP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.steps[0].pitch, None);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APPEND_NOTE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_step, 1);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BAR_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.active_bar(), 2);
        let q_before = doc.chords[2].quality;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_CHORD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_ne!(doc.chords[2].quality, q_before);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_STAFF, SemanticAction::SetValue("4:76:eighth")), SemanticOutcome::Ok);
        assert_eq!(doc.steps[4], StepEvent::note(76, NoteDuration::Eighth));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FRETBOARD, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.playing);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.playing);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Exports & round-trips via semantic actions
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MID, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_MID, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_WAV, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD_JSON, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_DEMO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.title, "Dawn Prelude");

        // Ensure all 4 output artifacts exist in MemoryFs
        assert!(fs.read_file(DEFAULT_MIDI_PATH, 256 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_WAV_PATH, 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_PDF_PATH, 2 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_JSON_PATH, 256 * 1024).is_ok());
    }

    #[test]
    fn staff_and_fretboard_direct_editing_playhead_and_timing() {
        let mut doc = ScoreDoc::new();
        // Switch to G Major so clicking F5 line (diatonic pos 10) snaps to F#5 (78)
        doc.set_key(7);
        doc.set_entry_tool(EntryTool::Eighth);
        doc.click_staff(3, 10, false);
        assert_eq!(doc.steps[3], StepEvent::note(78, NoteDuration::Eighth));

        // Right-click on staff turns step into Rest
        doc.click_staff(3, 10, true);
        assert_eq!(doc.steps[3].pitch, None);

        // Fretboard click on Low E open (MIDI 40 = E2) folds cleanly to E4 (64)
        doc.select_step(2);
        doc.set_entry_tool(EntryTool::Quarter);
        doc.click_fretboard(guitar_midi(5, 0));
        assert_eq!(doc.steps[2], StepEvent::note(64, NoteDuration::Quarter));

        // Playhead stepping wraps across all 16 beats and timing matches integer BPM
        doc.set_bpm(120);
        assert_eq!(doc.beat_interval_ns(), 500_000_000);
        assert_eq!(doc.step_playback(), None, "paused doc must not advance");
        doc.select_step(15);
        doc.toggle_play();
        assert!(doc.playing);
        let _ = doc.step_playback();
        assert_eq!(doc.playhead_step, 0, "playhead must wrap 15 -> 0");
    }

    #[test]
    fn malformed_midi_and_json_inputs_fail_gracefully_without_panicking() {
        let mut doc = ScoreDoc::new();
        assert!(import_midi_bytes(b"", &mut doc).is_err());
        assert!(import_midi_bytes(b"NOT_A_MIDI_FILE_1234", &mut doc).is_err());
        assert!(parse_score_json("").is_err());
        assert!(parse_score_json("{\"title\":\"missing steps\"}").is_err());
    }

    #[test]
    fn all_ui_hit_targets_piano_circle_and_controls_map_accurately() {
        // Verify all 12 Circle of Fifths slots hit cleanly at their centers
        for slot in 0..12 {
            let r = layout::circle_key_rect(slot);
            assert_eq!(
                layout::hit_ui((r.left + r.right) / 2, (r.top + r.bottom) / 2),
                Some(layout::UiTarget::CircleKey(slot))
            );
        }
        // Verify all 25 piano keys (15 white + 10 black) hit cleanly at their semantic centers
        for midi in MIN_MIDI..=MAX_MIDI {
            let r = layout::piano_key_semantic_rect(midi);
            assert_eq!(
                layout::hit_ui((r.left + r.right) / 2, (r.top + r.bottom) / 2),
                Some(layout::UiTarget::PianoKey(midi))
            );
        }
        // Verify all 5 scales, 4 progressions, 4 durations, 4 bars
        for i in 0..5 {
            let r = layout::scale_rect(i);
            assert_eq!(layout::hit_ui(r.left + 4, r.top + 4), Some(layout::UiTarget::Scale(i)));
        }
        for i in 0..4 {
            let r = layout::prog_rect(i);
            assert_eq!(layout::hit_ui(r.left + 4, r.top + 4), Some(layout::UiTarget::Progression(i)));
            let dr = layout::dur_rect(i);
            assert_eq!(layout::hit_ui(dr.left + 4, dr.top + 4), Some(layout::UiTarget::Duration(i)));
            let br = layout::bar_btn_rect(i);
            assert_eq!(layout::hit_ui(br.left + 4, br.top + 4), Some(layout::UiTarget::BarSelect(i)));
        }
    }

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i));
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_adjust_and_abc_export() {
        let mut doc = ScoreDoc::new();
        let mut fs = MemoryFs::new();

        // NID_APP_CTL Command & SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("tempo =128")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.bpm, 128);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BPM_VAL, SemanticAction::Adjust("+8")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.bpm, 136);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BPM_VAL, SemanticAction::SetValue("120 BPM")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.bpm, 120);

        // Staff Scroll & Adjust
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAFF, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_step, 1);
        let p_before = doc.steps[1].pitch.unwrap();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAFF, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.steps[1].pitch, Some(p_before + 2));

        // Fretboard Scroll switches bars
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FRETBOARD, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_bar(), 1);

        // Notation commands: key, scale, transpose, progression, note, chord, piano, fret, title, play/pause
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("key G")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.key_pc, 7);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("scale dorian")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scale, ScaleKind::Dorian);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("note step=0 pitch=C5 dur=half")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.steps[0], StepEvent::note(72, NoteDuration::Half));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("chord bar=2 root=D quality=min7")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.chords[1], ChordSpec::new(2, ChordQuality::Min7));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("title \"Nocturne No. 1\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.title, "Nocturne No. 1");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("play")),
            SemanticOutcome::Ok
        );
        assert!(doc.playing);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("pause")),
            SemanticOutcome::Ok
        );
        assert!(!doc.playing);

        // ABC export command & content verification
        let abc_preview = export_abc_text(&doc);
        assert!(abc_preview.starts_with("X:1\nT:Nocturne No. 1\n"));
        assert!(abc_preview.contains("K:Gdor\n"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export_abc")),
            SemanticOutcome::Ok
        );
        let abc_bytes = fs.read_file(DEFAULT_ABC_PATH, 64 * 1024).expect("score.abc written");
        assert_eq!(abc_bytes, abc_preview.as_bytes());

        // Help, schema, status
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("export_abc"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = ScoreDoc::new();
        let mut fs = MemoryFs::new();
        let mut logger = SemanticLogger::new("scorestudio");
        let tree = build_semantic_tree(&doc);

        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("tempo =132")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.bpm, 132);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "ScoreStudio Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = ScoreDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"scorestudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&ScoreDoc::new())"
        );
    }
}
