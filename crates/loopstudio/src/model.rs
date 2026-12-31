//! LoopStudio Pro — Core project model, 8-track 16-step sequencer, 2-octave Piano Roll,
//! 4 song patterns, 4 curated beat presets, 16-level Undo/Redo, `.loop.json` codec,
//! and Standard MIDI File (`.mid`) export/import via `studio_io`.
//!
//! 100% pure-Rust `no_std + alloc`, heap-friendly and 64 KiB stack safe.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{
    format,
    string::String,
    vec,
    vec::Vec,
};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::{decode_midi, encode_midi, MidiNote};

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

pub const NUM_TRACKS: usize = 8;
pub const NUM_STEPS: usize = 16;
pub const NUM_PATTERNS: usize = 4;
pub const NUM_PIANO_NOTES: usize = 24; // 2 octaves: C3 (48) .. B4 (71)
pub const PIANO_BASE_MIDI: u8 = 48;    // C3
pub const MAX_UNDO: usize = 16;
pub const MIDI_PPQ: u16 = 480;         // 120 ticks per 16th step

pub const TRACK_KICK: usize = 0;
pub const TRACK_SNARE: usize = 1;
pub const TRACK_HIHAT: usize = 2;
pub const TRACK_CLAP: usize = 3;
pub const TRACK_BASS: usize = 4;
pub const TRACK_LEAD: usize = 5;
pub const TRACK_PAD: usize = 6;
pub const TRACK_PERC: usize = 7;

pub const TRACK_NAMES: [&str; NUM_TRACKS] = [
    "Kick",
    "Snare",
    "Hi-Hat",
    "Clap",
    "Sub Bass",
    "Synth Lead",
    "Chord Pad",
    "Perc",
];

pub const PATTERN_NAMES: [&str; NUM_PATTERNS] = ["A", "B", "C", "D"];

pub const PRESET_NAMES: [&str; 4] = [
    "Synthwave",
    "Lo-Fi Hip-Hop",
    "Techno",
    "Chiptune",
];

pub const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

#[inline]
pub fn is_melodic_track(track: usize) -> bool {
    matches!(track, TRACK_BASS | TRACK_LEAD | TRACK_PAD)
}

#[inline]
pub fn is_black_key(semitone: usize) -> bool {
    matches!(semitone % 12, 1 | 3 | 6 | 8 | 10)
}

pub fn note_label(semitone: usize) -> String {
    let oct = 3 + (semitone / 12);
    format!("{}{}", NOTE_NAMES[semitone % 12], oct)
}

/// Step velocity / accent level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StepLevel {
    Off = 0,
    Soft = 1,
    Normal = 2,
    Accent = 3,
}

impl StepLevel {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Soft,
            2 => Self::Normal,
            3 => Self::Accent,
            _ => Self::Off,
        }
    }

    /// Click cycle: Off -> Normal -> Accent -> Soft -> Off.
    pub fn cycle_click(self) -> Self {
        match self {
            Self::Off => Self::Normal,
            Self::Normal => Self::Accent,
            Self::Accent => Self::Soft,
            Self::Soft => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Soft => "Soft",
            Self::Normal => "Normal",
            Self::Accent => "Accent",
        }
    }

    /// Q8 amplitude multiplier (`0..=255`).
    pub fn gain_q8(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Soft => 118,
            Self::Normal => 196,
            Self::Accent => 255,
        }
    }

    /// MIDI velocity (`0..=127`).
    pub fn midi_velocity(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Soft => 56,
            Self::Normal => 100,
            Self::Accent => 127,
        }
    }

    pub fn from_midi_velocity(vel: u8) -> Self {
        if vel == 0 {
            Self::Off
        } else if vel <= 68 {
            Self::Soft
        } else if vel <= 112 {
            Self::Normal
        } else {
            Self::Accent
        }
    }
}

/// Synth oscillator waveform for tonal tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SynthWave {
    Saw = 0,
    Square = 1,
    Triangle = 2,
    Sine = 3,
}

impl SynthWave {
    #[cfg(not(target_os = "none"))]
    pub const ALL: [SynthWave; 4] = [
        SynthWave::Saw,
        SynthWave::Square,
        SynthWave::Triangle,
        SynthWave::Sine,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Square,
            2 => Self::Triangle,
            3 => Self::Sine,
            _ => Self::Saw,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        let lower = s.to_ascii_lowercase();
        match lower.trim() {
            "saw" | "sawtooth" => Some(Self::Saw),
            "sqr" | "square" | "pulse" => Some(Self::Square),
            "tri" | "triangle" => Some(Self::Triangle),
            "sin" | "sine" => Some(Self::Sine),
            _ => None,
        }
    }

    pub fn cycle(self) -> Self {
        Self::from_u8(((self as u8) + 1) % 4)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Saw => "Saw",
            Self::Square => "Square",
            Self::Triangle => "Triangle",
            Self::Sine => "Sine",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Saw => "Saw",
            Self::Square => "Sqr",
            Self::Triangle => "Tri",
            Self::Sine => "Sin",
        }
    }
}

/// ADSR envelope settings (in milliseconds & sustain percentage).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Adsr {
    pub attack_ms: u16,
    pub decay_ms: u16,
    pub sustain_pct: u8,
    pub release_ms: u16,
}

/// Single step cell on a track.
/// For drum tracks, `level` triggers the drum synth.
/// For melodic tracks, `notes_mask` bit `k` (`0..24`) represents MIDI pitch `48 + k` (C3..B4),
/// supporting both single-note leads/bass and polyphonic chords!
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepCell {
    pub level: StepLevel,
    pub notes_mask: u32,
}

impl StepCell {
    pub const EMPTY: Self = Self {
        level: StepLevel::Off,
        notes_mask: 0,
    };

    pub fn drum(level: StepLevel) -> Self {
        Self { level, notes_mask: 0 }
    }

    pub fn note(level: StepLevel, semitone: u8) -> Self {
        let bit = if (semitone as usize) < NUM_PIANO_NOTES {
            1u32 << semitone
        } else {
            1u32 << 12
        };
        Self { level, notes_mask: bit }
    }

    pub fn chord(level: StepLevel, semitones: &[u8]) -> Self {
        let mut mask = 0u32;
        for &s in semitones {
            if (s as usize) < NUM_PIANO_NOTES {
                mask |= 1u32 << s;
            }
        }
        Self { level, notes_mask: mask }
    }
}

/// 8-track × 16-step beat pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    pub steps: [[StepCell; NUM_STEPS]; NUM_TRACKS],
}

impl Pattern {
    pub fn empty() -> Self {
        Self {
            steps: [[StepCell::EMPTY; NUM_STEPS]; NUM_TRACKS],
        }
    }

    pub fn active_step_count(&self) -> usize {
        let mut c = 0usize;
        for tr in 0..NUM_TRACKS {
            for st in 0..NUM_STEPS {
                if self.steps[tr][st].level != StepLevel::Off {
                    c += 1;
                }
            }
        }
        c
    }
}

/// Per-track mixer & synth parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackConfig {
    pub name: String,
    pub muted: bool,
    pub solo: bool,
    pub volume: u8, // 0..=100
    pub pan: i8,    // -50..=50
    pub wave: SynthWave,
    pub adsr: Adsr,
    pub default_note: u8, // semitone offset 0..24 for melodic quick-toggle
}

impl TrackConfig {
    pub fn default_tracks() -> Vec<TrackConfig> {
        vec![
            TrackConfig {
                name: String::from(TRACK_NAMES[0]),
                muted: false, solo: false, volume: 92, pan: 0,
                wave: SynthWave::Sine,
                adsr: Adsr { attack_ms: 2, decay_ms: 180, sustain_pct: 0, release_ms: 60 },
                default_note: 0,
            },
            TrackConfig {
                name: String::from(TRACK_NAMES[1]),
                muted: false, solo: false, volume: 84, pan: -4,
                wave: SynthWave::Triangle,
                adsr: Adsr { attack_ms: 2, decay_ms: 140, sustain_pct: 0, release_ms: 40 },
                default_note: 2,
            },
            TrackConfig {
                name: String::from(TRACK_NAMES[2]),
                muted: false, solo: false, volume: 72, pan: 16,
                wave: SynthWave::Square,
                adsr: Adsr { attack_ms: 1, decay_ms: 55, sustain_pct: 0, release_ms: 20 },
                default_note: 6,
            },
            TrackConfig {
                name: String::from(TRACK_NAMES[3]),
                muted: false, solo: false, volume: 78, pan: 10,
                wave: SynthWave::Saw,
                adsr: Adsr { attack_ms: 2, decay_ms: 130, sustain_pct: 0, release_ms: 40 },
                default_note: 3,
            },
            TrackConfig {
                name: String::from(TRACK_NAMES[4]),
                muted: false, solo: false, volume: 86, pan: 0,
                wave: SynthWave::Saw,
                adsr: Adsr { attack_ms: 6, decay_ms: 140, sustain_pct: 68, release_ms: 70 },
                default_note: 9, // A3 (rendered with sub-octave A2)
            },
            TrackConfig {
                name: String::from(TRACK_NAMES[5]),
                muted: false, solo: false, volume: 76, pan: -14,
                wave: SynthWave::Saw,
                adsr: Adsr { attack_ms: 8, decay_ms: 120, sustain_pct: 58, release_ms: 95 },
                default_note: 12, // C4
            },
            TrackConfig {
                name: String::from(TRACK_NAMES[6]),
                muted: false, solo: false, volume: 68, pan: 14,
                wave: SynthWave::Triangle,
                adsr: Adsr { attack_ms: 28, decay_ms: 220, sustain_pct: 72, release_ms: 180 },
                default_note: 12, // C4
            },
            TrackConfig {
                name: String::from(TRACK_NAMES[7]),
                muted: false, solo: false, volume: 70, pan: -20,
                wave: SynthWave::Triangle,
                adsr: Adsr { attack_ms: 2, decay_ms: 90, sustain_pct: 0, release_ms: 30 },
                default_note: 8,
            },
        ]
    }
}

