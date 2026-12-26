//! ScoreStudio — OS-Native Semantic UI tree builder (`78` nodes, `75` interactive controls,
//! `<= 96` cap, strictly non-overlapping `Rect`s) and `OP_SEMANTIC_ACT` router.

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::layout::{self, FRET_BOARD_RECT, STAFF_PAPER_RECT, STATUS_RECT, THEORY_INFO_RECT};
use crate::model::{
    EntryTool, NoteDuration, ProgressionPreset, ScoreDoc, MAX_BPM, MIN_BPM, NUM_BARS, NUM_STEPS,
};
use crate::theory::{
    chord_guitar_voicing_low_to_high, format_voicing_tab, key_name, midi_note_name,
    scale_notes_string, ScaleKind, FIFTHS_MAJ_LABELS, FIFTHS_ORDER, MAX_MIDI, MIN_MIDI,
};

// Stable unique non-zero semantic node IDs
pub const NID_IMPORT_MID: u32 = 10;
pub const NID_EXPORT_MID: u32 = 11;
pub const NID_EXPORT_WAV: u32 = 12;
pub const NID_EXPORT_PDF: u32 = 13;
pub const NID_SAVE_JSON: u32 = 14;
pub const NID_LOAD_JSON: u32 = 15;
pub const NID_RELOAD_DEMO: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_TRANSPOSE_DOWN: u32 = 19;
pub const NID_TRANSPOSE_UP: u32 = 20;
pub const NID_STEP_PREV: u32 = 21;
pub const NID_PLAY_PAUSE: u32 = 22;
pub const NID_STEP_NEXT: u32 = 23;
pub const NID_BPM_DOWN: u32 = 24;
pub const NID_BPM_VAL: u32 = 25;
pub const NID_BPM_UP: u32 = 26;

pub const NID_DUR_BASE: u32 = 30;   // 30..=33 (Half, Qtr, 8th, Rest)
pub const NID_APPEND_NOTE: u32 = 34;
pub const NID_CLEAR_STEP: u32 = 35;
pub const NID_SCALE_BASE: u32 = 36; // 36..=40 (Major, NaturalMinor, Pentatonic, Dorian, Blues)
pub const NID_PROG_BASE: u32 = 42;  // 42..=45 (Pop, Jazz, Epic, Canon)

pub const NID_STAFF: u32 = 50;
pub const NID_CYCLE_CHORD: u32 = 51;
pub const NID_BAR_BASE: u32 = 52;   // 52..=55 (Bars 1..4)

pub const NID_KEY_BASE: u32 = 60;   // 60..=71 (12 Circle of Fifths keys)
pub const NID_THEORY_INFO: u32 = 72;

pub const NID_PIANO_BASE: u32 = 80; // 80..=104 (25 Piano keys C4..C6)

pub const NID_FRETBOARD: u32 = 110;
pub const NID_STATUS: u32 = 111;

