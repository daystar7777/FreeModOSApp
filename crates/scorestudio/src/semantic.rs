//! ScoreStudio — OS-Native Semantic Control v3 tree builder (`79` nodes, `77` interactive
//! controls, `<= 120` cap, strictly non-overlapping `Rect`s), command schema, and
//! `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE,
    CAP_SCROLL, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::layout::{self, FRET_BOARD_RECT, STAFF_PAPER_RECT, STATUS_RECT, THEORY_INFO_RECT};
use crate::model::{
    EntryTool, NoteDuration, ProgressionPreset, ScoreDoc, DEFAULT_ABC_PATH, DEFAULT_JSON_PATH,
    DEFAULT_MIDI_PATH, DEFAULT_PDF_PATH, DEFAULT_WAV_PATH, MAX_BPM, MIN_BPM, NUM_BARS, NUM_STEPS,
};
use crate::theory::{
    chord_guitar_voicing_low_to_high, format_voicing_tab, guitar_midi, key_name, midi_note_name,
    scale_notes_string, ChordQuality, ChordSpec, ScaleKind, FIFTHS_MAJ_LABELS, FIFTHS_ORDER,
    GUITAR_MAX_FRET, MAX_MIDI, MIN_MIDI,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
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

/// Complete declarative Semantic Control v3 command surface for ScoreStudio.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "play",
        args: "",
        summary: "Start score playback",
    },
    CommandSpec {
        verb: "pause",
        args: "",
        summary: "Pause score playback",
    },
    CommandSpec {
        verb: "toggle_play",
        args: "",
        summary: "Toggle playback play/pause",
    },
    CommandSpec {
        verb: "tempo",
        args: "<+N|-N|=N|60..180>",
        summary: "Set or adjust tempo BPM",
    },
    CommandSpec {
        verb: "key",
        args: "<C|G|D|A|E|B|F#|Db|Ab|Eb|Bb|F>",
        summary: "Set musical key signature",
    },
    CommandSpec {
        verb: "scale",
        args: "<major|minor|pent|dorian|blues>",
        summary: "Set active theory scale",
    },
    CommandSpec {
        verb: "transpose",
        args: "<+N|-N>",
        summary: "Transpose score by semitones",
    },
    CommandSpec {
        verb: "progression",
        args: "<pop|jazz|epic|canon>",
        summary: "Generate 4-bar chord & melody preset",
    },
    CommandSpec {
        verb: "tool",
        args: "<half|quarter|eighth|rest>",
        summary: "Select note entry duration tool",
    },
    CommandSpec {
        verb: "note",
        args: "step=<0..15> pitch=<60..84|C4..C6|rest> [dur=<half|qtr|8th>]",
        summary: "Set note or rest at beat step",
    },
    CommandSpec {
        verb: "append",
        args: "",
        summary: "Append harmonious note at next beat",
    },
    CommandSpec {
        verb: "clear_step",
        args: "[0..15]",
        summary: "Clear current or given step to rest",
    },
    CommandSpec {
        verb: "step",
        args: "<0..15|prev|next>",
        summary: "Select beat step on staff",
    },
    CommandSpec {
        verb: "bar",
        args: "<1..4>",
        summary: "Select bar 1..4",
    },
    CommandSpec {
        verb: "chord",
        args: "bar=<1..4> [root=<note>] [quality=<maj|min|dom7|maj7|min7|dim>|cycle]",
        summary: "Set or cycle bar chord",
    },
    CommandSpec {
        verb: "piano",
        args: "<60..84|C4..C6>",
        summary: "Enter pitch via piano key",
    },
    CommandSpec {
        verb: "fret",
        args: "string=<0..5> fret=<0..12>",
        summary: "Enter pitch from guitar fretboard",
    },
    CommandSpec {
        verb: "title",
        args: "<TEXT>",
        summary: "Rename score title",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "reload_demo",
        args: "",
        summary: "Reload Dawn Prelude showcase",
    },
    CommandSpec {
        verb: "import_midi",
        args: "",
        summary: "Import /home/score.mid",
    },
    CommandSpec {
        verb: "export_midi",
        args: "",
        summary: "Export /home/score.mid",
    },
    CommandSpec {
        verb: "export_abc",
        args: "",
        summary: "Export ABC notation (/home/score.abc)",
    },
    CommandSpec {
        verb: "export_wav",
        args: "",
        summary: "Export 16-bit WAV (/home/score.wav)",
    },
    CommandSpec {
        verb: "export_pdf",
        args: "",
        summary: "Export A4 PDF (/home/score.pdf)",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save /home/score.score.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load /home/score.score.json",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full score status summary",
    },
];

