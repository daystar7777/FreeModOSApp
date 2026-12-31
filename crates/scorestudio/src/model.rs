//! ScoreStudio document state, 4-bar Dawn Prelude showcase, 4 one-click chord
//! progression generators, note editing, transposition, and 24-level Undo/Redo.

use alloc::{format, string::String, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::FsBackend;

use crate::export;
use crate::theory::{
    fold_to_staff_range, is_in_scale, key_name, midi_note_name, prefer_flats,
    staff_diatonic_to_midi, ChordQuality, ChordSpec, ScaleKind, MAX_MIDI, MIN_MIDI,
};

pub const NUM_BARS: usize = 4;
pub const BEATS_PER_BAR: usize = 4;
pub const NUM_STEPS: usize = NUM_BARS * BEATS_PER_BAR;
pub const MIN_BPM: u16 = 60;
pub const MAX_BPM: u16 = 180;
pub const MAX_UNDO: usize = 24;

pub const DEFAULT_MIDI_PATH: &str = "/home/score.mid";
pub const DEFAULT_ABC_PATH: &str = "/home/score.abc";
pub const DEFAULT_WAV_PATH: &str = "/home/score.wav";
pub const DEFAULT_PDF_PATH: &str = "/home/score.pdf";
pub const DEFAULT_JSON_PATH: &str = "/home/score.score.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteDuration {
    Half,
    Quarter,
    Eighth,
}

impl NoteDuration {
    pub const fn ticks(self, ppq: u16) -> u32 {
        let q = ppq as u32;
        match self {
            Self::Half => q * 2,
            Self::Quarter => q,
            Self::Eighth => q / 2,
        }
    }

    pub const fn from_ticks(dur: u32, ppq: u16) -> Self {
        let q = if ppq < 48 { 48 } else { ppq as u32 };
        if dur <= (q * 3) / 4 {
            Self::Eighth
        } else if dur >= (q * 3) / 2 {
            Self::Half
        } else {
            Self::Quarter
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Half => "Half",
            Self::Quarter => "Qtr",
            Self::Eighth => "8th",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Half => "Half",
            Self::Quarter => "Quarter",
            Self::Eighth => "Eighth",
        }
    }