/// Build the bounded (`78` nodes, `75` interactive controls, strictly non-overlapping)
/// OS-Native Semantic Tree for ScoreStudio.
pub fn build_semantic_tree(doc: &ScoreDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let flats = doc.flats();

    // 1. Top Toolbar (16 interactive + 1 label = 17 nodes)
    tree.button(NID_IMPORT_MID, layout::import_mid_rect(), "Import MIDI (/home/score.mid)", true, false);
    tree.button(NID_EXPORT_MID, layout::export_mid_rect(), "Export MIDI (/home/score.mid)", true, false);
    tree.button(NID_EXPORT_WAV, layout::export_wav_rect(), "Export 16-bit WAV (/home/score.wav)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export Sheet Music PDF (/home/score.pdf)", true, false);
    tree.button(NID_SAVE_JSON, layout::save_json_rect(), "Save Project (.score.json)", true, false);
    tree.button(NID_LOAD_JSON, layout::load_json_rect(), "Load Project (.score.json)", true, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Dawn Prelude Showcase", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_TRANSPOSE_DOWN, layout::transpose_down_rect(), "Transpose -1 Semitone", true, false);
    tree.button(NID_TRANSPOSE_UP, layout::transpose_up_rect(), "Transpose +1 Semitone", true, false);

    tree.button(NID_STEP_PREV, layout::step_prev_rect(), "Previous Beat Step", true, false);
    let play_lbl = if doc.playing {
        "Pause Score Playback (Space)"
    } else {
        "Play Score Preview (Space)"
    };
    tree.button(NID_PLAY_PAUSE, layout::play_pause_rect(), play_lbl, true, doc.playing);
    tree.button(NID_STEP_NEXT, layout::step_next_rect(), "Next Beat Step", true, false);

    tree.button(NID_BPM_DOWN, layout::bpm_down_rect(), "Decrease Tempo (-4 BPM)", doc.bpm > MIN_BPM, false);
    tree.label_val(NID_BPM_VAL, layout::bpm_val_rect(), "Tempo", &format!("{} BPM", doc.bpm));
    tree.button(NID_BPM_UP, layout::bpm_up_rect(), "Increase Tempo (+4 BPM)", doc.bpm < MAX_BPM, false);

    // 2. Theory & Progression Bar (15 interactive nodes)
    for (i, tool) in EntryTool::ALL.iter().copied().enumerate() {
        tree.button(
            NID_DUR_BASE + i as u32,
            layout::dur_rect(i),
            tool.name(),
            true,
            doc.entry_tool == tool,
        );
    }
    tree.button(NID_APPEND_NOTE, layout::append_note_rect(), "Append Note at Next Beat", true, false);
    tree.button(NID_CLEAR_STEP, layout::clear_step_rect(), "Clear Step to Rest", true, false);

    for (i, scale) in ScaleKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Scale: {}", scale.name());
        tree.button(
            NID_SCALE_BASE + i as u32,
            layout::scale_rect(i),
            &lbl,
            true,
            doc.scale == scale,
        );
    }

    for (i, preset) in ProgressionPreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Generate {}", preset.title());
        tree.button(
            NID_PROG_BASE + i as u32,
            layout::prog_rect(i),
            &lbl,
            true,
            doc.active_progression == Some(preset),
        );
    }

    // 3. Treble Staff Document + Bar Selectors + Chord Quality Cycle (6 interactive nodes)
    let staff_val = format!(
        "{} | {} {} {} BPM | Step {}/16: {} | Chords: {}",
        doc.title,
        key_name(doc.key_pc),
        doc.scale.name(),
        doc.bpm,
        doc.active_step() + 1,
        doc.describe_step(doc.active_step()),
        doc.chords_summary(),
    );
    tree.document(NID_STAFF, STAFF_PAPER_RECT, "Treble Staff Score Editor", &staff_val, true);
    let active_bar = doc.active_bar();
    tree.button(
        NID_CYCLE_CHORD,
        layout::cycle_chord_rect(),
        &format!("Cycle Bar {} Chord Quality", active_bar + 1),
        true,
        false,
    );
    for b in 0..NUM_BARS {
        let sym = doc.chords[b].symbol(flats);
        let lbl = format!("Bar {}: {}", b + 1, sym);
        tree.button(
            NID_BAR_BASE + b as u32,
            layout::bar_btn_rect(b),
            &lbl,
            true,
            active_bar == b,
        );
    }

    // 4. Circle of Fifths (12 interactive key buttons + 1 theory label = 13 nodes)
    for slot in 0..12 {
        let pc = FIFTHS_ORDER[slot];
        let lbl = format!("Key of {}", FIFTHS_MAJ_LABELS[slot]);
        tree.button(
            NID_KEY_BASE + slot as u32,
            layout::circle_key_rect(slot),
            &lbl,
            true,
            doc.key_pc == pc,
        );
    }
    let active_chord = doc.active_chord();
    let theory_val = format!(
        "{} {} [{}] | Bar {} {} ({})",
        key_name(doc.key_pc),
        doc.scale.name(),
        scale_notes_string(doc.key_pc, doc.scale),
        active_bar + 1,
        active_chord.symbol(flats),
        active_chord.tones_string(flats),
    );
    tree.label_val(NID_THEORY_INFO, THEORY_INFO_RECT, "Scale & Chord Theory", &theory_val);

    // 5. 2-Octave Piano Keyboard (25 non-overlapping interactive keys C4..C6)
    let active_pitch = doc.active_step_pitch();
    for midi in MIN_MIDI..=MAX_MIDI {
        let idx = (midi - MIN_MIDI) as u32;
        let lbl = format!("Piano Key {}", midi_note_name(midi, flats));
        tree.button(
            NID_PIANO_BASE + idx,
            layout::piano_key_semantic_rect(midi),
            &lbl,
            true,
            active_pitch == Some(midi),
        );
    }

    // 6. 6-String Guitar Fretboard & Status Bar (1 interactive document + 1 label)
    let voicing = chord_guitar_voicing_low_to_high(active_chord);
    let fret_val = format!(
        "E-A-D-G-B-E Frets 0-12 | {} {} | Chord {} ({})",
        key_name(doc.key_pc),
        doc.scale.name(),
        active_chord.symbol(flats),
        format_voicing_tab(voicing),
    );
    tree.document(NID_FRETBOARD, FRET_BOARD_RECT, "Guitar Fretboard Diagram", &fret_val, false);
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Route an OS-Native `OP_SEMANTIC_ACT` directly against `ScoreDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut ScoreDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_IMPORT_MID if is_click => {
            if let Err(e) = doc.import_midi_from_fs(fs) {
                doc.status = format!("MIDI import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MID if is_click => {
            if let Err(e) = doc.export_midi_to_fs(fs) {
                doc.status = format!("MIDI export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_WAV if is_click => {
            if let Err(e) = doc.export_wav_to_fs(fs) {
                doc.status = format!("WAV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_JSON if is_click => {
            if let Err(e) = doc.save_json_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_JSON if is_click => {
            if let Err(e) = doc.load_json_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_demo();
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_TRANSPOSE_DOWN if is_click => {
            doc.transpose(-1);
            SemanticOutcome::Ok
        }
        NID_TRANSPOSE_UP if is_click => {
            doc.transpose(1);
            SemanticOutcome::Ok
        }
        NID_STEP_PREV if is_click => {
            doc.step_prev();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_toggle => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        NID_STEP_NEXT if is_click => {
            doc.step_next();
            SemanticOutcome::Ok
        }
        NID_BPM_DOWN if is_click => {
            doc.adjust_bpm(-4);
            SemanticOutcome::Ok
        }
        NID_BPM_UP if is_click => {
            doc.adjust_bpm(4);
            SemanticOutcome::Ok
        }
        id if (NID_DUR_BASE..NID_DUR_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_DUR_BASE) as usize;
            doc.set_entry_tool(EntryTool::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_APPEND_NOTE if is_click => {
            doc.append_note();
            SemanticOutcome::Ok
        }
        NID_CLEAR_STEP if is_click => {
            doc.clear_current_step();
            SemanticOutcome::Ok
        }
        id if (NID_SCALE_BASE..NID_SCALE_BASE + 5).contains(&id) && is_click => {
            let idx = (id - NID_SCALE_BASE) as usize;
            doc.set_scale(ScaleKind::from_index(idx));
            SemanticOutcome::Ok
        }
        id if (NID_PROG_BASE..NID_PROG_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_PROG_BASE) as usize;
            doc.apply_progression(ProgressionPreset::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_CYCLE_CHORD if is_click => {
            let b = doc.active_bar();
            doc.cycle_bar_chord_quality(b);
            SemanticOutcome::Ok
        }
        id if (NID_BAR_BASE..NID_BAR_BASE + NUM_BARS as u32).contains(&id) && is_click => {
            let b = (id - NID_BAR_BASE) as usize;
            doc.select_bar(b);
            SemanticOutcome::Ok
        }
        id if (NID_KEY_BASE..NID_KEY_BASE + 12).contains(&id) && is_click => {
            let slot = (id - NID_KEY_BASE) as usize;
            doc.set_key(FIFTHS_ORDER[slot]);
            SemanticOutcome::Ok
        }
        id if (NID_PIANO_BASE..NID_PIANO_BASE + 25).contains(&id) && is_click => {
            let midi = MIN_MIDI + (id - NID_PIANO_BASE) as u8;
            doc.click_piano_key(midi);
            SemanticOutcome::Ok
        }
        NID_STAFF => match action {
            SemanticAction::Focus | SemanticAction::Select => SemanticOutcome::Ok,
            SemanticAction::Invoke => {
                doc.append_note();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                // Format: "step:midi[:dur]" or "step:rest" (e.g. "0:72:half", "4:rest")
                let mut parts = cmd.split(':');
                let Some(s_str) = parts.next() else {
                    return SemanticOutcome::Unsupported;
                };
                let Ok(step) = s_str.trim().parse::<usize>() else {
                    return SemanticOutcome::Unsupported;
                };
                if step >= NUM_STEPS {
                    return SemanticOutcome::Unsupported;
                }
                let Some(p_str) = parts.next() else {
                    return SemanticOutcome::Unsupported;
                };
                let p_trim = p_str.trim();
                if p_trim.eq_ignore_ascii_case("rest") {
                    doc.set_step_rest(step);
                    return SemanticOutcome::Ok;
                }
                let Ok(midi) = p_trim.parse::<u8>() else {
                    return SemanticOutcome::Unsupported;
                };
                let dur = parts
                    .next()
                    .map(|d| NoteDuration::from_json_id(d.trim()))
                    .unwrap_or(NoteDuration::Quarter);
                doc.set_step_note(step, midi, dur);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => SemanticOutcome::Unsupported,
        },
        NID_FRETBOARD => match action {
            SemanticAction::Focus | SemanticAction::Select => SemanticOutcome::Ok,
            SemanticAction::Invoke => {
                let b = doc.active_bar();
                doc.cycle_bar_chord_quality(b);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BPM_VAL | NID_THEORY_INFO | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