/// File I/O telemetry returned by `handle_semantic_act_with_io` for Bounded Semantic Log v1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticIoLog {
    pub verb: &'static str,
    pub path: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ScoreStudio.
pub fn schema_json(doc: &ScoreDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("scorestudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`79` nodes, `77` interactive controls, strictly non-overlapping)
/// OS-Native Semantic Control v3 Tree for ScoreStudio.
pub fn build_semantic_tree(doc: &ScoreDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let flats = doc.flats();

    // 0. Root App Command Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} {} | {} BPM | {} | Step {}/16",
        doc.title,
        key_name(doc.key_pc),
        doc.scale.short_label(),
        doc.bpm,
        if doc.playing { "Playing" } else { "Paused" },
        doc.active_step() + 1,
    );
    tree.app_control(
        layout::app_control_rect(),
        "ScoreStudio Control",
        &ctl_summary,
    );

    // 1. Top Toolbar (17 interactive controls including Tempo Slider)
    tree.button(
        NID_IMPORT_MID,
        layout::import_mid_rect(),
        "Import MIDI (/home/score.mid)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_MID,
        layout::export_mid_rect(),
        "Export MIDI (/home/score.mid)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_WAV,
        layout::export_wav_rect(),
        "Export 16-bit WAV (/home/score.wav)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PDF,
        layout::export_pdf_rect(),
        "Export Sheet Music PDF (/home/score.pdf)",
        true,
        false,
    );
    tree.button(
        NID_SAVE_JSON,
        layout::save_json_rect(),
        "Save Project (.score.json)",
        true,
        false,
    );
    tree.button(
        NID_LOAD_JSON,
        layout::load_json_rect(),
        "Load Project (.score.json)",
        true,
        false,
    );
    tree.button(
        NID_RELOAD_DEMO,
        layout::reload_demo_rect(),
        "Reload Dawn Prelude Showcase",
        true,
        false,
    );

    tree.button(
        NID_UNDO,
        layout::undo_rect(),
        "Undo (Ctrl+Z)",
        doc.can_undo(),
        false,
    );
    tree.button(
        NID_REDO,
        layout::redo_rect(),
        "Redo (Ctrl+Y)",
        doc.can_redo(),
        false,
    );
    tree.button(
        NID_TRANSPOSE_DOWN,
        layout::transpose_down_rect(),
        "Transpose -1 Semitone",
        true,
        false,
    );
    tree.button(
        NID_TRANSPOSE_UP,
        layout::transpose_up_rect(),
        "Transpose +1 Semitone",
        true,
        false,
    );

    tree.button(
        NID_STEP_PREV,
        layout::step_prev_rect(),
        "Previous Beat Step",
        true,
        false,
    );
    let play_lbl = if doc.playing {
        "Pause Score Playback (Space)"
    } else {
        "Play Score Preview (Space)"
    };
    let mut play_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if doc.playing {
        play_st |= ST_SELECTED;
    }
    tree.push(
        NID_PLAY_PAUSE,
        Role::Button,
        play_st,
        layout::play_pause_rect(),
        play_lbl,
        if doc.playing { "Playing" } else { "Paused" },
    );
    tree.button(
        NID_STEP_NEXT,
        layout::step_next_rect(),
        "Next Beat Step",
        true,
        false,
    );

    tree.button(
        NID_BPM_DOWN,
        layout::bpm_down_rect(),
        "Decrease Tempo (-4 BPM)",
        doc.bpm > MIN_BPM,
        false,
    );
    tree.slider(
        NID_BPM_VAL,
        layout::bpm_val_rect(),
        "Tempo",
        &format!("{} BPM", doc.bpm),
        true,
        false,
    );
    tree.button(
        NID_BPM_UP,
        layout::bpm_up_rect(),
        "Increase Tempo (+4 BPM)",
        doc.bpm < MAX_BPM,
        false,
    );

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
    tree.button(
        NID_APPEND_NOTE,
        layout::append_note_rect(),
        "Append Note at Next Beat",
        true,
        false,
    );
    tree.button(
        NID_CLEAR_STEP,
        layout::clear_step_rect(),
        "Clear Step to Rest",
        true,
        false,
    );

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

    // 3. Treble Staff Canvas + Bar Selectors + Chord Quality Cycle (6 interactive nodes)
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
    tree.push(
        NID_STAFF,
        Role::Canvas,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | ST_FOCUSED
            | CAP_COMMAND
            | CAP_SCROLL
            | CAP_SET_VALUE
            | CAP_INVOKE
            | CAP_ADJUST,
        STAFF_PAPER_RECT,
        "Treble Staff Score Editor",
        &staff_val,
    );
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
    tree.label_val(
        NID_THEORY_INFO,
        THEORY_INFO_RECT,
        "Scale & Chord Theory",
        &theory_val,
    );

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

    // 6. 6-String Guitar Fretboard Canvas & Status Bar
    let voicing = chord_guitar_voicing_low_to_high(active_chord);
    let fret_val = format!(
        "E-A-D-G-B-E Frets 0-12 | {} {} | Chord {} ({})",
        key_name(doc.key_pc),
        doc.scale.name(),
        active_chord.symbol(flats),
        format_voicing_tab(voicing),
    );
    tree.push(
        NID_FRETBOARD,
        Role::Canvas,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL | CAP_INVOKE,
        FRET_BOARD_RECT,
        "Guitar Fretboard Diagram",
        &fret_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

// ---------------------------------------------------------------------------
// Parsing & Command Helpers (zero float arithmetic)
// ---------------------------------------------------------------------------

fn parse_pitch_class(s: &str) -> Option<u8> {
    let t = s.trim();
    if let Ok(n) = t.parse::<u8>() {
        return (n < 12).then_some(n);
    }
    let b = t.as_bytes();
    if b.is_empty() || b.len() > 2 {
        return None;
    }
    let base: i32 = match b[0].to_ascii_uppercase() {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let acc: i32 = if b.len() == 2 {
        match b[1] {
            b'#' => 1,
            b'b' | b'B' => -1,
            _ => return None,
        }
    } else {
        0
    };
    Some(((base + acc).rem_euclid(12)) as u8)
}

/// Parse MIDI pitch from numeric `60..=84` or note name like `"C4"`, `"F#5"`, `"Bb4"`.
fn parse_midi_pitch(s: &str) -> Option<u8> {
    let t = s.trim();
    if let Ok(m) = t.parse::<u8>() {
        return (MIN_MIDI..=MAX_MIDI).contains(&m).then_some(m);
    }
    let b = t.as_bytes();
    if b.len() < 2 || b.len() > 3 {
        return None;
    }
    let oct_byte = *b.last()?;
    if !oct_byte.is_ascii_digit() {
        return None;
    }
    let oct = (oct_byte - b'0') as i32;
    let pc = parse_pitch_class(&t[..b.len() - 1])? as i32;
    let midi = (oct + 1) * 12 + pc;
    ((MIN_MIDI as i32)..=(MAX_MIDI as i32))
        .contains(&midi)
        .then_some(midi as u8)
}

fn parse_scale_name(s: &str) -> Option<ScaleKind> {
    let t = s.trim();
    if verb_eq(t, "major") || verb_eq(t, "maj") || t == "0" {
        Some(ScaleKind::Major)
    } else if verb_eq(t, "minor") || verb_eq(t, "natural_minor") || verb_eq(t, "min") || t == "1" {
        Some(ScaleKind::NaturalMinor)
    } else if verb_eq(t, "pentatonic") || verb_eq(t, "pent") || t == "2" {
        Some(ScaleKind::Pentatonic)
    } else if verb_eq(t, "dorian") || verb_eq(t, "dor") || t == "3" {
        Some(ScaleKind::Dorian)
    } else if verb_eq(t, "blues") || t == "4" {
        Some(ScaleKind::Blues)
    } else {
        None
    }
}

fn parse_progression_name(s: &str) -> Option<ProgressionPreset> {
    let t = s.trim();
    if verb_eq(t, "pop") || t == "0" {
        Some(ProgressionPreset::Pop)
    } else if verb_eq(t, "jazz") || t == "1" {
        Some(ProgressionPreset::Jazz)
    } else if verb_eq(t, "epic") || t == "2" {
        Some(ProgressionPreset::Epic)
    } else if verb_eq(t, "canon") || t == "3" {
        Some(ProgressionPreset::Canon)
    } else {
        None
    }
}

fn parse_entry_tool(s: &str) -> Option<EntryTool> {
    let t = s.trim();
    if verb_eq(t, "half") || t == "2" || verb_eq(t, "h") {
        Some(EntryTool::Half)
    } else if verb_eq(t, "quarter") || verb_eq(t, "qtr") || verb_eq(t, "q") {
        Some(EntryTool::Quarter)
    } else if verb_eq(t, "eighth") || verb_eq(t, "8th") || verb_eq(t, "e") {
        Some(EntryTool::Eighth)
    } else if verb_eq(t, "rest") || verb_eq(t, "r") {
        Some(EntryTool::Rest)
    } else {
        None
    }
}

fn parse_duration_opt(s: &str) -> Option<NoteDuration> {
    let t = s.trim();
    if verb_eq(t, "half") || verb_eq(t, "h") {
        Some(NoteDuration::Half)
    } else if verb_eq(t, "quarter") || verb_eq(t, "qtr") || verb_eq(t, "q") {
        Some(NoteDuration::Quarter)
    } else if verb_eq(t, "eighth") || verb_eq(t, "8th") || verb_eq(t, "e") {
        Some(NoteDuration::Eighth)
    } else {
        None
    }
}

fn parse_chord_quality(s: &str) -> Option<ChordQuality> {
    let t = s.trim();
    if verb_eq(t, "maj") || verb_eq(t, "major") {
        Some(ChordQuality::Major)
    } else if verb_eq(t, "min") || verb_eq(t, "minor") || verb_eq(t, "m") {
        Some(ChordQuality::Minor)
    } else if verb_eq(t, "dom7") || t == "7" {
        Some(ChordQuality::Dom7)
    } else if verb_eq(t, "maj7") {
        Some(ChordQuality::Maj7)
    } else if verb_eq(t, "min7") || verb_eq(t, "m7") {
        Some(ChordQuality::Min7)
    } else if verb_eq(t, "dim") {
        Some(ChordQuality::Dim)
    } else {
        None
    }
}

fn handle_tempo_arg(doc: &mut ScoreDoc, raw: &str) -> SemanticOutcome {
    let s = raw
        .trim()
        .strip_suffix("BPM")
        .or_else(|| raw.trim().strip_suffix("bpm"))
        .unwrap_or(raw.trim())
        .trim();
    let Some(next) = parse_adjust_delta(s, doc.bpm as i32, 4, MIN_BPM as i32, MAX_BPM as i32)
    else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_bpm(next as u16);
    SemanticOutcome::Ok
}

fn handle_staff_scroll(doc: &mut ScoreDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") || verb_eq(s, "prev") || verb_eq(s, "up") {
        doc.step_prev();
        SemanticOutcome::Ok
    } else if verb_eq(s, "right") || verb_eq(s, "next") || verb_eq(s, "down") {
        doc.step_next();
        SemanticOutcome::Ok
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") || verb_eq(s, "bar_prev") {
        let prev_bar = (doc.active_bar() + NUM_BARS - 1) % NUM_BARS;
        doc.select_bar(prev_bar);
        SemanticOutcome::Ok
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") || verb_eq(s, "bar_next") {
        let next_bar = (doc.active_bar() + 1) % NUM_BARS;
        doc.select_bar(next_bar);
        SemanticOutcome::Ok
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.select_step(0);
        SemanticOutcome::Ok
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.select_step(NUM_STEPS - 1);
        SemanticOutcome::Ok
    } else if let Some(next) =
        parse_adjust_delta(s, doc.selected_step as i32, 1, 0, (NUM_STEPS - 1) as i32)
    {
        doc.select_step(next as usize);
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

fn handle_staff_adjust(doc: &mut ScoreDoc, raw: &str) -> SemanticOutcome {
    let step = doc.selected_step;
    let cur_ev = doc.steps[step];
    let cur_pitch = cur_ev.pitch.unwrap_or(72) as i32;
    let Some(next_pitch) =
        parse_adjust_delta(raw, cur_pitch, 1, MIN_MIDI as i32, MAX_MIDI as i32)
    else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_step_note(step, next_pitch as u8, cur_ev.duration);
    SemanticOutcome::Ok
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let bytes = t.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

/// Execute a Semantic Control v3 command string against `ScoreDoc` and `FsBackend`.
pub fn execute_command(
    doc: &mut ScoreDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> (SemanticOutcome, Option<SemanticIoLog>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "play") {
        if !doc.playing {
            doc.toggle_play();
        }
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "pause") || verb_eq(verb, "stop") {
        if doc.playing {
            doc.toggle_play();
        }
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "toggle_play") {
        doc.toggle_play();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "tempo") || verb_eq(verb, "bpm") {
        return (handle_tempo_arg(doc, args), None);
    }
    if verb_eq(verb, "key") {
        let Some(pc) = parse_pitch_class(args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.set_key(pc);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "scale") {
        let Some(scale) = parse_scale_name(args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.set_scale(scale);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "transpose") {
        let a = args.trim();
        let delta: i8 = if let Some(rest) = a.strip_prefix('+') {
            match rest.parse::<i8>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, None),
            }
        } else {
            match a.parse::<i8>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, None),
            }
        };
        if !(-24..=24).contains(&delta) {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.transpose(delta);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "progression") || verb_eq(verb, "prog") {
        let Some(preset) = parse_progression_name(args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.apply_progression(preset);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "tool") || verb_eq(verb, "duration") {
        let Some(tool) = parse_entry_tool(args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.set_entry_tool(tool);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "note") {
        let step = match parse_kv_arg(args, "step") {
            Some(v) => match v.parse::<usize>() {
                Ok(n) if n < NUM_STEPS => n,
                _ => return (SemanticOutcome::Unsupported, None),
            },
            None => doc.selected_step,
        };
        let Some(p_str) = parse_kv_arg(args, "pitch") else {
            return (SemanticOutcome::Unsupported, None);
        };
        if verb_eq(p_str, "rest") {
            doc.set_step_rest(step);
            return (SemanticOutcome::Ok, None);
        }
        let Some(midi) = parse_midi_pitch(p_str) else {
            return (SemanticOutcome::Unsupported, None);
        };
        let dur = match parse_kv_arg(args, "dur") {
            Some(d) => match parse_duration_opt(d) {
                Some(parsed) => parsed,
                None => return (SemanticOutcome::Unsupported, None),
            },
            None => doc.entry_tool.as_note_duration(),
        };
        doc.set_step_note(step, midi, dur);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "append") {
        doc.append_note();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "clear_step") {
        let t = args.trim();
        if t.is_empty() {
            doc.clear_current_step();
            return (SemanticOutcome::Ok, None);
        }
        let Ok(step) = t.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if step >= NUM_STEPS {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.set_step_rest(step);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "step") {
        let t = args.trim();
        if verb_eq(t, "prev") {
            doc.step_prev();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(t, "next") {
            doc.step_next();
            return (SemanticOutcome::Ok, None);
        }
        let Ok(s) = t.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if s >= NUM_STEPS {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.select_step(s);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "bar") {
        let Ok(b) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if !(1..=NUM_BARS).contains(&b) {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.select_bar(b - 1);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "chord") {
        let bar_idx = match parse_kv_arg(args, "bar") {
            Some(v) => match v.parse::<usize>() {
                Ok(b) if (1..=NUM_BARS).contains(&b) => b - 1,
                _ => return (SemanticOutcome::Unsupported, None),
            },
            None => doc.active_bar(),
        };
        let root_arg = parse_kv_arg(args, "root");
        let qual_arg = parse_kv_arg(args, "quality");
        if args.trim().is_empty()
            || verb_eq(args.trim(), "cycle")
            || qual_arg.is_some_and(|q| verb_eq(q, "cycle"))
        {
            doc.cycle_bar_chord_quality(bar_idx);
            return (SemanticOutcome::Ok, None);
        }
        if root_arg.is_none() && qual_arg.is_none() {
            return (SemanticOutcome::Unsupported, None);
        }
        let cur = doc.chords[bar_idx];
        let root_pc = match root_arg {
            Some(r) => match parse_pitch_class(r) {
                Some(pc) => pc,
                None => return (SemanticOutcome::Unsupported, None),
            },
            None => cur.root_pc,
        };
        let quality = match qual_arg {
            Some(q) => match parse_chord_quality(q) {
                Some(parsed) => parsed,
                None => return (SemanticOutcome::Unsupported, None),
            },
            None => cur.quality,
        };
        doc.set_bar_chord(bar_idx, ChordSpec::new(root_pc, quality));
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "piano") {
        let Some(midi) = parse_midi_pitch(args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.click_piano_key(midi);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "fret") {
        let Some(s_str) = parse_kv_arg(args, "string") else {
            return (SemanticOutcome::Unsupported, None);
        };
        let Some(f_str) = parse_kv_arg(args, "fret") else {
            return (SemanticOutcome::Unsupported, None);
        };
        let Ok(row) = s_str.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        let Ok(fret) = f_str.parse::<u8>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if row >= 6 || fret > GUITAR_MAX_FRET {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.click_fretboard(guitar_midi(row, fret));
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "title") {
        let text = unquote_if_wrapped(args);
        if text.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.set_title(text);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "undo") {
        doc.undo();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "reload_demo") {
        doc.reload_demo();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "import_midi") {
        return match doc.import_midi_from_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "midi.import",
                    path: DEFAULT_MIDI_PATH,
                    ok: true,
                    detail: format!("{} notes {} BPM", n, doc.bpm),
                }),
            ),
            Err(e) => {
                doc.status = format!("MIDI import failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "midi.import",
                        path: DEFAULT_MIDI_PATH,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_midi") {
        return match doc.export_midi_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "midi.export",
                    path: DEFAULT_MIDI_PATH,
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("MIDI export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "midi.export",
                        path: DEFAULT_MIDI_PATH,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_abc") {
        return match doc.export_abc_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "abc.export",
                    path: DEFAULT_ABC_PATH,
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("ABC export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "abc.export",
                        path: DEFAULT_ABC_PATH,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_wav") {
        return match doc.export_wav_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "wav.export",
                    path: DEFAULT_WAV_PATH,
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("WAV export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "wav.export",
                        path: DEFAULT_WAV_PATH,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_pdf") {
        return match doc.export_pdf_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "pdf.export",
                    path: DEFAULT_PDF_PATH,
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("PDF export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "pdf.export",
                        path: DEFAULT_PDF_PATH,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "save") {
        return match doc.save_json_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "score.save",
                    path: DEFAULT_JSON_PATH,
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("Save failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "score.save",
                        path: DEFAULT_JSON_PATH,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "load") {
        return match doc.load_json_from_fs(fs) {
            Ok(()) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "score.load",
                    path: DEFAULT_JSON_PATH,
                    ok: true,
                    detail: doc.title.clone(),
                }),
            ),
            Err(e) => {
                doc.status = format!("Load failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "score.load",
                        path: DEFAULT_JSON_PATH,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: play, pause, tempo, key, scale, transpose, progression, note, chord, export_midi, export_abc, export_wav, export_pdf, save, load, schema, status",
        );
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {}B JSON", COMMANDS.len(), json.len());
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} {} | {} BPM | {} | Step {}/16 | {} notes | {}",
            doc.title,
            key_name(doc.key_pc),
            doc.scale.name(),
            doc.bpm,
            if doc.playing { "Playing" } else { "Paused" },
            doc.active_step() + 1,
            doc.note_count(),
            doc.chords_summary()
        );
        return (SemanticOutcome::Ok, None);
    }

    (SemanticOutcome::Unsupported, None)
}

/// Route an OS-Native `OP_SEMANTIC_ACT` with optional file I/O telemetry for `SemanticLogger`.
pub fn handle_semantic_act_with_io(
    doc: &mut ScoreDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<SemanticIoLog>) {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_IMPORT_MID if is_click => execute_command(doc, fs, "import_midi"),
        NID_EXPORT_MID if is_click => execute_command(doc, fs, "export_midi"),
        NID_EXPORT_WAV if is_click => execute_command(doc, fs, "export_wav"),
        NID_EXPORT_PDF if is_click => execute_command(doc, fs, "export_pdf"),
        NID_SAVE_JSON if is_click => execute_command(doc, fs, "save"),
        NID_LOAD_JSON if is_click => execute_command(doc, fs, "load"),
        NID_RELOAD_DEMO if is_click => {
            doc.reload_demo();
            (SemanticOutcome::Ok, None)
        }
        NID_UNDO if is_click => {
            doc.undo();
            (SemanticOutcome::Ok, None)
        }
        NID_REDO if is_click => {
            doc.redo();
            (SemanticOutcome::Ok, None)
        }
        NID_TRANSPOSE_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.transpose(-1);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => {
                let Some(d) = parse_adjust_delta(arg, 0, -1, -12, 12) else {
                    return (SemanticOutcome::Unsupported, None);
                };
                doc.transpose(d as i8);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_TRANSPOSE_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.transpose(1);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => {
                let Some(d) = parse_adjust_delta(arg, 0, 1, -12, 12) else {
                    return (SemanticOutcome::Unsupported, None);
                };
                doc.transpose(d as i8);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_STEP_PREV if is_click => {
            doc.step_prev();
            (SemanticOutcome::Ok, None)
        }
        NID_PLAY_PAUSE if is_toggle => {
            doc.toggle_play();
            (SemanticOutcome::Ok, None)
        }
        NID_STEP_NEXT if is_click => {
            doc.step_next();
            (SemanticOutcome::Ok, None)
        }
        NID_BPM_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_bpm(-4);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => (handle_tempo_arg(doc, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_BPM_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_tempo_arg(doc, arg), None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_BPM_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_bpm(4);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => (handle_tempo_arg(doc, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (NID_DUR_BASE..NID_DUR_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_DUR_BASE) as usize;
            doc.set_entry_tool(EntryTool::ALL[idx]);
            (SemanticOutcome::Ok, None)
        }
        NID_APPEND_NOTE if is_click => {
            doc.append_note();
            (SemanticOutcome::Ok, None)
        }
        NID_CLEAR_STEP if is_click => {
            doc.clear_current_step();
            (SemanticOutcome::Ok, None)
        }
        id if (NID_SCALE_BASE..NID_SCALE_BASE + 5).contains(&id) && is_click => {
            let idx = (id - NID_SCALE_BASE) as usize;
            doc.set_scale(ScaleKind::from_index(idx));
            (SemanticOutcome::Ok, None)
        }
        id if (NID_PROG_BASE..NID_PROG_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_PROG_BASE) as usize;
            doc.apply_progression(ProgressionPreset::ALL[idx]);
            (SemanticOutcome::Ok, None)
        }
        NID_CYCLE_CHORD if is_click => {
            let b = doc.active_bar();
            doc.cycle_bar_chord_quality(b);
            (SemanticOutcome::Ok, None)
        }
        id if (NID_BAR_BASE..NID_BAR_BASE + NUM_BARS as u32).contains(&id) && is_click => {
            let b = (id - NID_BAR_BASE) as usize;
            doc.select_bar(b);
            (SemanticOutcome::Ok, None)
        }
        id if (NID_KEY_BASE..NID_KEY_BASE + 12).contains(&id) && is_click => {
            let slot = (id - NID_KEY_BASE) as usize;
            doc.set_key(FIFTHS_ORDER[slot]);
            (SemanticOutcome::Ok, None)
        }
        id if (NID_PIANO_BASE..NID_PIANO_BASE + 25).contains(&id) && is_click => {
            let midi = MIN_MIDI + (id - NID_PIANO_BASE) as u8;
            doc.click_piano_key(midi);
            (SemanticOutcome::Ok, None)
        }
        NID_STAFF => match action {
            SemanticAction::Focus | SemanticAction::Select => (SemanticOutcome::Ok, None),
            SemanticAction::Invoke => {
                doc.append_note();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Scroll(arg) => (handle_staff_scroll(doc, arg), None),
            SemanticAction::Adjust(arg) => (handle_staff_adjust(doc, arg), None),
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            SemanticAction::SetValue(cmd) => {
                // Legacy format: "step:midi[:dur]" or "step:rest" (e.g. "0:72:half", "4:rest")
                if cmd.contains(':') {
                    let mut parts = cmd.split(':');
                    let Some(s_str) = parts.next() else {
                        return (SemanticOutcome::Unsupported, None);
                    };
                    let Ok(step) = s_str.trim().parse::<usize>() else {
                        return (SemanticOutcome::Unsupported, None);
                    };
                    if step >= NUM_STEPS {
                        return (SemanticOutcome::Unsupported, None);
                    }
                    let Some(p_str) = parts.next() else {
                        return (SemanticOutcome::Unsupported, None);
                    };
                    let p_trim = p_str.trim();
                    if p_trim.eq_ignore_ascii_case("rest") {
                        doc.set_step_rest(step);
                        return (SemanticOutcome::Ok, None);
                    }
                    let Ok(midi) = p_trim.parse::<u8>() else {
                        return (SemanticOutcome::Unsupported, None);
                    };
                    let dur = parts
                        .next()
                        .map(|d| NoteDuration::from_json_id(d.trim()))
                        .unwrap_or(NoteDuration::Quarter);
                    doc.set_step_note(step, midi, dur);
                    return (SemanticOutcome::Ok, None);
                }
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Toggle => (SemanticOutcome::Unsupported, None),
        },
        NID_FRETBOARD => match action {
            SemanticAction::Focus | SemanticAction::Select => (SemanticOutcome::Ok, None),
            SemanticAction::Invoke => {
                let b = doc.active_bar();
                doc.cycle_bar_chord_quality(b);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if verb_eq(s, "left") || verb_eq(s, "up") {
                    let prev_bar = (doc.active_bar() + NUM_BARS - 1) % NUM_BARS;
                    doc.select_bar(prev_bar);
                    (SemanticOutcome::Ok, None)
                } else if verb_eq(s, "right") || verb_eq(s, "down") {
                    let next_bar = (doc.active_bar() + 1) % NUM_BARS;
                    doc.select_bar(next_bar);
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_THEORY_INFO | NID_STATUS => (SemanticOutcome::Unsupported, None),
        _ => (SemanticOutcome::NotFound, None),
    }
}

/// Route an OS-Native `OP_SEMANTIC_ACT` directly against `ScoreDoc` and `FsBackend`.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    doc: &mut ScoreDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_io(doc, fs, node_id, action).0
}