/// Master DSP FX settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MasterFx {
    pub filter_enabled: bool,
    pub filter_cutoff: u8,  // 10..=100
    pub filter_res: u8,     // 0..=85
    pub delay_enabled: bool,
    pub delay_mix: u8,      // 0..=70
    pub delay_feedback: u8, // 0..=75
}

impl Default for MasterFx {
    fn default() -> Self {
        Self {
            filter_enabled: true,
            filter_cutoff: 78,
            filter_res: 24,
            delay_enabled: true,
            delay_mix: 30,
            delay_feedback: 38,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Sequencer,
    PianoRoll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    Pattern,
    Song,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeatPreset {
    Synthwave = 0,
    LoFi = 1,
    Techno = 2,
    Chiptune = 3,
}

impl BeatPreset {
    pub const ALL: [BeatPreset; 4] = [
        BeatPreset::Synthwave,
        BeatPreset::LoFi,
        BeatPreset::Techno,
        BeatPreset::Chiptune,
    ];

    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::LoFi,
            2 => Self::Techno,
            3 => Self::Chiptune,
            _ => Self::Synthwave,
        }
    }

    pub fn label(self) -> &'static str {
        PRESET_NAMES[self as usize]
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Synthwave => "Synthwave",
            Self::LoFi => "Lo-Fi",
            Self::Techno => "Techno",
            Self::Chiptune => "Chiptune",
        }
    }
}

/// Undo/Redo snapshot of editable musical state (heap-allocated inside `Vec`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSnapshot {
    pub bpm: u16,
    pub swing: u8,
    pub active_pattern: usize,
    pub arrangement: [u8; 4],
    pub tracks: Vec<TrackConfig>,
    pub patterns: Vec<Pattern>,
    pub fx: MasterFx,
}

/// Full LoopStudio Pro project & UI state.
pub struct Project {
    pub name: String,
    pub bpm: u16,              // 60..=200
    pub swing: u8,             // 0..=50 (%)
    pub sample_rate: u32,      // 22050 or 44100
    pub active_pattern: usize, // 0..4 (A..D)
    pub arrangement: [u8; 4],  // e.g. [0, 0, 1, 2] -> A-A-B-C
    pub play_mode: PlayMode,
    pub view_mode: ViewMode,
    pub selected_track: usize, // 0..8
    pub active_preset: Option<BeatPreset>,
    pub tracks: Vec<TrackConfig>,
    pub patterns: Vec<Pattern>,
    pub fx: MasterFx,
    pub playing: bool,
    pub current_step: usize,   // 0..16
    pub current_bar: usize,    // 0..4 (for Song mode)
    pub filename: String,
    pub filename_focused: bool,
    pub status: String,
    pub status_ok: bool,
    pub audio_dirty: bool,
    pub track_vu: [u8; NUM_TRACKS],
    pub master_peak: i16,
    pub master_rms: i16,
    pub scope_l: Vec<i16>,
    pub scope_r: Vec<i16>,
    pub home_files: Vec<FileListEntry>,
    pub selected_file: Option<usize>,
    pub file_scroll: usize,
    pub sem_log: SemanticLogger,
    rng_state: u64,
    undo_stack: Vec<ProjectSnapshot>,
    redo_stack: Vec<ProjectSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileListEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
}

impl Project {
    pub fn new_default() -> Self {
        let mut p = Self {
            name: String::from("Synthwave Neon"),
            bpm: 118,
            swing: 0,
            sample_rate: 22_050,
            active_pattern: 0,
            arrangement: [0, 0, 1, 2],
            play_mode: PlayMode::Pattern,
            view_mode: ViewMode::Sequencer,
            selected_track: TRACK_LEAD,
            active_preset: Some(BeatPreset::Synthwave),
            tracks: TrackConfig::default_tracks(),
            patterns: vec![
                Pattern::empty(),
                Pattern::empty(),
                Pattern::empty(),
                Pattern::empty(),
            ],
            fx: MasterFx::default(),
            playing: false,
            current_step: 0,
            current_bar: 0,
            filename: String::from("beat"),
            filename_focused: false,
            status: String::from("Synthwave 118 BPM preloaded — press Space to play"),
            status_ok: true,
            audio_dirty: true,
            track_vu: [0; NUM_TRACKS],
            master_peak: 0,
            master_rms: 0,
            scope_l: vec![0; 128],
            scope_r: vec![0; 128],
            home_files: Vec::new(),
            selected_file: None,
            file_scroll: 0,
            sem_log: SemanticLogger::new("loopstudio"),
            rng_state: 0x5EED_1009_C0DE_BEEF,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        p.apply_preset_inner(BeatPreset::Synthwave);
        p.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "loopstudio",
            &format!("preset=Synthwave bpm={} sr={}", p.bpm, p.sample_rate),
        );
        p
    }

    pub fn snapshot(&self) -> ProjectSnapshot {
        ProjectSnapshot {
            bpm: self.bpm,
            swing: self.swing,
            active_pattern: self.active_pattern,
            arrangement: self.arrangement,
            tracks: self.tracks.clone(),
            patterns: self.patterns.clone(),
            fx: self.fx,
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            self.status_ok = false;
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.snapshot());
        self.restore_snapshot(prev);
        self.status = format!("Undo ({} left)", self.undo_stack.len());
        self.status_ok = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            self.status_ok = false;
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.restore_snapshot(next);
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        self.status_ok = true;
        true
    }

    fn restore_snapshot(&mut self, snap: ProjectSnapshot) {
        self.bpm = snap.bpm;
        self.swing = snap.swing;
        self.active_pattern = snap.active_pattern.min(NUM_PATTERNS - 1);
        self.arrangement = snap.arrangement;
        self.tracks = snap.tracks;
        self.patterns = snap.patterns;
        self.fx = snap.fx;
        self.audio_dirty = true;
    }

    pub fn pattern(&self) -> &Pattern {
        &self.patterns[self.active_pattern]
    }

    pub fn arrangement_label(&self) -> String {
        format!(
            "{}-{}-{}-{}",
            PATTERN_NAMES[(self.arrangement[0] as usize) % NUM_PATTERNS],
            PATTERN_NAMES[(self.arrangement[1] as usize) % NUM_PATTERNS],
            PATTERN_NAMES[(self.arrangement[2] as usize) % NUM_PATTERNS],
            PATTERN_NAMES[(self.arrangement[3] as usize) % NUM_PATTERNS],
        )
    }

    pub fn is_track_audible(&self, track: usize) -> bool {
        if track >= NUM_TRACKS {
            return false;
        }
        let any_solo = self.tracks.iter().any(|t| t.solo);
        if any_solo {
            self.tracks[track].solo
        } else {
            !self.tracks[track].muted
        }
    }

    pub fn select_track(&mut self, track: usize) {
        if track < NUM_TRACKS {
            self.selected_track = track;
            self.status = format!(
                "Selected {} (Vol {}%, Pan {})",
                self.tracks[track].name,
                self.tracks[track].volume,
                format_pan(self.tracks[track].pan)
            );
            self.status_ok = true;
        }
    }

