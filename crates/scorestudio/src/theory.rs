//! Pure-integer music theory engine: 12 keys, 5 scales, chords, treble-staff
//! diatonic spelling, 6-string guitar fretboard (`E-A-D-G-B-E`, frets `0..=12`),
//! playable guitar chord voicings, and Circle of Fifths integer geometry.

use alloc::{format, string::String, vec::Vec};

/// Staff & 2-octave piano range (`C4 = 60` through `C6 = 84`, 25 keys).
pub const MIN_MIDI: u8 = 60;
pub const MAX_MIDI: u8 = 84;

pub const NOTE_NAMES_SHARP: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
pub const NOTE_NAMES_FLAT: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

/// Pitch classes in clockwise Circle of Fifths order starting at 12 o'clock (`C`).
pub const FIFTHS_ORDER: [u8; 12] = [0, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10, 5];

/// Major key labels around the Circle of Fifths (clockwise from top).
pub const FIFTHS_MAJ_LABELS: [&str; 12] = [
    "C", "G", "D", "A", "E", "B", "F#", "Db", "Ab", "Eb", "Bb", "F",
];

/// Relative minor labels on the inner ring of the Circle of Fifths.
pub const FIFTHS_MIN_LABELS: [&str; 12] = [
    "Am", "Em", "Bm", "F#m", "C#m", "G#m", "D#m", "Bbm", "Fm", "Cm", "Gm", "Dm",
];

/// Exact integer unit-circle offsets scaled by 1000 (`(sin(30*i), -cos(30*i)) * 1000`),
/// starting at 12 o'clock and stepping 30 degrees clockwise. Zero floats.
pub const CIRCLE_OFFSETS_MILLE: [(i32, i32); 12] = [
    (0, -1000),
    (500, -866),
    (866, -500),
    (1000, 0),
    (866, 500),
    (500, 866),
    (0, 1000),
    (-500, 866),
    (-866, 500),
    (-1000, 0),
    (-866, -500),
    (-500, -866),
];

/// Compute integer `(dx, dy)` offset from circle center for Circle of Fifths slot `0..12`.
#[inline]
pub const fn circle_offset(slot: usize, radius: i32) -> (i32, i32) {
    let (ox, oy) = CIRCLE_OFFSETS_MILLE[slot % 12];
    let rx = if ox >= 0 {
        (ox * radius + 500) / 1000
    } else {
        (ox * radius - 500) / 1000
    };
    let ry = if oy >= 0 {
        (oy * radius + 500) / 1000
    } else {
        (oy * radius - 500) / 1000
    };
    (rx, ry)
}

/// Find Circle of Fifths slot index (`0..12`) for a pitch class (`0..12`).
pub const fn fifths_slot_for_pc(pc: u8) -> usize {
    let target = pc % 12;
    let mut i = 0;
    while i < 12 {
        if FIFTHS_ORDER[i] == target {
            return i;
        }
        i += 1;
    }
    0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleKind {
    Major,
    NaturalMinor,
    Pentatonic,
    Dorian,
    Blues,
}

impl ScaleKind {
    pub const ALL: [Self; 5] = [
        Self::Major,
        Self::NaturalMinor,
        Self::Pentatonic,
        Self::Dorian,
        Self::Blues,
    ];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Major,
            1 => Self::NaturalMinor,
            2 => Self::Pentatonic,
            3 => Self::Dorian,
            _ => Self::Blues,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Major => "Major",
            Self::NaturalMinor => "Natural Minor",
            Self::Pentatonic => "Pentatonic",
            Self::Dorian => "Dorian",
            Self::Blues => "Blues",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Major => "Maj",
            Self::NaturalMinor => "Min",
            Self::Pentatonic => "Pent",
            Self::Dorian => "Dor",
            Self::Blues => "Blues",
        }
    }

    pub const fn formula(self) -> &'static str {
        match self {
            Self::Major => "1 2 3 4 5 6 7",
            Self::NaturalMinor => "1 2 b3 4 5 b6 b7",
            Self::Pentatonic => "1 2 3 5 6",
            Self::Dorian => "1 2 b3 4 5 6 b7",
            Self::Blues => "1 b3 4 b5 5 b7",
        }
    }

    pub const fn intervals(self) -> &'static [u8] {
        match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::NaturalMinor => &[0, 2, 3, 5, 7, 8, 10],
            Self::Pentatonic => &[0, 2, 4, 7, 9],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    pub const fn json_id(self) -> &'static str {
        match self {
            Self::Major => "major",
            Self::NaturalMinor => "natural_minor",
            Self::Pentatonic => "pentatonic",
            Self::Dorian => "dorian",
            Self::Blues => "blues",
        }
    }

    pub fn from_json_id(s: &str) -> Self {
        match s {
            "natural_minor" | "minor" => Self::NaturalMinor,
            "pentatonic" => Self::Pentatonic,
            "dorian" => Self::Dorian,
            "blues" => Self::Blues,
            _ => Self::Major,
        }
    }
}