    pub const fn json_id(self) -> &'static str {
        match self {
            Self::Half => "half",
            Self::Quarter => "quarter",
            Self::Eighth => "eighth",
        }
    }

    pub fn from_json_id(s: &str) -> Self {
        match s {
            "half" => Self::Half,
            "eighth" | "8th" => Self::Eighth,
            _ => Self::Quarter,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryTool {
    Half,
    Quarter,
    Eighth,
    Rest,
}

impl EntryTool {
    pub const ALL: [Self; 4] = [Self::Half, Self::Quarter, Self::Eighth, Self::Rest];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Half => "Half",
            Self::Quarter => "Qtr",
            Self::Eighth => "8th",
            Self::Rest => "Rest",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Half => "Half Note",
            Self::Quarter => "Quarter Note",
            Self::Eighth => "Eighth Note",
            Self::Rest => "Rest",
        }
    }

    pub const fn as_note_duration(self) -> NoteDuration {
        match self {
            Self::Half => NoteDuration::Half,
            Self::Quarter | Self::Rest => NoteDuration::Quarter,
            Self::Eighth => NoteDuration::Eighth,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressionPreset {
    Pop,
    Jazz,
    Epic,
    Canon,
}

impl ProgressionPreset {
    pub const ALL: [Self; 4] = [Self::Pop, Self::Jazz, Self::Epic, Self::Canon];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Pop => "Pop I-V-vi-IV",
            Self::Jazz => "Jazz ii-V-I",
            Self::Epic => "Epic vi-IV-I-V",
            Self::Canon => "Canon I-V-vi-iii",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Pop => "Pop I-V",
            Self::Jazz => "Jazz ii-V",
            Self::Epic => "Epic vi-IV",
            Self::Canon => "Canon I-V",
        }
    }

    pub const fn default_bpm(self) -> u16 {
        match self {
            Self::Pop => 116,
            Self::Jazz => 104,
            Self::Epic => 124,
            Self::Canon => 96,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepEvent {
    pub pitch: Option<u8>,
    pub duration: NoteDuration,
}

impl StepEvent {
    pub const fn note(pitch: u8, duration: NoteDuration) -> Self {
        Self {
            pitch: Some(pitch),
            duration,
        }
    }

    pub const fn rest() -> Self {
        Self {
            pitch: None,
            duration: NoteDuration::Quarter,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreSnapshot {
    pub title: String,
    pub key_pc: u8,
    pub scale: ScaleKind,
    pub bpm: u16,
    pub chords: [ChordSpec; NUM_BARS],
    pub steps: [StepEvent; NUM_STEPS],
    pub selected_step: usize,
    pub active_progression: Option<ProgressionPreset>,
}

#[derive(Debug, Clone)]
pub struct ScoreDoc {
    pub title: String,
    pub key_pc: u8,
    pub scale: ScaleKind,
    pub bpm: u16,
    pub chords: [ChordSpec; NUM_BARS],
    pub steps: [StepEvent; NUM_STEPS],
    pub selected_step: usize,
    pub entry_tool: EntryTool,
    pub playing: bool,
    pub playhead_step: usize,
    pub active_progression: Option<ProgressionPreset>,
    pub status: String,
    pub last_audition_midi: Option<u8>,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<ScoreSnapshot>,
    redo_stack: Vec<ScoreSnapshot>,
}

impl ScoreDoc {
    /// Initialize with the preloaded **Dawn Prelude in C Major · 112 BPM** showcase, PAUSED.
    pub fn new() -> Self {
        let mut doc = Self {
            title: String::from("Dawn Prelude"),
            key_pc: 0, // C
            scale: ScaleKind::Major,
            bpm: 112,
            chords: [
                ChordSpec::new(0, ChordQuality::Major), // C
                ChordSpec::new(7, ChordQuality::Major), // G
                ChordSpec::new(9, ChordQuality::Minor), // Am
                ChordSpec::new(5, ChordQuality::Major), // F
            ],
            steps: dawn_prelude_steps(),
            selected_step: 0,
            entry_tool: EntryTool::Quarter,
            playing: false, // STRICTLY PAUSED ON STARTUP
            playhead_step: 0,
            active_progression: Some(ProgressionPreset::Pop),
            status: String::from("Dawn Prelude ready (Paused) — Space to play, click staff or piano to edit"),
            last_audition_midi: Some(72),
            sem_log: SemanticLogger::new("scorestudio"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.last_audition_midi = doc.steps[0].pitch;
        doc
    }

    pub fn snapshot(&self) -> ScoreSnapshot {
        ScoreSnapshot {
            title: self.title.clone(),
            key_pc: self.key_pc,
            scale: self.scale,
            bpm: self.bpm,
            chords: self.chords,
            steps: self.steps,
            selected_step: self.selected_step,
            active_progression: self.active_progression,
        }
    }

    fn restore_snapshot(&mut self, snap: ScoreSnapshot) {
        self.title = snap.title;
        self.key_pc = snap.key_pc;
        self.scale = snap.scale;
        self.bpm = snap.bpm;
        self.chords = snap.chords;
        self.steps = snap.steps;
        self.selected_step = snap.selected_step.min(NUM_STEPS - 1);
        self.active_progression = snap.active_progression;
        self.last_audition_midi = self.steps[self.selected_step].pitch;
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore_snapshot(prev);
        self.status = format!("Undo ({} left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore_snapshot(next);
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    #[inline]
    pub fn active_step(&self) -> usize {
        if self.playing {
            self.playhead_step
        } else {
            self.selected_step
        }
    }

    #[inline]
    pub fn active_bar(&self) -> usize {
        (self.active_step() / BEATS_PER_BAR).min(NUM_BARS - 1)
    }

    #[inline]
    pub fn active_chord(&self) -> ChordSpec {
        self.chords[self.active_bar()]
    }

    #[inline]
    pub fn flats(&self) -> bool {
        prefer_flats(self.key_pc, self.scale)
    }

    pub fn active_step_pitch(&self) -> Option<u8> {
        self.steps[self.active_step()].pitch
    }

    pub fn note_count(&self) -> usize {
        self.steps.iter().filter(|s| s.pitch.is_some()).count()
    }

    pub fn reload_demo(&mut self) {
        self.push_undo();
        self.title = String::from("Dawn Prelude");
        self.key_pc = 0;
        self.scale = ScaleKind::Major;
        self.bpm = 112;
        self.chords = [
            ChordSpec::new(0, ChordQuality::Major),
            ChordSpec::new(7, ChordQuality::Major),
            ChordSpec::new(9, ChordQuality::Minor),
            ChordSpec::new(5, ChordQuality::Major),
        ];
        self.steps = dawn_prelude_steps();
        self.selected_step = 0;
        self.playhead_step = 0;
        self.playing = false;
        self.active_progression = Some(ProgressionPreset::Pop);
        self.last_audition_midi = self.steps[0].pitch;
        self.status = String::from("Reloaded Dawn Prelude in C Major (112 BPM)");
    }

    pub fn select_step(&mut self, step: usize) {
        self.selected_step = step.min(NUM_STEPS - 1);
        if !self.playing {
            self.playhead_step = self.selected_step;
        }
        self.last_audition_midi = self.steps[self.selected_step].pitch;
        let bar = self.selected_step / BEATS_PER_BAR + 1;
        let beat = self.selected_step % BEATS_PER_BAR + 1;
        let desc = self.describe_step(self.selected_step);
        self.status = format!("Selected Bar {bar} Beat {beat}: {desc}");
    }

    pub fn select_bar(&mut self, bar: usize) {
        let b = bar.min(NUM_BARS - 1);
        self.select_step(b * BEATS_PER_BAR);
    }

    pub fn step_prev(&mut self) {
        let next = if self.selected_step == 0 {
            NUM_STEPS - 1
        } else {
            self.selected_step - 1
        };
        self.select_step(next);
    }

    pub fn step_next(&mut self) {
        let next = (self.selected_step + 1) % NUM_STEPS;
        self.select_step(next);
    }

    pub fn set_entry_tool(&mut self, tool: EntryTool) {
        self.entry_tool = tool;
        self.status = format!("Note Duration Tool: {}", tool.name());
    }

    pub fn set_step_note(&mut self, step: usize, midi: u8, dur: NoteDuration) {
        let idx = step.min(NUM_STEPS - 1);
        let pitch = midi.clamp(MIN_MIDI, MAX_MIDI);
        self.push_undo();
        self.steps[idx] = StepEvent::note(pitch, dur);
        self.selected_step = idx;
        if !self.playing {
            self.playhead_step = idx;
        }
        self.last_audition_midi = Some(pitch);
        let name = midi_note_name(pitch, self.flats());
        let bar = idx / BEATS_PER_BAR + 1;
        let beat = idx % BEATS_PER_BAR + 1;
        self.status = format!("Set Bar {bar}.{beat} = {name} ({})", dur.name());
    }

    pub fn set_step_rest(&mut self, step: usize) {
        let idx = step.min(NUM_STEPS - 1);
        self.push_undo();
        self.steps[idx] = StepEvent::rest();
        self.selected_step = idx;
        if !self.playing {
            self.playhead_step = idx;
        }
        self.last_audition_midi = None;
        let bar = idx / BEATS_PER_BAR + 1;
        let beat = idx % BEATS_PER_BAR + 1;
        self.status = format!("Cleared Bar {bar}.{beat} to Rest");
    }

    pub fn clear_current_step(&mut self) {
        self.set_step_rest(self.selected_step);
    }

    /// Click a piano key (`60..=84`): inserts/replaces note at `selected_step` using active duration.
    pub fn click_piano_key(&mut self, midi: u8) {
        let dur = self.entry_tool.as_note_duration();
        self.set_step_note(self.selected_step, midi, dur);
    }

    /// Click directly on the treble staff at `(step, diatonic_pos 0..=14)`.
    /// Right-click or Rest tool inserts a Rest; otherwise snaps pitch cleanly into key/scale.
    pub fn click_staff(&mut self, step: usize, diatonic_pos: i32, right_click: bool) {
        let idx = step.min(NUM_STEPS - 1);
        if right_click || self.entry_tool == EntryTool::Rest {
            self.set_step_rest(idx);
            return;
        }
        let midi = staff_diatonic_to_midi(diatonic_pos, self.key_pc, self.scale);
        let dur = self.entry_tool.as_note_duration();
        self.set_step_note(idx, midi, dur);
    }

    /// Click a guitar fretboard position (`string_row 0..6`, `fret 0..=12`): folds to `C4..C6` and writes note.
    pub fn click_fretboard(&mut self, raw_midi: u8) {
        let pitch = fold_to_staff_range(raw_midi);
        let dur = self.entry_tool.as_note_duration();
        self.set_step_note(self.selected_step, pitch, dur);
    }

    /// Append a harmonious chord/scale tone at the next beat step (wrapping 0..15).
    pub fn append_note(&mut self) {
        let next_step = (self.selected_step + 1) % NUM_STEPS;
        if self.entry_tool == EntryTool::Rest {
            self.set_step_rest(next_step);
            return;
        }
        let bar = next_step / BEATS_PER_BAR;
        let beat = next_step % BEATS_PER_BAR;
        let chord = self.chords[bar];
        let target = match beat {
            0 => 72, // C5 zone
            1 => 76, // E5 zone
            2 => 79, // G5 zone
            _ => 74, // D5 zone
        };
        let pitch = chord.nearest_chord_midi(target);
        let dur = self.entry_tool.as_note_duration();
        self.set_step_note(next_step, pitch, dur);
    }

    /// Transpose entire score (key, 4 bar chords, and all pitched melody notes) by `delta` semitones.
    pub fn transpose(&mut self, delta: i8) {
        if delta == 0 {
            return;
        }
        self.push_undo();
        let d = delta as i32;
        self.key_pc = ((self.key_pc as i32 + d).rem_euclid(12)) as u8;
        for ch in &mut self.chords {
            ch.root_pc = ((ch.root_pc as i32 + d).rem_euclid(12)) as u8;
        }
        for ev in &mut self.steps {
            if let Some(p) = ev.pitch {
                let mut np = p as i32 + d;
                while np > MAX_MIDI as i32 {
                    np -= 12;
                }
                while np < MIN_MIDI as i32 {
                    np += 12;
                }
                ev.pitch = Some(np as u8);
            }
        }
        self.last_audition_midi = self.steps[self.selected_step].pitch;
        let sign = if delta > 0 { "+" } else { "" };
        self.status = format!(
            "Transposed {}{} st -> Key of {} {}",
            sign,
            delta,
            key_name(self.key_pc),
            self.scale.name()
        );
    }

    pub fn set_key(&mut self, new_key_pc: u8) {
        let k = new_key_pc % 12;
        if k == self.key_pc {
            self.status = format!("Key: {} {}", key_name(self.key_pc), self.scale.name());
            return;
        }
        self.push_undo();
        self.key_pc = k;
        self.status = format!("Key set to {} {}", key_name(self.key_pc), self.scale.name());
    }

    pub fn set_scale(&mut self, scale: ScaleKind) {
        if scale == self.scale {
            return;
        }
        self.push_undo();
        self.scale = scale;
        self.status = format!("Scale: {} {} ({})", key_name(self.key_pc), scale.name(), scale.formula());
    }

    pub fn set_bpm(&mut self, bpm: u16) {
        let clamped = bpm.clamp(MIN_BPM, MAX_BPM);
        if clamped == self.bpm {
            return;
        }
        self.push_undo();
        self.bpm = clamped;
        self.status = format!("Tempo set to {} BPM", self.bpm);
    }

    pub fn adjust_bpm(&mut self, delta: i16) {
        let next = (self.bpm as i32 + delta as i32).clamp(MIN_BPM as i32, MAX_BPM as i32) as u16;
        self.set_bpm(next);
    }

    pub fn cycle_bar_chord_quality(&mut self, bar: usize) {
        let b = bar.min(NUM_BARS - 1);
        self.push_undo();
        self.chords[b].quality = self.chords[b].quality.next();
        let sym = self.chords[b].symbol(self.flats());
        self.status = format!("Bar {} chord -> {} ({})", b + 1, sym, self.chords[b].quality.full_name());
    }

    pub fn set_bar_chord(&mut self, bar: usize, chord: ChordSpec) {
        let b = bar.min(NUM_BARS - 1);
        self.push_undo();
        self.chords[b] = chord;
        let sym = self.chords[b].symbol(self.flats());
        self.status = format!(
            "Bar {} chord -> {} ({})",
            b + 1,
            sym,
            self.chords[b].quality.full_name()
        );
    }

    pub fn set_title(&mut self, title: &str) {
        let clean = app_semantic::sanitize_utf8(title.trim(), 48);
        if clean.is_empty() {
            return;
        }
        self.push_undo();
        self.title = clean;
        self.status = format!("Renamed score to '{}'", self.title);
    }

    /// Generate both harmony chords and a melodic 16-step phrase for one of 4 progressions.
    pub fn apply_progression(&mut self, preset: ProgressionPreset) {
        self.push_undo();
        let k = self.key_pc % 12;
        self.active_progression = Some(preset);
        self.bpm = preset.default_bpm();
        self.selected_step = 0;
        self.playhead_step = 0;

        let (title, chords, offsets): (&str, [ChordSpec; 4], [(Option<i8>, NoteDuration); 16]) =
            match preset {
                ProgressionPreset::Pop => (
                    "Pop Anthem (I-V-vi-IV)",
                    [
                        ChordSpec::new(k, ChordQuality::Major),
                        ChordSpec::new(k + 7, ChordQuality::Major),
                        ChordSpec::new(k + 9, ChordQuality::Minor),
                        ChordSpec::new(k + 5, ChordQuality::Major),
                    ],
                    [
                        (Some(4), NoteDuration::Quarter),
                        (Some(7), NoteDuration::Eighth),
                        (Some(12), NoteDuration::Quarter),
                        (Some(11), NoteDuration::Eighth),
                        (Some(7), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(2), NoteDuration::Quarter),
                        (Some(4), NoteDuration::Eighth),
                        (Some(0), NoteDuration::Quarter),
                        (Some(4), NoteDuration::Eighth),
                        (Some(9), NoteDuration::Quarter),
                        (Some(7), NoteDuration::Quarter),
                        (Some(5), NoteDuration::Quarter),
                        (Some(4), NoteDuration::Eighth),
                        (Some(0), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                    ],
                ),
                ProgressionPreset::Jazz => (
                    "Blue Lounge (ii-V-I)",
                    [
                        ChordSpec::new(k + 2, ChordQuality::Min7),
                        ChordSpec::new(k + 7, ChordQuality::Dom7),
                        ChordSpec::new(k, ChordQuality::Maj7),
                        ChordSpec::new(k + 9, ChordQuality::Min7),
                    ],
                    [
                        (Some(5), NoteDuration::Quarter),
                        (Some(9), NoteDuration::Eighth),
                        (Some(12), NoteDuration::Quarter),
                        (Some(14), NoteDuration::Eighth),
                        (Some(11), NoteDuration::Quarter),
                        (Some(9), NoteDuration::Eighth),
                        (Some(7), NoteDuration::Quarter),
                        (Some(5), NoteDuration::Eighth),
                        (Some(4), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(7), NoteDuration::Quarter),
                        (Some(11), NoteDuration::Eighth),
                        (Some(9), NoteDuration::Quarter),
                        (Some(7), NoteDuration::Eighth),
                        (Some(4), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                    ],
                ),
                ProgressionPreset::Epic => (
                    "Skyward March (vi-IV-I-V)",
                    [
                        ChordSpec::new(k + 9, ChordQuality::Minor),
                        ChordSpec::new(k + 5, ChordQuality::Major),
                        ChordSpec::new(k, ChordQuality::Major),
                        ChordSpec::new(k + 7, ChordQuality::Major),
                    ],
                    [
                        (Some(9), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(12), NoteDuration::Quarter),
                        (Some(16), NoteDuration::Eighth),
                        (Some(17), NoteDuration::Quarter),
                        (Some(16), NoteDuration::Eighth),
                        (Some(12), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(12), NoteDuration::Quarter),
                        (Some(16), NoteDuration::Quarter),
                        (Some(19), NoteDuration::Quarter),
                        (Some(16), NoteDuration::Eighth),
                        (Some(14), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(11), NoteDuration::Quarter),
                        (Some(14), NoteDuration::Eighth),
                    ],
                ),
                ProgressionPreset::Canon => (
                    "Baroque Canon (I-V-vi-iii)",
                    [
                        ChordSpec::new(k, ChordQuality::Major),
                        ChordSpec::new(k + 7, ChordQuality::Major),
                        ChordSpec::new(k + 9, ChordQuality::Minor),
                        ChordSpec::new(k + 4, ChordQuality::Minor),
                    ],
                    [
                        (Some(16), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(12), NoteDuration::Eighth),
                        (Some(16), NoteDuration::Eighth),
                        (Some(14), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(11), NoteDuration::Eighth),
                        (Some(14), NoteDuration::Eighth),
                        (Some(12), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                        (Some(9), NoteDuration::Eighth),
                        (Some(12), NoteDuration::Eighth),
                        (Some(11), NoteDuration::Quarter),
                        (Some(7), NoteDuration::Eighth),
                        (Some(11), NoteDuration::Half),
                        (None, NoteDuration::Quarter),
                    ],
                ),
            };

        self.title = String::from(title);
        self.chords = chords;
        // Anchor octave around C4..B4 so melodies sit gracefully inside treble staff C4..C6
        let base_root = if k <= 5 { 60 + k } else { 60 + k - 12 };
        for i in 0..NUM_STEPS {
            let (off_opt, dur) = offsets[i];
            self.steps[i] = match off_opt {
                Some(off) => {
                    let mut m = base_root as i32 + off as i32;
                    while m < MIN_MIDI as i32 {
                        m += 12;
                    }
                    while m > MAX_MIDI as i32 {
                        m -= 12;
                    }
                    StepEvent::note(m as u8, dur)
                }
                None => StepEvent::rest(),
            };
        }
        self.last_audition_midi = self.steps[0].pitch;
        let c_list = self.chords_summary();
        self.status = format!(
            "Generated {} in {}: {}",
            preset.title(),
            key_name(self.key_pc),
            c_list
        );
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        if self.playing {
            self.playhead_step = self.selected_step;
            self.status = format!("Playing at {} BPM (Space to pause)", self.bpm);
        } else {
            self.selected_step = self.playhead_step;
            self.status = format!(
                "Paused at Bar {}.{}",
                self.playhead_step / BEATS_PER_BAR + 1,
                self.playhead_step % BEATS_PER_BAR + 1
            );
        }
    }

    /// Advance playhead by 1 beat during playback; returns newly triggered pitch (if any).
    pub fn step_playback(&mut self) -> Option<u8> {
        if !self.playing {
            return None;
        }
        self.playhead_step = (self.playhead_step + 1) % NUM_STEPS;
        self.selected_step = self.playhead_step;
        let p = self.steps[self.playhead_step].pitch;
        if p.is_some() {
            self.last_audition_midi = p;
        }
        p
    }

    /// Beat duration in nanoseconds (`60_000_000_000 / bpm`). Pure integer.
    pub fn beat_interval_ns(&self) -> u64 {
        60_000_000_000u64 / (self.bpm.clamp(MIN_BPM, MAX_BPM) as u64)
    }

    pub fn describe_step(&self, step: usize) -> String {
        let ev = self.steps[step.min(NUM_STEPS - 1)];
        match ev.pitch {
            Some(p) => {
                let in_s = if is_in_scale(p, self.key_pc, self.scale) {
                    "in-scale"
                } else {
                    "chromatic"
                };
                format!("{} {} ({})", midi_note_name(p, self.flats()), ev.duration.short_label(), in_s)
            }
            None => String::from("Rest"),
        }
    }

    pub fn chords_summary(&self) -> String {
        let f = self.flats();
        format!(
            "{} - {} - {} - {}",
            self.chords[0].symbol(f),
            self.chords[1].symbol(f),
            self.chords[2].symbol(f),
            self.chords[3].symbol(f),
        )
    }

    // ---- Real Industry File Export & Import Operations ----

    pub fn export_midi_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = export::export_midi_bytes(self);
        fs.write_file(DEFAULT_MIDI_PATH, &bytes)?;
        self.status = format!("Exported MIDI ({} B) -> {}", bytes.len(), DEFAULT_MIDI_PATH);
        Ok(bytes.len())
    }

    pub fn export_abc_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let abc = export::export_abc_text(self);
        let bytes = abc.as_bytes();
        fs.write_file(DEFAULT_ABC_PATH, bytes)?;
        self.status = format!("Exported ABC ({} B) -> {}", bytes.len(), DEFAULT_ABC_PATH);
        Ok(bytes.len())
    }

    pub fn import_midi_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let bytes = fs.read_file(DEFAULT_MIDI_PATH, 512 * 1024)?;
        self.push_undo();
        let count = export::import_midi_bytes(&bytes, self)?;
        self.playing = false;
        self.selected_step = 0;
        self.playhead_step = 0;
        self.last_audition_midi = self.steps[0].pitch;
        self.status = format!(
            "Imported {} notes ({} BPM) <- {}",
            count, self.bpm, DEFAULT_MIDI_PATH
        );
        Ok(count)
    }

    pub fn export_wav_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = export::export_wav_bytes(self);
        fs.write_file(DEFAULT_WAV_PATH, &bytes)?;
        self.status = format!("Exported 16-bit WAV ({} KiB) -> {}", bytes.len() / 1024, DEFAULT_WAV_PATH);
        Ok(bytes.len())
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = export::export_pdf_bytes(self);
        fs.write_file(DEFAULT_PDF_PATH, &bytes)?;
        self.status = format!("Exported A4 Sheet PDF ({} B) -> {}", bytes.len(), DEFAULT_PDF_PATH);
        Ok(bytes.len())
    }

    pub fn save_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let text = export::serialize_score_json(self);
        let bytes = text.as_bytes();
        fs.write_file(DEFAULT_JSON_PATH, bytes)?;
        self.status = format!("Saved project ({} B) -> {}", bytes.len(), DEFAULT_JSON_PATH);
        Ok(bytes.len())
    }

    pub fn load_json_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let bytes = fs.read_file(DEFAULT_JSON_PATH, 256 * 1024)?;
        let text = core::str::from_utf8(&bytes).map_err(|_| String::from("Invalid UTF-8 JSON"))?;
        let loaded = export::parse_score_json(text)?;
        self.push_undo();
        self.title = loaded.title;
        self.key_pc = loaded.key_pc;
        self.scale = loaded.scale;
        self.bpm = loaded.bpm;
        self.chords = loaded.chords;
        self.steps = loaded.steps;
        self.selected_step = 0;
        self.playhead_step = 0;
        self.playing = false;
        self.last_audition_midi = self.steps[0].pitch;
        self.status = format!("Loaded '{}' <- {}", self.title, DEFAULT_JSON_PATH);
        Ok(())
    }
}

/// Preloaded **Dawn Prelude in C Major · 112 BPM** (4 bars × 4 beats, chords C - G - Am - F).
/// Spans `G4 (67)` through `A5 (81)` with Quarter, Eighth, Half notes, Rests, upward & downward
/// stems, and a crisp ledger line at `A5`.
pub const fn dawn_prelude_steps() -> [StepEvent; NUM_STEPS] {
    [
        // Bar 1 (C): E5 Qtr, G5 8th, C5 Qtr, G4 Qtr
        StepEvent::note(76, NoteDuration::Quarter), // E5
        StepEvent::note(79, NoteDuration::Eighth),  // G5
        StepEvent::note(72, NoteDuration::Quarter), // C5
        StepEvent::note(67, NoteDuration::Quarter), // G4 (stem up!)
        // Bar 2 (G): B4 Qtr, D5 8th, G5 Half, Rest
        StepEvent::note(71, NoteDuration::Quarter), // B4
        StepEvent::note(74, NoteDuration::Eighth),  // D5
        StepEvent::note(79, NoteDuration::Half),    // G5 (hollow half note!)
        StepEvent::rest(),
        // Bar 3 (Am): E5 Qtr, A5 8th (ledger line!), G5 Qtr, E5 8th
        StepEvent::note(76, NoteDuration::Quarter), // E5
        StepEvent::note(81, NoteDuration::Eighth),  // A5 (above staff ledger line!)
        StepEvent::note(79, NoteDuration::Quarter), // G5
        StepEvent::note(76, NoteDuration::Eighth),  // E5
        // Bar 4 (F): F5 Qtr, A5 8th, E5 Half, Rest
        StepEvent::note(77, NoteDuration::Quarter), // F5
        StepEvent::note(81, NoteDuration::Eighth),  // A5
        StepEvent::note(76, NoteDuration::Half),    // E5
        StepEvent::rest(),
    ]
}