    pub fn ensure_melodic_selected(&mut self) {
        if !is_melodic_track(self.selected_track) {
            self.selected_track = TRACK_LEAD;
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.view_mode = mode;
        if mode == ViewMode::PianoRoll {
            self.ensure_melodic_selected();
            self.status = format!(
                "Piano Roll — {} (C3–B4)",
                self.tracks[self.selected_track].name
            );
        } else {
            self.status = format!(
                "16-Step Sequencer — Pattern {}",
                PATTERN_NAMES[self.active_pattern]
            );
        }
        self.status_ok = true;
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        if self.playing {
            self.status = format!(
                "Playing {} @ {} BPM (Swing {}%)",
                if self.play_mode == PlayMode::Song {
                    self.arrangement_label()
                } else {
                    format!("Pattern {}", PATTERN_NAMES[self.active_pattern])
                },
                self.bpm,
                self.swing
            );
        } else {
            self.status = String::from("Stopped");
        }
        self.status_ok = true;
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.current_step = 0;
        self.current_bar = 0;
        self.track_vu = [0; NUM_TRACKS];
        self.status = String::from("Stopped");
        self.status_ok = true;
    }

    pub fn adjust_bpm(&mut self, delta: i32) {
        let next = (self.bpm as i32 + delta).clamp(60, 200) as u16;
        if next != self.bpm {
            self.push_undo();
            self.bpm = next;
            self.audio_dirty = true;
            self.status = format!("Tempo: {} BPM", self.bpm);
            self.status_ok = true;
        }
    }

    pub fn set_bpm(&mut self, bpm: u16) {
        let next = bpm.clamp(60, 200);
        if next != self.bpm {
            self.push_undo();
            self.bpm = next;
            self.audio_dirty = true;
            self.status = format!("Tempo: {} BPM", self.bpm);
            self.status_ok = true;
        }
    }

    pub fn adjust_swing(&mut self, delta: i32) {
        let next = (self.swing as i32 + delta).clamp(0, 50) as u8;
        if next != self.swing {
            self.push_undo();
            self.swing = next;
            self.audio_dirty = true;
            self.status = format!("Swing: {}%", self.swing);
            self.status_ok = true;
        }
    }

    pub fn set_swing(&mut self, swing: u8) {
        let next = swing.clamp(0, 50);
        if next != self.swing {
            self.push_undo();
            self.swing = next;
            self.audio_dirty = true;
            self.status = format!("Swing: {}%", self.swing);
            self.status_ok = true;
        }
    }

    pub fn select_pattern(&mut self, pat: usize) {
        if pat < NUM_PATTERNS {
            self.active_pattern = pat;
            self.audio_dirty = true;
            self.status = format!(
                "Pattern {} ({} active steps)",
                PATTERN_NAMES[pat],
                self.patterns[pat].active_step_count()
            );
            self.status_ok = true;
        }
    }

    pub fn cycle_arrangement_slot(&mut self, slot: usize) {
        if slot < 4 {
            self.push_undo();
            self.arrangement[slot] = (self.arrangement[slot] + 1) % (NUM_PATTERNS as u8);
            self.audio_dirty = true;
            self.status = format!("Song chain: {}", self.arrangement_label());
            self.status_ok = true;
        }
    }

    pub fn set_arrangement_from_str(&mut self, text: &str) -> bool {
        let mut out = [0u8; 4];
        let mut idx = 0usize;
        for ch in text.chars() {
            let p = match ch.to_ascii_uppercase() {
                'A' => Some(0u8),
                'B' => Some(1u8),
                'C' => Some(2u8),
                'D' => Some(3u8),
                _ => None,
            };
            if let Some(v) = p {
                if idx < 4 {
                    out[idx] = v;
                    idx += 1;
                }
            }
        }
        if idx == 4 {
            self.push_undo();
            self.arrangement = out;
            self.audio_dirty = true;
            self.status = format!("Song chain: {}", self.arrangement_label());
            self.status_ok = true;
            true
        } else {
            false
        }
    }

    pub fn toggle_play_mode(&mut self) {
        self.play_mode = match self.play_mode {
            PlayMode::Pattern => PlayMode::Song,
            PlayMode::Song => PlayMode::Pattern,
        };
        self.current_bar = 0;
        self.audio_dirty = true;
        self.status = match self.play_mode {
            PlayMode::Pattern => format!("Mode: Pattern {}", PATTERN_NAMES[self.active_pattern]),
            PlayMode::Song => format!("Mode: Song ({})", self.arrangement_label()),
        };
        self.status_ok = true;
    }

    pub fn toggle_sample_rate(&mut self) {
        self.sample_rate = if self.sample_rate == 22_050 { 44_100 } else { 22_050 };
        self.audio_dirty = true;
        self.status = format!("Audio sample rate: {} Hz", self.sample_rate);
        self.status_ok = true;
    }

    pub fn toggle_mute(&mut self, track: usize) {
        if track < NUM_TRACKS {
            self.push_undo();
            self.tracks[track].muted = !self.tracks[track].muted;
            self.audio_dirty = true;
            self.status = format!(
                "{}: {}",
                self.tracks[track].name,
                if self.tracks[track].muted { "Muted" } else { "Unmuted" }
            );
            self.status_ok = true;
        }
    }

    pub fn toggle_solo(&mut self, track: usize) {
        if track < NUM_TRACKS {
            self.push_undo();
            self.tracks[track].solo = !self.tracks[track].solo;
            self.audio_dirty = true;
            self.status = format!(
                "{}: {}",
                self.tracks[track].name,
                if self.tracks[track].solo { "Solo ON" } else { "Solo OFF" }
            );
            self.status_ok = true;
        }
    }

    pub fn adjust_track_volume(&mut self, track: usize, delta: i32) {
        if track < NUM_TRACKS {
            let next = (self.tracks[track].volume as i32 + delta).clamp(0, 100) as u8;
            if next != self.tracks[track].volume {
                self.push_undo();
                self.tracks[track].volume = next;
                self.audio_dirty = true;
                self.status = format!("{} volume: {}%", self.tracks[track].name, next);
                self.status_ok = true;
            }
        }
    }

    pub fn adjust_track_pan(&mut self, track: usize, delta: i32) {
        if track < NUM_TRACKS {
            let next = (self.tracks[track].pan as i32 + delta).clamp(-50, 50) as i8;
            if next != self.tracks[track].pan {
                self.push_undo();
                self.tracks[track].pan = next;
                self.audio_dirty = true;
                self.status = format!("{} pan: {}", self.tracks[track].name, format_pan(next));
                self.status_ok = true;
            }
        }
    }

    pub fn cycle_track_pan(&mut self, track: usize) {
        if track < NUM_TRACKS {
            let cur = self.tracks[track].pan;
            let next = if cur < -15 {
                0
            } else if cur <= 15 {
                30
            } else {
                -30
            };
            self.push_undo();
            self.tracks[track].pan = next;
            self.audio_dirty = true;
            self.status = format!("{} pan: {}", self.tracks[track].name, format_pan(next));
            self.status_ok = true;
        }
    }

    pub fn set_track_wave(&mut self, track: usize, wave: SynthWave) {
        if track < NUM_TRACKS {
            self.push_undo();
            self.tracks[track].wave = wave;
            self.audio_dirty = true;
            self.status = format!("{} waveform: {}", self.tracks[track].name, wave.label());
            self.status_ok = true;
        }
    }

    pub fn cycle_selected_wave(&mut self) {
        let tr = if is_melodic_track(self.selected_track) {
            self.selected_track
        } else {
            TRACK_LEAD
        };
        let next = self.tracks[tr].wave.cycle();
        self.set_track_wave(tr, next);
    }

    /// Cycle step velocity in Sequencer view (Off -> Normal -> Accent -> Soft -> Off).
    pub fn cycle_step(&mut self, track: usize, step: usize) {
        if track >= NUM_TRACKS || step >= NUM_STEPS {
            return;
        }
        self.push_undo();
        let def_note = self.tracks[track].default_note;
        let cell = &mut self.patterns[self.active_pattern].steps[track][step];
        cell.level = cell.level.cycle_click();
        if cell.level != StepLevel::Off && is_melodic_track(track) && cell.notes_mask == 0 {
            if track == TRACK_PAD {
                // Default A-minor triad on Chord Pad
                cell.notes_mask = (1u32 << 9) | (1u32 << 12) | (1u32 << 16);
            } else {
                cell.notes_mask = 1u32 << (def_note as usize).min(NUM_PIANO_NOTES - 1);
            }
        }
        let lvl = cell.level;
        self.audio_dirty = true;
        self.status = format!(
            "{} Step {} -> {}",
            self.tracks[track].name,
            step + 1,
            lvl.label()
        );
        self.status_ok = true;
    }

    /// Directly set step level (used by right-click clear and semantic actions).
    pub fn set_step_level(&mut self, track: usize, step: usize, level: StepLevel) {
        if track >= NUM_TRACKS || step >= NUM_STEPS {
            return;
        }
        self.push_undo();
        let def_note = self.tracks[track].default_note;
        let cell = &mut self.patterns[self.active_pattern].steps[track][step];
        cell.level = level;
        if level != StepLevel::Off && is_melodic_track(track) && cell.notes_mask == 0 {
            cell.notes_mask = 1u32 << (def_note as usize).min(NUM_PIANO_NOTES - 1);
        }
        self.audio_dirty = true;
        self.status = format!(
            "{} Step {} -> {}",
            self.tracks[track].name,
            step + 1,
            level.label()
        );
        self.status_ok = true;
    }

    /// Toggle a specific Piano Roll note (`semitone: 0..24`, C3..B4) at `(track, step)`.
    pub fn toggle_piano_note(&mut self, track: usize, step: usize, semitone: usize) {
        if !is_melodic_track(track) || step >= NUM_STEPS || semitone >= NUM_PIANO_NOTES {
            return;
        }
        self.push_undo();
        let bit = 1u32 << semitone;
        let cell = &mut self.patterns[self.active_pattern].steps[track][step];
        let added = if cell.level == StepLevel::Off {
            cell.notes_mask = bit;
            cell.level = StepLevel::Normal;
            true
        } else if (cell.notes_mask & bit) != 0 {
            cell.notes_mask &= !bit;
            if cell.notes_mask == 0 {
                cell.level = StepLevel::Off;
            }
            false
        } else {
            cell.notes_mask |= bit;
            true
        };
        self.audio_dirty = true;
        self.status = format!(
            "{} {} @ step {} {}",
            self.tracks[track].name,
            note_label(semitone),
            step + 1,
            if added { "ON" } else { "OFF" }
        );
        self.status_ok = true;
    }

    pub fn clear_current_pattern(&mut self) {
        self.push_undo();
        self.patterns[self.active_pattern] = Pattern::empty();
        self.active_preset = None;
        self.audio_dirty = true;
        self.status = format!("Cleared Pattern {}", PATTERN_NAMES[self.active_pattern]);
        self.status_ok = true;
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    /// Generate a musical A-minor pentatonic / groove beat in the current pattern.
    pub fn randomize_current_pattern(&mut self) {
        self.push_undo();
        let mut pat = Pattern::empty();
        // Scale semitones in C3..B4 (A minor pentatonic: A3=9, C4=12, D4=14, E4=16, G4=19, A4=21)
        const BASS_SCALE: [u8; 5] = [0, 4, 7, 9, 12]; // C3, E3, G3, A3, C4
        const LEAD_SCALE: [u8; 6] = [9, 12, 14, 16, 19, 21];
        const CHORDS: [[u8; 3]; 4] = [
            [9, 12, 16],  // Am
            [5, 9, 12],   // F
            [0, 4, 7],    // C
            [7, 11, 14],  // G
        ];

        // Kick: strong beat 1, groove syncopation
        pat.steps[TRACK_KICK][0] = StepCell::drum(StepLevel::Accent);
        for s in 1..NUM_STEPS {
            let r = (self.next_rand() % 100) as u8;
            if (s % 4 == 0 && r < 68) || ((s == 6 || s == 10 || s == 14) && r < 45) {
                pat.steps[TRACK_KICK][s] = StepCell::drum(if r < 25 { StepLevel::Accent } else { StepLevel::Normal });
            }
        }
        // Snare on 4 & 12 plus optional ghost note
        pat.steps[TRACK_SNARE][4] = StepCell::drum(StepLevel::Accent);
        pat.steps[TRACK_SNARE][12] = StepCell::drum(StepLevel::Accent);
        if self.next_rand() % 2 == 0 {
            pat.steps[TRACK_SNARE][15] = StepCell::drum(StepLevel::Soft);
        }
        // Hi-Hat groove
        let dense_hats = (self.next_rand() % 2) == 0;
        for s in 0..NUM_STEPS {
            if dense_hats || s % 2 == 0 {
                let r = (self.next_rand() % 100) as u8;
                if r < 78 {
                    let lvl = if s % 4 == 2 { StepLevel::Accent } else if s % 2 == 1 { StepLevel::Soft } else { StepLevel::Normal };
                    pat.steps[TRACK_HIHAT][s] = StepCell::drum(lvl);
                }
            }
        }
        // Clap accent on 12 or 4+12
        if self.next_rand() % 2 == 0 {
            pat.steps[TRACK_CLAP][4] = StepCell::drum(StepLevel::Normal);
        }
        pat.steps[TRACK_CLAP][12] = StepCell::drum(StepLevel::Accent);
        // Perc syncopation
        for &s in &[2usize, 7, 11, 14] {
            if self.next_rand() % 3 != 0 {
                pat.steps[TRACK_PERC][s] = StepCell::drum(StepLevel::Normal);
            }
        }
        // Sub Bass
        for s in (0..NUM_STEPS).step_by(2) {
            if s == 0 || (self.next_rand() % 100) < 55 {
                let note = BASS_SCALE[(self.next_rand() as usize) % BASS_SCALE.len()];
                let lvl = if s % 4 == 0 { StepLevel::Accent } else { StepLevel::Normal };
                pat.steps[TRACK_BASS][s] = StepCell::note(lvl, note);
            }
        }
        // Synth Lead melody
        for s in 0..NUM_STEPS {
            if (self.next_rand() % 100) < 42 {
                let note = LEAD_SCALE[(self.next_rand() as usize) % LEAD_SCALE.len()];
                let lvl = if s % 4 == 0 { StepLevel::Accent } else { StepLevel::Normal };
                pat.steps[TRACK_LEAD][s] = StepCell::note(lvl, note);
            }
        }
        // Chord Pad on beats 1 and 9
        let c0 = CHORDS[(self.next_rand() as usize) % CHORDS.len()];
        let c1 = CHORDS[(self.next_rand() as usize) % CHORDS.len()];
        pat.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Normal, &c0);
        pat.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Normal, &c1);

        self.patterns[self.active_pattern] = pat;
        self.active_preset = None;
        self.audio_dirty = true;
        self.status = format!(
            "Randomized Pattern {} ({} steps)",
            PATTERN_NAMES[self.active_pattern],
            self.patterns[self.active_pattern].active_step_count()
        );
        self.status_ok = true;
    }