/// Whether flat spellings are idiomatic for the given key & scale.
pub const fn prefer_flats(key_pc: u8, scale: ScaleKind) -> bool {
    let k = key_pc % 12;
    match scale {
        ScaleKind::Major | ScaleKind::Pentatonic => matches!(k, 1 | 3 | 5 | 8 | 10),
        ScaleKind::NaturalMinor | ScaleKind::Dorian | ScaleKind::Blues => {
            matches!(k, 0 | 2 | 3 | 5 | 7 | 8 | 10)
        }
    }
}

/// Canonical note name (`C..B`) for pitch class `0..12`.
#[inline]
pub const fn pc_name(pc: u8, flats: bool) -> &'static str {
    let idx = (pc % 12) as usize;
    if flats {
        NOTE_NAMES_FLAT[idx]
    } else {
        NOTE_NAMES_SHARP[idx]
    }
}

/// Key name formatted idiomatically (e.g. `C`, `Eb`, `F#`, `Bb`).
#[inline]
pub const fn key_name(key_pc: u8) -> &'static str {
    let slot = fifths_slot_for_pc(key_pc);
    FIFTHS_MAJ_LABELS[slot]
}

/// Signed count of key-signature accidentals (`> 0` sharps, `< 0` flats) for treble staff display.
pub const fn key_sig_accidentals(key_pc: u8, scale: ScaleKind) -> i8 {
    // Convert modal/minor key to relative Major pitch class for standard key signature
    let rel_major_pc = match scale {
        ScaleKind::Major | ScaleKind::Pentatonic => key_pc % 12,
        ScaleKind::NaturalMinor | ScaleKind::Blues => (key_pc + 3) % 12,
        ScaleKind::Dorian => (key_pc + 10) % 12,
    };
    match rel_major_pc {
        0 => 0,   // C
        7 => 1,   // G  (1#)
        2 => 2,   // D  (2#)
        9 => 3,   // A  (3#)
        4 => 4,   // E  (4#)
        11 => 5,  // B  (5#)
        6 => 6,   // F# (6#)
        5 => -1,  // F  (1b)
        10 => -2, // Bb (2b)
        3 => -3,  // Eb (3b)
        8 => -4,  // Ab (4b)
        1 => -5,  // Db (5b)
        _ => 0,
    }
}

/// Diatonic positions (above C4 = 0) for treble key signature sharps (`F5 C5 G5 D5 A4 E5`).
pub const SHARP_SIG_POS: [i32; 6] = [10, 7, 11, 8, 5, 9];
/// Diatonic positions (above C4 = 0) for treble key signature flats (`B4 E5 A4 D5 G4`).
pub const FLAT_SIG_POS: [i32; 5] = [6, 9, 5, 8, 4];

/// 12-bit pitch class bitmask for `(key_pc, scale)`.
pub fn scale_mask(key_pc: u8, scale: ScaleKind) -> u16 {
    let k = key_pc % 12;
    let mut mask = 0u16;
    for &iv in scale.intervals() {
        mask |= 1u16 << ((k + iv) % 12);
    }
    mask
}

/// Returns true if `midi` belongs to `(key_pc, scale)`.
#[inline]
pub fn is_in_scale(midi: u8, key_pc: u8, scale: ScaleKind) -> bool {
    let pc = midi % 12;
    (scale_mask(key_pc, scale) & (1u16 << pc)) != 0
}

/// Ordered note names belonging to `(key_pc, scale)` (e.g. `"C D E F G A B"`).
pub fn scale_notes_string(key_pc: u8, scale: ScaleKind) -> String {
    let flats = prefer_flats(key_pc, scale);
    let k = key_pc % 12;
    let mut out = String::new();
    for (i, &iv) in scale.intervals().iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(pc_name((k + iv) % 12, flats));
    }
    out
}

/// Human-readable note with octave, e.g. `C4`, `F#5`, `Bb4`.
pub fn midi_note_name(midi: u8, flats: bool) -> String {
    let oct = (midi as i32 / 12) - 1;
    format!("{}{}", pc_name(midi % 12, flats), oct)
}

/// Map MIDI pitch (`60..=84`) to `(diatonic_step_above_C4, accidental)` where
/// `diatonic_step_above_C4` is in `0..=14` (`C4=0, D4=1, E4=2, F4=3, G4=4, A4=5, B4=6, C5=7..C6=14`)
/// and `accidental` is `-1` (flat), `0` (natural), or `+1` (sharp).
pub const fn diatonic_pos_and_accidental(midi: u8, flats: bool) -> (i32, i8) {
    let m = if midi < MIN_MIDI {
        MIN_MIDI
    } else if midi > MAX_MIDI {
        MAX_MIDI
    } else {
        midi
    };
    let oct_off = ((m - MIN_MIDI) / 12) as i32 * 7;
    let pc = (m - MIN_MIDI) % 12;
    let (step, acc) = if flats {
        match pc {
            0 => (0, 0),
            1 => (1, -1), // Db
            2 => (1, 0),
            3 => (2, -1), // Eb
            4 => (2, 0),
            5 => (3, 0),
            6 => (4, -1), // Gb
            7 => (4, 0),
            8 => (5, -1), // Ab
            9 => (5, 0),
            10 => (6, -1), // Bb
            _ => (6, 0),
        }
    } else {
        match pc {
            0 => (0, 0),
            1 => (0, 1), // C#
            2 => (1, 0),
            3 => (1, 1), // D#
            4 => (2, 0),
            5 => (3, 0),
            6 => (3, 1), // F#
            7 => (4, 0),
            8 => (4, 1), // G#
            9 => (5, 0),
            10 => (5, 1), // A#
            _ => (6, 0),
        }
    };
    (oct_off + step, acc)
}