    // --- Master FX controls ---
    pub fn toggle_filter(&mut self) {
        self.push_undo();
        self.fx.filter_enabled = !self.fx.filter_enabled;
        self.audio_dirty = true;
        self.status = format!("Lowpass Filter: {}", if self.fx.filter_enabled { "ON" } else { "OFF" });
        self.status_ok = true;
    }

    pub fn set_track_volume(&mut self, track: usize, vol: u8) {
        if track < NUM_TRACKS {
            let next = vol.clamp(0, 100);
            if next != self.tracks[track].volume {
                self.push_undo();
                self.tracks[track].volume = next;
                self.audio_dirty = true;
                self.status = format!("{} volume: {}%", self.tracks[track].name, next);
                self.status_ok = true;
            }
        }
    }

    pub fn set_track_pan(&mut self, track: usize, pan: i8) {
        if track < NUM_TRACKS {
            let next = pan.clamp(-50, 50);
            if next != self.tracks[track].pan {
                self.push_undo();
                self.tracks[track].pan = next;
                self.audio_dirty = true;
                self.status = format!("{} pan: {}", self.tracks[track].name, format_pan(next));
                self.status_ok = true;
            }
        }
    }

    pub fn set_filter_cutoff(&mut self, cutoff: u8) {
        let next = cutoff.clamp(10, 100);
        if next != self.fx.filter_cutoff {
            self.push_undo();
            self.fx.filter_cutoff = next;
            self.audio_dirty = true;
            self.status = format!("Filter Cutoff: {}%", next);
            self.status_ok = true;
        }
    }

    pub fn set_filter_res(&mut self, res: u8) {
        let next = res.clamp(0, 85);
        if next != self.fx.filter_res {
            self.push_undo();
            self.fx.filter_res = next;
            self.audio_dirty = true;
            self.status = format!("Filter Resonance: {}%", next);
            self.status_ok = true;
        }
    }

    pub fn set_delay_mix(&mut self, mix: u8) {
        let next = mix.clamp(0, 70);
        if next != self.fx.delay_mix {
            self.push_undo();
            self.fx.delay_mix = next;
            self.audio_dirty = true;
            self.status = format!("Delay Mix: {}%", next);
            self.status_ok = true;
        }
    }

    pub fn set_delay_feedback(&mut self, fb: u8) {
        let next = fb.clamp(0, 75);
        if next != self.fx.delay_feedback {
            self.push_undo();
            self.fx.delay_feedback = next;
            self.audio_dirty = true;
            self.status = format!("Delay Feedback: {}%", next);
            self.status_ok = true;
        }
    }

    pub fn adjust_filter_cutoff(&mut self, delta: i32) {
        let next = (self.fx.filter_cutoff as i32 + delta).clamp(10, 100) as u8;
        if next != self.fx.filter_cutoff {
            self.push_undo();
            self.fx.filter_cutoff = next;
            self.audio_dirty = true;
            self.status = format!("Filter Cutoff: {}%", next);
            self.status_ok = true;
        }
    }

    pub fn adjust_filter_res(&mut self, delta: i32) {
        let next = (self.fx.filter_res as i32 + delta).clamp(0, 85) as u8;
        if next != self.fx.filter_res {
            self.push_undo();
            self.fx.filter_res = next;
            self.audio_dirty = true;
            self.status = format!("Filter Resonance: {}%", next);
            self.status_ok = true;
        }
    }

    pub fn toggle_delay(&mut self) {
        self.push_undo();
        self.fx.delay_enabled = !self.fx.delay_enabled;
        self.audio_dirty = true;
        self.status = format!("Stereo Delay: {}", if self.fx.delay_enabled { "ON" } else { "OFF" });
        self.status_ok = true;
    }

    pub fn adjust_delay_mix(&mut self, delta: i32) {
        let next = (self.fx.delay_mix as i32 + delta).clamp(0, 70) as u8;
        if next != self.fx.delay_mix {
            self.push_undo();
            self.fx.delay_mix = next;
            self.audio_dirty = true;
            self.status = format!("Delay Mix: {}%", next);
            self.status_ok = true;
        }
    }

    pub fn adjust_delay_feedback(&mut self, delta: i32) {
        let next = (self.fx.delay_feedback as i32 + delta).clamp(0, 75) as u8;
        if next != self.fx.delay_feedback {
            self.push_undo();
            self.fx.delay_feedback = next;
            self.audio_dirty = true;
            self.status = format!("Delay Feedback: {}%", next);
            self.status_ok = true;
        }
    }