/// Convert a clicked treble-staff diatonic position (`0..=14`, `C4..=C6`) into a MIDI pitch,
/// automatically snapping to the active key/scale accidental when the natural letter is altered.
pub fn staff_diatonic_to_midi(diatonic_pos: i32, key_pc: u8, scale: ScaleKind) -> u8 {
    const NATURAL_PC: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
    let pos = diatonic_pos.clamp(0, 14);
    let oct = (pos / 7) as u8;
    let deg = (pos % 7) as usize;
    let base_midi = MIN_MIDI + oct * 12 + NATURAL_PC[deg];
    if is_in_scale(base_midi, key_pc, scale) {
        return base_midi.clamp(MIN_MIDI, MAX_MIDI);
    }
    let flats = prefer_flats(key_pc, scale);
    if flats {
        if base_midi > MIN_MIDI && is_in_scale(base_midi - 1, key_pc, scale) {
            return base_midi - 1;
        }
        if base_midi < MAX_MIDI && is_in_scale(base_midi + 1, key_pc, scale) {
            return base_midi + 1;
        }
    } else {
        if base_midi < MAX_MIDI && is_in_scale(base_midi + 1, key_pc, scale) {
            return base_midi + 1;
        }
        if base_midi > MIN_MIDI && is_in_scale(base_midi - 1, key_pc, scale) {
            return base_midi - 1;
        }
    }
    base_midi.clamp(MIN_MIDI, MAX_MIDI)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordQuality {
    Major,
    Minor,
    Dom7,
    Maj7,
    Min7,
    Dim,
}

impl ChordQuality {
    pub const fn intervals(self) -> &'static [u8] {
        match self {
            Self::Major => &[0, 4, 7],
            Self::Minor => &[0, 3, 7],
            Self::Dom7 => &[0, 4, 7, 10],
            Self::Maj7 => &[0, 4, 7, 11],
            Self::Min7 => &[0, 3, 7, 10],
            Self::Dim => &[0, 3, 6],
        }
    }

    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Major => "",
            Self::Minor => "m",
            Self::Dom7 => "7",
            Self::Maj7 => "maj7",
            Self::Min7 => "m7",
            Self::Dim => "dim",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Major => "Major",
            Self::Minor => "Minor",
            Self::Dom7 => "Dom 7",
            Self::Maj7 => "Maj 7",
            Self::Min7 => "Min 7",
            Self::Dim => "Dim",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Major => Self::Minor,
            Self::Minor => Self::Dom7,
            Self::Dom7 => Self::Maj7,
            Self::Maj7 => Self::Min7,
            Self::Min7 => Self::Dim,
            Self::Dim => Self::Major,
        }
    }

    pub const fn json_id(self) -> &'static str {
        match self {
            Self::Major => "maj",
            Self::Minor => "min",
            Self::Dom7 => "dom7",
            Self::Maj7 => "maj7",
            Self::Min7 => "min7",
            Self::Dim => "dim",
        }
    }

    pub fn from_json_id(s: &str) -> Self {
        match s {
            "min" | "m" => Self::Minor,
            "dom7" | "7" => Self::Dom7,
            "maj7" => Self::Maj7,
            "min7" | "m7" => Self::Min7,
            "dim" => Self::Dim,
            _ => Self::Major,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChordSpec {
    pub root_pc: u8,
    pub quality: ChordQuality,
}

impl ChordSpec {
    pub const fn new(root_pc: u8, quality: ChordQuality) -> Self {
        Self {
            root_pc: root_pc % 12,
            quality,
        }
    }

    pub fn symbol(self, flats: bool) -> String {
        format!("{}{}", pc_name(self.root_pc, flats), self.quality.suffix())
    }

    pub fn mask(self) -> u16 {
        let mut m = 0u16;
        for &iv in self.quality.intervals() {
            m |= 1u16 << ((self.root_pc + iv) % 12);
        }
        m
    }

    #[inline]
    pub fn contains_pc(self, pc: u8) -> bool {
        (self.mask() & (1u16 << (pc % 12))) != 0
    }

    pub fn tones_string(self, flats: bool) -> String {
        let mut out = String::new();
        for (i, &iv) in self.quality.intervals().iter().enumerate() {
            if i > 0 {
                out.push('-');
            }
            out.push_str(pc_name((self.root_pc + iv) % 12, flats));
        }
        out
    }

    /// Root-position accompaniment MIDI pitches in octave 3 (`48..=70`) for synth & SMF export.
    /// The lowest note is always the chord root (`48 + root_pc`) so `from_midi_notes` is lossless.
    pub fn midi_voicing_bass(self) -> Vec<u8> {
        let base = 48u8 + (self.root_pc % 12);
        self.quality.intervals().iter().map(|&iv| base + iv).collect()
    }

    /// Reconstruct exact `ChordSpec` from root-position chord MIDI notes (lossless MIDI round-trip).
    pub fn from_midi_notes(notes: &[u8]) -> Option<Self> {
        let &min_p = notes.iter().min()?;
        let root_pc = min_p % 12;
        let mut iv_mask = 0u16;
        for &p in notes {
            let iv = (p.saturating_sub(min_p)) % 12;
            iv_mask |= 1u16 << iv;
        }
        let quality = if (iv_mask & (1 << 11)) != 0 && (iv_mask & (1 << 4)) != 0 {
            ChordQuality::Maj7
        } else if (iv_mask & (1 << 10)) != 0 && (iv_mask & (1 << 4)) != 0 {
            ChordQuality::Dom7
        } else if (iv_mask & (1 << 10)) != 0 && (iv_mask & (1 << 3)) != 0 {
            ChordQuality::Min7
        } else if (iv_mask & (1 << 6)) != 0 && (iv_mask & (1 << 3)) != 0 {
            ChordQuality::Dim
        } else if (iv_mask & (1 << 3)) != 0 {
            ChordQuality::Minor
        } else {
            ChordQuality::Major
        };
        Some(Self::new(root_pc, quality))
    }

    /// Return a chord-tone MIDI pitch near `target_midi`, strictly inside `MIN_MIDI..=MAX_MIDI`.
    pub fn nearest_chord_midi(self, target_midi: u8) -> u8 {
        let mut best = MIN_MIDI;
        let mut best_dist = 128u8;
        for m in MIN_MIDI..=MAX_MIDI {
            if self.contains_pc(m % 12) {
                let d = m.abs_diff(target_midi);
                if d < best_dist {
                    best_dist = d;
                    best = m;
                }
            }
        }
        best
    }
}

/// 6-string standard guitar tuning (`e4, B3, G3, D3, A2, E2`) from top displayed row (0) to bottom (5).
pub const GUITAR_OPEN_MIDI: [u8; 6] = [64, 59, 55, 50, 45, 40];
pub const GUITAR_STRING_LABELS: [&str; 6] = ["e", "B", "G", "D", "A", "E"];
pub const GUITAR_MAX_FRET: u8 = 12;

/// MIDI pitch of string `row` (`0 = high e .. 5 = low E`) at `fret` (`0..=12`).
#[inline]
pub const fn guitar_midi(row: usize, fret: u8) -> u8 {
    GUITAR_OPEN_MIDI[row % 6] + fret
}

/// Playable guitar chord voicing ordered from **low E (idx 0) to high e (idx 5)**
/// matching standard tab notation (e.g. C Major = `[None, Some(3), Some(2), Some(0), Some(1), Some(0)]`).
pub fn chord_guitar_voicing_low_to_high(chord: ChordSpec) -> [Option<u8>; 6] {
    let r = chord.root_pc % 12;
    // Authentic open chord voicings for common keys
    match (r, chord.quality) {
        (0, ChordQuality::Major) => return [None, Some(3), Some(2), Some(0), Some(1), Some(0)], // C
        (0, ChordQuality::Maj7) => return [None, Some(3), Some(2), Some(0), Some(0), Some(0)],  // Cmaj7
        (0, ChordQuality::Dom7) => return [None, Some(3), Some(2), Some(3), Some(1), Some(0)],  // C7
        (2, ChordQuality::Major) => return [None, None, Some(0), Some(2), Some(3), Some(2)],    // D
        (2, ChordQuality::Minor) => return [None, None, Some(0), Some(2), Some(3), Some(1)],    // Dm
        (2, ChordQuality::Min7) => return [None, None, Some(0), Some(2), Some(1), Some(1)],     // Dm7
        (2, ChordQuality::Dom7) => return [None, None, Some(0), Some(2), Some(1), Some(2)],     // D7
        (2, ChordQuality::Maj7) => return [None, None, Some(0), Some(2), Some(2), Some(2)],     // Dmaj7
        (4, ChordQuality::Major) => return [Some(0), Some(2), Some(2), Some(1), Some(0), Some(0)], // E
        (4, ChordQuality::Minor) => return [Some(0), Some(2), Some(2), Some(0), Some(0), Some(0)], // Em
        (4, ChordQuality::Min7) => return [Some(0), Some(2), Some(0), Some(0), Some(0), Some(0)],  // Em7
        (4, ChordQuality::Dom7) => return [Some(0), Some(2), Some(0), Some(1), Some(0), Some(0)],  // E7
        (5, ChordQuality::Major) => return [Some(1), Some(3), Some(3), Some(2), Some(1), Some(1)], // F
        (5, ChordQuality::Maj7) => return [None, None, Some(3), Some(2), Some(1), Some(0)],        // Fmaj7
        (7, ChordQuality::Major) => return [Some(3), Some(2), Some(0), Some(0), Some(0), Some(3)], // G
        (7, ChordQuality::Dom7) => return [Some(3), Some(2), Some(0), Some(0), Some(0), Some(1)],  // G7
        (9, ChordQuality::Major) => return [None, Some(0), Some(2), Some(2), Some(2), Some(0)],    // A
        (9, ChordQuality::Minor) => return [None, Some(0), Some(2), Some(2), Some(1), Some(0)],    // Am
        (9, ChordQuality::Min7) => return [None, Some(0), Some(2), Some(0), Some(1), Some(0)],     // Am7
        (9, ChordQuality::Dom7) => return [None, Some(0), Some(2), Some(0), Some(2), Some(0)],     // A7
        (9, ChordQuality::Maj7) => return [None, Some(0), Some(2), Some(1), Some(2), Some(0)],     // Amaj7
        _ => {}
    }

    // Movable E-shape (low E root) or A-shape (A string root) barre voicing within frets 1..=10
    let e_fret = (r + 12 - 4) % 12; // E = 4
    let a_fret = (r + 12 - 9) % 12; // A = 9
    if e_fret >= 1 && e_fret <= 9 {
        let f = e_fret;
        match chord.quality {
            ChordQuality::Major => [Some(f), Some(f + 2), Some(f + 2), Some(f + 1), Some(f), Some(f)],
            ChordQuality::Minor => [Some(f), Some(f + 2), Some(f + 2), Some(f), Some(f), Some(f)],
            ChordQuality::Dom7 => [Some(f), Some(f + 2), Some(f), Some(f + 1), Some(f), Some(f)],
            ChordQuality::Maj7 => [Some(f), None, Some(f + 1), Some(f + 1), Some(f), None],
            ChordQuality::Min7 => [Some(f), Some(f + 2), Some(f), Some(f), Some(f), Some(f)],
            ChordQuality::Dim => [Some(f), Some(f + 1), Some(f + 2), Some(f + 1), None, None],
        }
    } else {
        let f = if a_fret == 0 { 12 } else { a_fret }.min(9);
        match chord.quality {
            ChordQuality::Major => [None, Some(f), Some(f + 2), Some(f + 2), Some(f + 2), Some(f)],
            ChordQuality::Minor => [None, Some(f), Some(f + 2), Some(f + 2), Some(f + 1), Some(f)],
            ChordQuality::Dom7 => [None, Some(f), Some(f + 2), Some(f), Some(f + 2), Some(f)],
            ChordQuality::Maj7 => [None, Some(f), Some(f + 2), Some(f + 1), Some(f + 2), Some(f)],
            ChordQuality::Min7 => [None, Some(f), Some(f + 2), Some(f), Some(f + 1), Some(f)],
            ChordQuality::Dim => [None, Some(f), Some(f + 1), Some(f + 2), Some(f + 1), None],
        }
    }
}

/// Format guitar chord voicing as standard tab string (low-E to high-e, e.g. `"x-3-2-0-1-0"`).
pub fn format_voicing_tab(voicing: [Option<u8>; 6]) -> String {
    let mut out = String::new();
    for (i, slot) in voicing.iter().enumerate() {
        if i > 0 {
            out.push('-');
        }
        match slot {
            Some(f) => out.push_str(&format!("{f}")),
            None => out.push('x'),
        }
    }
    out
}

/// Check if `(string_row, fret)` (`string_row = 0` high e .. `5` low E) is part of the voicing.
#[inline]
pub fn is_voicing_dot(voicing_low_to_high: [Option<u8>; 6], string_row: usize, fret: u8) -> bool {
    let low_idx = 5usize.saturating_sub(string_row);
    voicing_low_to_high[low_idx] == Some(fret)
}

/// Fold any guitar MIDI pitch into the treble staff & piano octave range (`C4..=C6`).
pub const fn fold_to_staff_range(mut midi: u8) -> u8 {
    while midi < MIN_MIDI {
        midi += 12;
    }
    while midi > MAX_MIDI {
        midi -= 12;
    }
    midi
}