    /// Load one of the 4 curated beat presets with undo support.
    pub fn load_preset(&mut self, preset: BeatPreset) {
        self.push_undo();
        self.apply_preset_inner(preset);
        self.status = format!("Loaded preset: {} ({} BPM)", preset.label(), self.bpm);
        self.status_ok = true;
    }

    fn apply_preset_inner(&mut self, preset: BeatPreset) {
        self.tracks = TrackConfig::default_tracks();
        self.patterns = vec![
            Pattern::empty(),
            Pattern::empty(),
            Pattern::empty(),
            Pattern::empty(),
        ];
        self.active_pattern = 0;
        self.arrangement = [0, 0, 1, 2];
        self.active_preset = Some(preset);
        self.audio_dirty = true;

        match preset {
            BeatPreset::Synthwave => {
                self.name = String::from("Synthwave Neon");
                self.bpm = 118;
                self.swing = 0;
                self.tracks[TRACK_BASS].wave = SynthWave::Saw;
                self.tracks[TRACK_LEAD].wave = SynthWave::Saw;
                self.tracks[TRACK_PAD].wave = SynthWave::Triangle;
                self.fx = MasterFx {
                    filter_enabled: true,
                    filter_cutoff: 76,
                    filter_res: 26,
                    delay_enabled: true,
                    delay_mix: 32,
                    delay_feedback: 40,
                };
                // Pattern A: Main Synthwave groove (Am -> F)
                let a = &mut self.patterns[0];
                for &s in &[0, 4, 8, 12] { a.steps[TRACK_KICK][s] = StepCell::drum(StepLevel::Accent); }
                a.steps[TRACK_KICK][14] = StepCell::drum(StepLevel::Soft);
                a.steps[TRACK_SNARE][4] = StepCell::drum(StepLevel::Accent);
                a.steps[TRACK_SNARE][12] = StepCell::drum(StepLevel::Accent);
                for s in (0..16).step_by(2) {
                    a.steps[TRACK_HIHAT][s] = StepCell::drum(if s % 4 == 2 { StepLevel::Accent } else { StepLevel::Normal });
                }
                a.steps[TRACK_CLAP][4] = StepCell::drum(StepLevel::Normal);
                a.steps[TRACK_CLAP][12] = StepCell::drum(StepLevel::Accent);
                a.steps[TRACK_PERC][7] = StepCell::drum(StepLevel::Soft);
                a.steps[TRACK_PERC][15] = StepCell::drum(StepLevel::Normal);
                // Rolling 8th bass A3/A4 -> F3/F4
                for s in 0..8 {
                    let n = if s % 2 == 0 { 9 } else { 21 }; // A3 / A4
                    a.steps[TRACK_BASS][s] = StepCell::note(if s % 2 == 0 { StepLevel::Accent } else { StepLevel::Soft }, n);
                }
                for s in 8..16 {
                    let n = if s % 2 == 0 { 5 } else { 17 }; // F3 / F4
                    a.steps[TRACK_BASS][s] = StepCell::note(if s % 2 == 0 { StepLevel::Accent } else { StepLevel::Soft }, n);
                }
                // Synth Lead nostalgic arp
                let lead_a: [(usize, u8, StepLevel); 8] = [
                    (0, 16, StepLevel::Accent), (2, 19, StepLevel::Normal), (4, 21, StepLevel::Accent),
                    (6, 16, StepLevel::Normal), (8, 17, StepLevel::Accent), (10, 16, StepLevel::Normal),
                    (12, 14, StepLevel::Accent), (14, 12, StepLevel::Normal),
                ];
                for (s, n, l) in lead_a { a.steps[TRACK_LEAD][s] = StepCell::note(l, n); }
                // Chord Pad: Am (beat 1), F (beat 9)
                a.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Normal, &[9, 12, 16]);
                a.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Normal, &[5, 9, 12]);

                // Pattern B: Chorus lift (C -> G)
                let b = &mut self.patterns[1];
                for &s in &[0, 4, 8, 12] { b.steps[TRACK_KICK][s] = StepCell::drum(StepLevel::Accent); }
                b.steps[TRACK_KICK][10] = StepCell::drum(StepLevel::Normal);
                b.steps[TRACK_SNARE][4] = StepCell::drum(StepLevel::Accent);
                b.steps[TRACK_SNARE][12] = StepCell::drum(StepLevel::Accent);
                for s in 0..16 {
                    b.steps[TRACK_HIHAT][s] = StepCell::drum(if s % 4 == 2 { StepLevel::Accent } else if s % 2 == 0 { StepLevel::Normal } else { StepLevel::Soft });
                }
                b.steps[TRACK_CLAP][4] = StepCell::drum(StepLevel::Accent);
                b.steps[TRACK_CLAP][12] = StepCell::drum(StepLevel::Accent);
                for s in 0..8 {
                    let n = if s % 2 == 0 { 0 } else { 12 }; // C3 / C4
                    b.steps[TRACK_BASS][s] = StepCell::note(if s % 2 == 0 { StepLevel::Accent } else { StepLevel::Normal }, n);
                }
                for s in 8..16 {
                    let n = if s % 2 == 0 { 7 } else { 19 }; // G3 / G4
                    b.steps[TRACK_BASS][s] = StepCell::note(if s % 2 == 0 { StepLevel::Accent } else { StepLevel::Normal }, n);
                }
                let lead_b: [(usize, u8, StepLevel); 8] = [
                    (0, 19, StepLevel::Accent), (2, 21, StepLevel::Normal), (4, 23, StepLevel::Accent),
                    (6, 19, StepLevel::Normal), (8, 21, StepLevel::Accent), (10, 19, StepLevel::Normal),
                    (12, 16, StepLevel::Accent), (14, 14, StepLevel::Normal),
                ];
                for (s, n, l) in lead_b { b.steps[TRACK_LEAD][s] = StepCell::note(l, n); }
                b.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Accent, &[0, 4, 7, 12]);
                b.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Accent, &[7, 11, 14, 19]);

                // Pattern C: Drum Fill + Turnaround
                let mut c = self.patterns[0].clone();
                c.steps[TRACK_SNARE][13] = StepCell::drum(StepLevel::Normal);
                c.steps[TRACK_SNARE][14] = StepCell::drum(StepLevel::Normal);
                c.steps[TRACK_SNARE][15] = StepCell::drum(StepLevel::Accent);
                c.steps[TRACK_PERC][12] = StepCell::drum(StepLevel::Accent);
                c.steps[TRACK_PERC][14] = StepCell::drum(StepLevel::Accent);
                self.patterns[2] = c;

                // Pattern D: Breakdown (Pad + Bass + soft Hats)
                let d = &mut self.patterns[3];
                d.steps[TRACK_KICK][0] = StepCell::drum(StepLevel::Normal);
                for s in (2..16).step_by(4) { d.steps[TRACK_HIHAT][s] = StepCell::drum(StepLevel::Soft); }
                d.steps[TRACK_BASS][0] = StepCell::note(StepLevel::Normal, 9);
                d.steps[TRACK_BASS][8] = StepCell::note(StepLevel::Normal, 7);
                d.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Accent, &[9, 12, 16, 21]);
                d.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Accent, &[7, 11, 14, 19]);
            }

            BeatPreset::LoFi => {
                self.name = String::from("Lo-Fi Midnight");
                self.bpm = 86;
                self.swing = 28;
                self.tracks[TRACK_BASS].wave = SynthWave::Sine;
                self.tracks[TRACK_LEAD].wave = SynthWave::Triangle;
                self.tracks[TRACK_PAD].wave = SynthWave::Sine;
                self.tracks[TRACK_HIHAT].volume = 58;
                self.fx = MasterFx {
                    filter_enabled: true,
                    filter_cutoff: 56,
                    filter_res: 14,
                    delay_enabled: true,
                    delay_mix: 24,
                    delay_feedback: 34,
                };
                // Pattern A: Dusty Boom-Bap + Dm7 / G7
                let a = &mut self.patterns[0];
                for &(s, l) in &[(0, StepLevel::Accent), (7, StepLevel::Soft), (10, StepLevel::Accent)] {
                    a.steps[TRACK_KICK][s] = StepCell::drum(l);
                }
                a.steps[TRACK_SNARE][4] = StepCell::drum(StepLevel::Accent);
                a.steps[TRACK_SNARE][12] = StepCell::drum(StepLevel::Normal);
                a.steps[TRACK_SNARE][15] = StepCell::drum(StepLevel::Soft);
                for s in (0..16).step_by(2) {
                    a.steps[TRACK_HIHAT][s] = StepCell::drum(if s % 4 == 2 { StepLevel::Normal } else { StepLevel::Soft });
                }
                a.steps[TRACK_PERC][6] = StepCell::drum(StepLevel::Soft);
                a.steps[TRACK_PERC][14] = StepCell::drum(StepLevel::Soft);
                a.steps[TRACK_BASS][0] = StepCell::note(StepLevel::Accent, 2); // D3
                a.steps[TRACK_BASS][6] = StepCell::note(StepLevel::Soft, 5);   // F3
                a.steps[TRACK_BASS][8] = StepCell::note(StepLevel::Accent, 7); // G3
                a.steps[TRACK_BASS][14] = StepCell::note(StepLevel::Soft, 11); // B3
                // Warm jazzy chords
                a.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Normal, &[2, 5, 9, 12]); // Dm7
                a.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Normal, &[7, 11, 14, 17]); // G7
                // Sparse Rhodes melody
                a.steps[TRACK_LEAD][3] = StepCell::note(StepLevel::Soft, 16);
                a.steps[TRACK_LEAD][5] = StepCell::note(StepLevel::Normal, 14);
                a.steps[TRACK_LEAD][11] = StepCell::note(StepLevel::Normal, 19);
                a.steps[TRACK_LEAD][13] = StepCell::note(StepLevel::Soft, 16);

                // Pattern B: Cmaj7 -> Am7 resolution
                let mut b = a.clone();
                b.steps[TRACK_BASS][0] = StepCell::note(StepLevel::Accent, 0);
                b.steps[TRACK_BASS][8] = StepCell::note(StepLevel::Accent, 9);
                b.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Normal, &[0, 4, 7, 11]); // Cmaj7
                b.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Normal, &[9, 12, 16, 19]); // Am7
                b.steps[TRACK_LEAD][2] = StepCell::note(StepLevel::Normal, 19);
                b.steps[TRACK_LEAD][10] = StepCell::note(StepLevel::Normal, 16);
                self.patterns[1] = b;

                // Pattern C: Chill fill
                let mut c = self.patterns[0].clone();
                c.steps[TRACK_KICK][13] = StepCell::drum(StepLevel::Soft);
                c.steps[TRACK_CLAP][12] = StepCell::drum(StepLevel::Soft);
                self.patterns[2] = c;

                // Pattern D: Vinyl intro (chords only + hats)
                let d = &mut self.patterns[3];
                for s in (0..16).step_by(4) { d.steps[TRACK_HIHAT][s] = StepCell::drum(StepLevel::Soft); }
                d.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Normal, &[2, 5, 9, 12]);
                d.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Normal, &[0, 4, 7, 11]);
            }

            BeatPreset::Techno => {
                self.name = String::from("Berlin Techno");
                self.bpm = 128;
                self.swing = 8;
                self.tracks[TRACK_BASS].wave = SynthWave::Saw;
                self.tracks[TRACK_LEAD].wave = SynthWave::Square;
                self.tracks[TRACK_PAD].wave = SynthWave::Saw;
                self.fx = MasterFx {
                    filter_enabled: true,
                    filter_cutoff: 66,
                    filter_res: 48,
                    delay_enabled: true,
                    delay_mix: 28,
                    delay_feedback: 46,
                };
                let a = &mut self.patterns[0];
                for &s in &[0, 4, 8, 12] { a.steps[TRACK_KICK][s] = StepCell::drum(StepLevel::Accent); }
                for &s in &[2, 6, 10, 14] { a.steps[TRACK_HIHAT][s] = StepCell::drum(StepLevel::Accent); }
                for &s in &[0, 4, 8, 12] { a.steps[TRACK_HIHAT][s] = StepCell::drum(StepLevel::Soft); }
                a.steps[TRACK_CLAP][4] = StepCell::drum(StepLevel::Accent);
                a.steps[TRACK_CLAP][12] = StepCell::drum(StepLevel::Accent);
                a.steps[TRACK_SNARE][15] = StepCell::drum(StepLevel::Soft);
                for &s in &[3, 7, 11, 14] { a.steps[TRACK_PERC][s] = StepCell::drum(StepLevel::Normal); }
                // Acid 16th rolling bassline (E3=4, G3=7, A3=9, B3=11)
                let acid: [(usize, u8, StepLevel); 10] = [
                    (0, 4, StepLevel::Accent), (2, 4, StepLevel::Normal), (3, 16, StepLevel::Accent),
                    (5, 4, StepLevel::Soft), (6, 7, StepLevel::Normal), (8, 4, StepLevel::Accent),
                    (10, 9, StepLevel::Normal), (11, 4, StepLevel::Soft), (13, 11, StepLevel::Accent),
                    (14, 7, StepLevel::Normal),
                ];
                for (s, n, l) in acid { a.steps[TRACK_BASS][s] = StepCell::note(l, n); }
                // Hypnotic dub chord stab
                a.steps[TRACK_PAD][3] = StepCell::chord(StepLevel::Normal, &[4, 7, 11]);
                a.steps[TRACK_PAD][11] = StepCell::chord(StepLevel::Soft, &[4, 7, 11]);
                a.steps[TRACK_LEAD][6] = StepCell::note(StepLevel::Accent, 19);
                a.steps[TRACK_LEAD][14] = StepCell::note(StepLevel::Normal, 16);

                let mut b = a.clone();
                b.steps[TRACK_SNARE][4] = StepCell::drum(StepLevel::Normal);
                b.steps[TRACK_SNARE][12] = StepCell::drum(StepLevel::Normal);
                b.steps[TRACK_LEAD][2] = StepCell::note(StepLevel::Normal, 23);
                b.steps[TRACK_LEAD][10] = StepCell::note(StepLevel::Accent, 21);
                self.patterns[1] = b;

                let mut c = self.patterns[1].clone();
                for s in 12..16 { c.steps[TRACK_KICK][s] = StepCell::drum(StepLevel::Accent); }
                c.steps[TRACK_CLAP][14] = StepCell::drum(StepLevel::Normal);
                c.steps[TRACK_CLAP][15] = StepCell::drum(StepLevel::Accent);
                self.patterns[2] = c;

                let mut d = Pattern::empty();
                for &s in &[2, 6, 10, 14] { d.steps[TRACK_HIHAT][s] = StepCell::drum(StepLevel::Normal); }
                for (s, n, l) in acid { d.steps[TRACK_BASS][s] = StepCell::note(l, n); }
                self.patterns[3] = d;
            }

            BeatPreset::Chiptune => {
                self.name = String::from("Arcade 8-Bit");
                self.bpm = 140;
                self.swing = 0;
                self.tracks[TRACK_BASS].wave = SynthWave::Triangle;
                self.tracks[TRACK_LEAD].wave = SynthWave::Square;
                self.tracks[TRACK_PAD].wave = SynthWave::Square;
                self.fx = MasterFx {
                    filter_enabled: false,
                    filter_cutoff: 96,
                    filter_res: 10,
                    delay_enabled: true,
                    delay_mix: 16,
                    delay_feedback: 22,
                };
                let a = &mut self.patterns[0];
                for &s in &[0, 3, 8, 10] { a.steps[TRACK_KICK][s] = StepCell::drum(StepLevel::Accent); }
                a.steps[TRACK_SNARE][4] = StepCell::drum(StepLevel::Accent);
                a.steps[TRACK_SNARE][12] = StepCell::drum(StepLevel::Accent);
                for s in (0..16).step_by(2) { a.steps[TRACK_HIHAT][s] = StepCell::drum(StepLevel::Normal); }
                a.steps[TRACK_PERC][2] = StepCell::drum(StepLevel::Normal);
                a.steps[TRACK_PERC][14] = StepCell::drum(StepLevel::Accent);
                // Bouncy triangle bass (C3 -> G3 -> A3 -> F3)
                let bass: [(usize, u8); 8] = [
                    (0, 0), (2, 12), (4, 7), (6, 19), (8, 9), (10, 21), (12, 5), (14, 17),
                ];
                for (s, n) in bass { a.steps[TRACK_BASS][s] = StepCell::note(StepLevel::Accent, n); }
                // Heroic square arcade melody
                let mel: [u8; 16] = [12, 16, 19, 24 - 1, 19, 16, 14, 19, 21, 16, 12, 16, 17, 14, 12, 19];
                for (s, &n) in mel.iter().enumerate() {
                    let lvl = if s % 4 == 0 { StepLevel::Accent } else { StepLevel::Normal };
                    a.steps[TRACK_LEAD][s] = StepCell::note(lvl, n);
                }
                a.steps[TRACK_PAD][0] = StepCell::chord(StepLevel::Soft, &[0, 4, 7]);
                a.steps[TRACK_PAD][8] = StepCell::chord(StepLevel::Soft, &[9, 12, 16]);

                let mut b = a.clone();
                let mel_b: [u8; 16] = [16, 19, 21, 23, 21, 19, 16, 14, 12, 14, 16, 19, 21, 19, 16, 12];
                for (s, &n) in mel_b.iter().enumerate() {
                    b.steps[TRACK_LEAD][s] = StepCell::note(if s % 2 == 0 { StepLevel::Accent } else { StepLevel::Normal }, n);
                }
                self.patterns[1] = b;

                let mut c = self.patterns[0].clone();
                for s in 12..16 { c.steps[TRACK_SNARE][s] = StepCell::drum(StepLevel::Accent); }
                self.patterns[2] = c;

                let mut d = Pattern::empty();
                for (s, n) in bass { d.steps[TRACK_BASS][s] = StepCell::note(StepLevel::Normal, n); }
                d.steps[TRACK_KICK][0] = StepCell::drum(StepLevel::Accent);
                d.steps[TRACK_KICK][8] = StepCell::drum(StepLevel::Accent);
                self.patterns[3] = d;
            }
        }
    }

    // ========================================================================
    // Standard MIDI File (SMF) Export & Import via studio_io
    // ========================================================================

    /// Export current pattern or full song arrangement as a Standard MIDI File (`.mid`).
    pub fn export_midi_bytes(&self, export_song: bool) -> Vec<u8> {
        let step_ticks = (MIDI_PPQ / 4) as u32; // 120 ticks per 16th note
        let swing_offset = (step_ticks * (self.swing as u32)) / 100;
        let bars: Vec<usize> = if export_song {
            self.arrangement.iter().map(|&p| (p as usize) % NUM_PATTERNS).collect()
        } else {
            vec![self.active_pattern]
        };

        let mut notes: Vec<MidiNote> = Vec::new();
        for (bar_idx, &pat_idx) in bars.iter().enumerate() {
            let pat = &self.patterns[pat_idx];
            let bar_base = (bar_idx as u32) * (NUM_STEPS as u32) * step_ticks;
            for tr in 0..NUM_TRACKS {
                if !self.is_track_audible(tr) {
                    continue;
                }
                for st in 0..NUM_STEPS {
                    let cell = pat.steps[tr][st];
                    if cell.level == StepLevel::Off {
                        continue;
                    }
                    let mut tick = bar_base + (st as u32) * step_ticks;
                    if (st & 1) == 1 {
                        tick = tick.saturating_add(swing_offset);
                    }
                    let vel = ((cell.level.midi_velocity() as u32 * self.tracks[tr].volume as u32)
                        / 100)
                        .clamp(1, 127) as u8;
                    if !is_melodic_track(tr) {
                        let gm_pitch = match tr {
                            TRACK_KICK => 36,
                            TRACK_SNARE => 38,
                            TRACK_HIHAT => 42,
                            TRACK_CLAP => 39,
                            _ => 56, // Perc / Cowbell
                        };
                        notes.push(MidiNote {
                            tick,
                            duration: step_ticks / 2,
                            channel: 9,
                            pitch: gm_pitch,
                            velocity: vel,
                        });
                    } else {
                        let ch = match tr {
                            TRACK_BASS => 0,
                            TRACK_LEAD => 1,
                            _ => 2,
                        };
                        let dur = if tr == TRACK_PAD { step_ticks * 4 } else { step_ticks };
                        let mut mask = cell.notes_mask;
                        if mask == 0 {
                            mask = 1u32 << (self.tracks[tr].default_note as usize).min(NUM_PIANO_NOTES - 1);
                        }
                        for semi in 0..NUM_PIANO_NOTES {
                            if (mask & (1u32 << semi)) != 0 {
                                notes.push(MidiNote {
                                    tick,
                                    duration: dur,
                                    channel: ch,
                                    pitch: PIANO_BASE_MIDI + (semi as u8),
                                    velocity: vel,
                                });
                            }
                        }
                    }
                }
            }
        }
        encode_midi(self.bpm, MIDI_PPQ, &notes)
    }

    /// Import a Standard MIDI File (`.mid`, SMF Type 0 or 1) into patterns A..D.
    pub fn import_midi_bytes(&mut self, bytes: &[u8]) -> Result<usize, String> {
        let (bpm, ppq, notes) = decode_midi(bytes).ok_or_else(|| String::from("Invalid MIDI file"))?;
        if notes.is_empty() {
            return Err(String::from("MIDI file contains no notes"));
        }
        self.push_undo();
        self.bpm = bpm.clamp(60, 200);
        let step_ticks = (ppq as u32 / 4).max(1);

        // Determine how many bars (1..=4) the MIDI spans
        let max_step = notes
            .iter()
            .map(|n| (n.tick + step_ticks / 2) / step_ticks)
            .max()
            .unwrap_or(0) as usize;
        let bars_used = ((max_step / NUM_STEPS) + 1).clamp(1, NUM_PATTERNS);
        for b in 0..bars_used {
            self.patterns[b] = Pattern::empty();
        }

        let mut imported = 0usize;
        for n in &notes {
            let abs_step = ((n.tick + step_ticks / 2) / step_ticks) as usize;
            let bar = abs_step / NUM_STEPS;
            if bar >= NUM_PATTERNS {
                continue;
            }
            let st = abs_step % NUM_STEPS;
            let lvl = StepLevel::from_midi_velocity(n.velocity);
            if lvl == StepLevel::Off {
                continue;
            }
            if n.channel == 9 {
                let tr = match n.pitch {
                    35 | 36 => TRACK_KICK,
                    38 | 40 => TRACK_SNARE,
                    42 | 44 | 46 => TRACK_HIHAT,
                    39 => TRACK_CLAP,
                    _ => TRACK_PERC,
                };
                self.patterns[bar].steps[tr][st] = StepCell::drum(lvl);
                imported += 1;
            } else {
                let tr = match n.channel {
                    0 => TRACK_BASS,
                    2 => TRACK_PAD,
                    _ => {
                        if n.pitch < 52 {
                            TRACK_BASS
                        } else {
                            TRACK_LEAD
                        }
                    }
                };
                // Fold MIDI pitch into 2-octave Piano Roll range C3 (48) .. B4 (71)
                let mut p = n.pitch as i32;
                while p < PIANO_BASE_MIDI as i32 {
                    p += 12;
                }
                while p >= (PIANO_BASE_MIDI as i32 + NUM_PIANO_NOTES as i32) {
                    p -= 12;
                }
                let semi = (p - PIANO_BASE_MIDI as i32).clamp(0, (NUM_PIANO_NOTES - 1) as i32) as usize;
                let cell = &mut self.patterns[bar].steps[tr][st];
                if (lvl as u8) > (cell.level as u8) {
                    cell.level = lvl;
                }
                cell.notes_mask |= 1u32 << semi;
                imported += 1;
            }
        }

        self.active_pattern = 0;
        self.active_preset = None;
        self.audio_dirty = true;
        self.status = format!("Imported {} MIDI notes @ {} BPM ({} bar(s))", imported, self.bpm, bars_used);
        self.status_ok = true;
        Ok(imported)
    }

    // ========================================================================
    // `.loop.json` Project Serialization & Deserialization (Pure no_std JSON)
    // ========================================================================

    pub fn serialize_json(&self) -> String {
        let mut s = String::with_capacity(4096);
        s.push_str("{\n");
        s.push_str("  \"format\": \"loopstudio-project\",\n");
        s.push_str("  \"version\": 1,\n");
        s.push_str(&format!("  \"name\": \"{}\",\n", escape_json(&self.name)));
        s.push_str(&format!("  \"bpm\": {},\n", self.bpm));
        s.push_str(&format!("  \"swing\": {},\n", self.swing));
        s.push_str(&format!("  \"sample_rate\": {},\n", self.sample_rate));
        s.push_str(&format!("  \"active_pattern\": {},\n", self.active_pattern));
        s.push_str(&format!(
            "  \"arrangement\": [{}, {}, {}, {}],\n",
            self.arrangement[0], self.arrangement[1], self.arrangement[2], self.arrangement[3]
        ));
        s.push_str("  \"fx\": {\n");
        s.push_str(&format!("    \"filter_enabled\": {},\n", self.fx.filter_enabled));
        s.push_str(&format!("    \"filter_cutoff\": {},\n", self.fx.filter_cutoff));
        s.push_str(&format!("    \"filter_res\": {},\n", self.fx.filter_res));
        s.push_str(&format!("    \"delay_enabled\": {},\n", self.fx.delay_enabled));
        s.push_str(&format!("    \"delay_mix\": {},\n", self.fx.delay_mix));
        s.push_str(&format!("    \"delay_feedback\": {}\n", self.fx.delay_feedback));
        s.push_str("  },\n");

        s.push_str("  \"tracks\": [\n");
        for (i, t) in self.tracks.iter().enumerate() {
            s.push_str(&format!(
                "    {{\"name\": \"{}\", \"muted\": {}, \"solo\": {}, \"volume\": {}, \"pan\": {}, \"wave\": \"{}\", \"adsr\": [{}, {}, {}, {}]}}",
                escape_json(&t.name),
                t.muted,
                t.solo,
                t.volume,
                t.pan,
                t.wave.label(),
                t.adsr.attack_ms,
                t.adsr.decay_ms,
                t.adsr.sustain_pct,
                t.adsr.release_ms
            ));
            if i + 1 < self.tracks.len() {
                s.push(',');
            }
            s.push('\n');
        }
        s.push_str("  ],\n");

        s.push_str("  \"patterns\": [\n");
        for (p_idx, pat) in self.patterns.iter().enumerate() {
            s.push_str("    [\n");
            for tr in 0..NUM_TRACKS {
                s.push_str("      [");
                for st in 0..NUM_STEPS {
                    let c = pat.steps[tr][st];
                    s.push_str(&format!("[{},{}]", c.level as u8, c.notes_mask));
                    if st + 1 < NUM_STEPS {
                        s.push(',');
                    }
                }
                s.push(']');
                if tr + 1 < NUM_TRACKS {
                    s.push(',');
                }
                s.push('\n');
            }
            s.push_str("    ]");
            if p_idx + 1 < self.patterns.len() {
                s.push(',');
            }
            s.push('\n');
        }
        s.push_str("  ]\n");
        s.push_str("}\n");
        s
    }

    pub fn deserialize_json(&mut self, text: &str) -> Result<(), String> {
        let root = parse_json(text)?;
        let obj = root.as_object().ok_or_else(|| String::from("Expected JSON object"))?;
        let fmt = obj_get(obj, "format").and_then(|v| v.as_str()).unwrap_or("");
        if fmt != "loopstudio-project" {
            return Err(String::from("Not a loopstudio-project file"));
        }

        let mut next_name = self.name.clone();
        if let Some(n) = obj_get(obj, "name").and_then(|v| v.as_str()) {
            next_name = String::from(n);
        }
        let next_bpm = obj_get(obj, "bpm").and_then(|v| v.as_i64()).unwrap_or(118).clamp(60, 200) as u16;
        let next_swing = obj_get(obj, "swing").and_then(|v| v.as_i64()).unwrap_or(0).clamp(0, 50) as u8;
        let sr_raw = obj_get(obj, "sample_rate").and_then(|v| v.as_i64()).unwrap_or(22_050);
        let next_sr = if sr_raw >= 40_000 { 44_100 } else { 22_050 };
        let next_active_pat = obj_get(obj, "active_pattern")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .clamp(0, (NUM_PATTERNS - 1) as i64) as usize;

        let mut next_arr = [0u8, 0, 1, 2];
        if let Some(arr) = obj_get(obj, "arrangement").and_then(|v| v.as_array()) {
            for i in 0..4.min(arr.len()) {
                if let Some(v) = arr[i].as_i64() {
                    next_arr[i] = (v.clamp(0, (NUM_PATTERNS - 1) as i64)) as u8;
                }
            }
        }

        let mut next_fx = MasterFx::default();
        if let Some(fx_obj) = obj_get(obj, "fx").and_then(|v| v.as_object()) {
            if let Some(b) = obj_get(fx_obj, "filter_enabled").and_then(|v| v.as_bool()) {
                next_fx.filter_enabled = b;
            }
            if let Some(v) = obj_get(fx_obj, "filter_cutoff").and_then(|v| v.as_i64()) {
                next_fx.filter_cutoff = v.clamp(10, 100) as u8;
            }
            if let Some(v) = obj_get(fx_obj, "filter_res").and_then(|v| v.as_i64()) {
                next_fx.filter_res = v.clamp(0, 85) as u8;
            }
            if let Some(b) = obj_get(fx_obj, "delay_enabled").and_then(|v| v.as_bool()) {
                next_fx.delay_enabled = b;
            }
            if let Some(v) = obj_get(fx_obj, "delay_mix").and_then(|v| v.as_i64()) {
                next_fx.delay_mix = v.clamp(0, 70) as u8;
            }
            if let Some(v) = obj_get(fx_obj, "delay_feedback").and_then(|v| v.as_i64()) {
                next_fx.delay_feedback = v.clamp(0, 75) as u8;
            }
        }

        let mut next_tracks = TrackConfig::default_tracks();
        if let Some(t_arr) = obj_get(obj, "tracks").and_then(|v| v.as_array()) {
            for i in 0..NUM_TRACKS.min(t_arr.len()) {
                if let Some(to) = t_arr[i].as_object() {
                    if let Some(nm) = obj_get(to, "name").and_then(|v| v.as_str()) {
                        if !nm.is_empty() {
                            next_tracks[i].name = String::from(nm);
                        }
                    }
                    if let Some(b) = obj_get(to, "muted").and_then(|v| v.as_bool()) {
                        next_tracks[i].muted = b;
                    }
                    if let Some(b) = obj_get(to, "solo").and_then(|v| v.as_bool()) {
                        next_tracks[i].solo = b;
                    }
                    if let Some(v) = obj_get(to, "volume").and_then(|v| v.as_i64()) {
                        next_tracks[i].volume = v.clamp(0, 100) as u8;
                    }
                    if let Some(v) = obj_get(to, "pan").and_then(|v| v.as_i64()) {
                        next_tracks[i].pan = v.clamp(-50, 50) as i8;
                    }
                    if let Some(ws) = obj_get(to, "wave").and_then(|v| v.as_str()) {
                        if let Some(w) = SynthWave::from_str(ws) {
                            next_tracks[i].wave = w;
                        }
                    }
                    if let Some(aa) = obj_get(to, "adsr").and_then(|v| v.as_array()) {
                        if aa.len() >= 4 {
                            next_tracks[i].adsr.attack_ms = aa[0].as_i64().unwrap_or(8).clamp(1, 1000) as u16;
                            next_tracks[i].adsr.decay_ms = aa[1].as_i64().unwrap_or(120).clamp(10, 2000) as u16;
                            next_tracks[i].adsr.sustain_pct = aa[2].as_i64().unwrap_or(60).clamp(0, 100) as u8;
                            next_tracks[i].adsr.release_ms = aa[3].as_i64().unwrap_or(90).clamp(10, 2000) as u16;
                        }
                    }
                }
            }
        }

        let mut next_pats = vec![
            Pattern::empty(),
            Pattern::empty(),
            Pattern::empty(),
            Pattern::empty(),
        ];
        if let Some(p_arr) = obj_get(obj, "patterns").and_then(|v| v.as_array()) {
            for p_idx in 0..NUM_PATTERNS.min(p_arr.len()) {
                if let Some(tr_arr) = p_arr[p_idx].as_array() {
                    for tr in 0..NUM_TRACKS.min(tr_arr.len()) {
                        if let Some(st_arr) = tr_arr[tr].as_array() {
                            for st in 0..NUM_STEPS.min(st_arr.len()) {
                                if let Some(pair) = st_arr[st].as_array() {
                                    if pair.len() >= 2 {
                                        let lv = pair[0].as_i64().unwrap_or(0).clamp(0, 3) as u8;
                                        let mk = pair[1].as_i64().unwrap_or(0).clamp(0, 0x00FF_FFFF) as u32;
                                        next_pats[p_idx].steps[tr][st] = StepCell {
                                            level: StepLevel::from_u8(lv),
                                            notes_mask: mk,
                                        };
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        self.push_undo();
        self.name = next_name;
        self.bpm = next_bpm;
        self.swing = next_swing;
        self.sample_rate = next_sr;
        self.active_pattern = next_active_pat;
        self.arrangement = next_arr;
        self.fx = next_fx;
        self.tracks = next_tracks;
        self.patterns = next_pats;
        self.active_preset = None;
        self.audio_dirty = true;
        self.status = format!("Loaded project '{}' ({} BPM)", self.name, self.bpm);
        self.status_ok = true;
        Ok(())
    }

    pub fn sanitized_stem(&self) -> String {
        let mut out = String::new();
        let trimmed = self.filename.trim();
        let stripped = trimmed
            .strip_suffix(".loop.json")
            .or_else(|| trimmed.strip_suffix(".wav"))
            .or_else(|| trimmed.strip_suffix(".mid"))
            .or_else(|| trimmed.strip_suffix(".json"))
            .unwrap_or(trimmed);
        for ch in stripped.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
                out.push(ch);
                if out.len() >= 28 {
                    break;
                }
            }
        }
        if out.is_empty() {
            String::from("beat")
        } else {
            out
        }
    }
}

pub fn format_pan(pan: i8) -> String {
    if pan == 0 {
        String::from("C")
    } else if pan < 0 {
        format!("L{}", -pan)
    } else {
        format!("R{}", pan)
    }
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

// ============================================================================
// Minimal Pure-Rust `no_std` JSON Value & Recursive-Descent Parser
// ============================================================================

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn as_object(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Obj(v) => Some(v),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(v) => Some(v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            JsonVal::Int(n) => Some(*n),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

fn obj_get<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        if self.depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF"))?;
        match b {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JsonVal::Int),
            _ => Err(format!("Unexpected JSON byte at {}", self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("Invalid JSON token at {}", self.pos))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(String::from("Expected '\"'"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated escape"));
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    _ => out.push(esc as char),
                }
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                // Multi-byte UTF-8 passthrough
                let start = self.pos - 1;
                while self.pos < self.bytes.len() && (self.bytes[self.pos] & 0xC0) == 0x80 {
                    self.pos += 1;
                }
                if let Ok(s) = core::str::from_utf8(&self.bytes[start..self.pos]) {
                    out.push_str(s);
                }
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut val: i64 = 0;
        let mut digits = 0usize;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                val = val.saturating_mul(10).saturating_add((b - b'0') as i64);
                self.pos += 1;
                digits += 1;
            } else {
                break;
            }
        }
        if digits == 0 {
            return Err(format!("Invalid number at {}", start));
        }
        // Skip optional decimal/exponent portion if present
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if self.bytes[start] == b'-' {
            val = -val;
        }
        Ok(val)
    }

    fn parse_arr(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        self.depth += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(format!("Expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        self.depth += 1;
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Obj(fields));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let v = self.parse_val()?;
            fields.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Obj(fields));
                }
                _ => return Err(format!("Expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

fn parse_json(text: &str) -> Result<JsonVal, String> {
    let mut p = JsonParser {
        bytes: text.as_bytes(),
        pos: 0,
        depth: 0,
    };
    p.parse_val()
}
