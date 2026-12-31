//! Pure-integer `880 x 580` layout geometry and hit-testing for ScoreStudio.
//!
//! Every interactive control has an exact, strictly in-bounds, non-overlapping `Rect`
//! verified by host unit tests.

use gui_core::Rect;

use crate::model::{NUM_BARS, NUM_STEPS};
use crate::theory::{circle_offset, GUITAR_MAX_FRET, MAX_MIDI, MIN_MIDI};

pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;
pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;

pub const fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W, 32)
}

// Major section frames
pub const TOOLBAR_RECT: Rect = Rect::new(8, 34, 872, 64);
pub const THEORY_BAR_RECT: Rect = Rect::new(8, 68, 872, 96);

pub const STAFF_CARD_RECT: Rect = Rect::new(8, 100, 636, 308);
pub const STAFF_PAPER_RECT: Rect = Rect::new(14, 128, 630, 274);

pub const CIRCLE_CARD_RECT: Rect = Rect::new(644, 100, 872, 308);
pub const CIRCLE_CX: i32 = 758;
pub const CIRCLE_CY: i32 = 192;
pub const CIRCLE_R_OUT: i32 = 58;
pub const CIRCLE_R_IN: i32 = 34;
pub const THEORY_INFO_RECT: Rect = Rect::new(652, 264, 864, 304);

pub const PIANO_CARD_RECT: Rect = Rect::new(8, 314, 422, 548);
pub const PIANO_BED_RECT: Rect = Rect::new(18, 362, 408, 518);
pub const WHITE_KEY_W: i32 = 26;
pub const WHITE_KEY_H: i32 = 156;
pub const BLACK_KEY_W: i32 = 16;
pub const BLACK_KEY_H: i32 = 92;

pub const FRET_CARD_RECT: Rect = Rect::new(430, 314, 872, 548);
pub const FRET_BOARD_RECT: Rect = Rect::new(456, 358, 864, 504);
pub const FRET_NUT_W: i32 = 24;
pub const FRET_COL_W: i32 = 32;
pub const FRET_ROW_H: i32 = 24;

pub const STATUS_RECT: Rect = Rect::new(1, 552, 879, 579);

// Treble staff engraving coordinates inside STAFF_PAPER_RECT
pub const STAFF_TOP_LINE_Y: i32 = 184; // F5 (diatonic pos 10)
pub const STAFF_LINE_SP: i32 = 12;     // 12 px per line -> 6 px per diatonic step
pub const STAFF_HALF_SP: i32 = 6;
pub const STAFF_BOT_LINE_Y: i32 = STAFF_TOP_LINE_Y + STAFF_LINE_SP * 4; // 232 (E4, pos 2)
pub const STAFF_C4_Y: i32 = STAFF_BOT_LINE_Y + STAFF_LINE_SP; // 244 (C4, pos 0)
pub const STAFF_GRID_X: i32 = 104;
pub const STAFF_STEP_W: i32 = 32;
pub const STAFF_BAR_W: i32 = STAFF_STEP_W * 4; // 128

// ---- Band 1: Top Toolbar (y = 37..61) ----

pub const fn import_mid_rect() -> Rect { Rect::from_xywh(10, 37, 64, 24) }
pub const fn export_mid_rect() -> Rect { Rect::from_xywh(78, 37, 48, 24) }
pub const fn export_wav_rect() -> Rect { Rect::from_xywh(130, 37, 46, 24) }
pub const fn export_pdf_rect() -> Rect { Rect::from_xywh(180, 37, 44, 24) }
pub const fn save_json_rect() -> Rect { Rect::from_xywh(228, 37, 46, 24) }
pub const fn load_json_rect() -> Rect { Rect::from_xywh(278, 37, 48, 24) }
pub const fn reload_demo_rect() -> Rect { Rect::from_xywh(330, 37, 48, 24) }

pub const fn undo_rect() -> Rect { Rect::from_xywh(388, 37, 48, 24) }
pub const fn redo_rect() -> Rect { Rect::from_xywh(440, 37, 48, 24) }
pub const fn transpose_down_rect() -> Rect { Rect::from_xywh(492, 37, 44, 24) }
pub const fn transpose_up_rect() -> Rect { Rect::from_xywh(540, 37, 44, 24) }

pub const fn step_prev_rect() -> Rect { Rect::from_xywh(594, 37, 40, 24) }
pub const fn play_pause_rect() -> Rect { Rect::from_xywh(638, 37, 58, 24) }
pub const fn step_next_rect() -> Rect { Rect::from_xywh(700, 37, 40, 24) }
pub const fn bpm_down_rect() -> Rect { Rect::from_xywh(748, 37, 24, 24) }
pub const fn bpm_val_rect() -> Rect { Rect::from_xywh(774, 37, 68, 24) }
pub const fn bpm_up_rect() -> Rect { Rect::from_xywh(844, 37, 24, 24) }

// ---- Band 2: Theory & Progression Bar (y = 70..94) ----

pub const fn dur_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(10, 70, 42, 24),
        1 => Rect::from_xywh(56, 70, 38, 24),
        2 => Rect::from_xywh(98, 70, 38, 24),
        _ => Rect::from_xywh(140, 70, 42, 24),
    }
}

pub const fn append_note_rect() -> Rect { Rect::from_xywh(188, 70, 58, 24) }
pub const fn clear_step_rect() -> Rect { Rect::from_xywh(250, 70, 48, 24) }

pub const fn scale_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(308, 70, 38, 24),
        1 => Rect::from_xywh(350, 70, 38, 24),
        2 => Rect::from_xywh(392, 70, 44, 24),
        3 => Rect::from_xywh(440, 70, 38, 24),
        _ => Rect::from_xywh(482, 70, 48, 24),
    }
}

pub const fn prog_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(540, 70, 80, 24),
        1 => Rect::from_xywh(624, 70, 80, 24),
        2 => Rect::from_xywh(708, 70, 80, 24),
        _ => Rect::from_xywh(792, 70, 78, 24),
    }
}

// ---- Band 3: Staff Bar Controls & Circle of Fifths ----

pub const fn cycle_chord_rect() -> Rect { Rect::from_xywh(14, 278, 86, 24) }

pub const fn bar_btn_rect(bar: usize) -> Rect {
    let b = if bar >= NUM_BARS { NUM_BARS - 1 } else { bar } as i32;
    Rect::from_xywh(STAFF_GRID_X + b * STAFF_BAR_W + 2, 278, STAFF_BAR_W - 4, 24)
}

/// Non-overlapping `22 x 18` interactive rect for each of the 12 Circle of Fifths keys (`slot 0..12`).
pub const fn circle_key_rect(slot: usize) -> Rect {
    let (dx, dy) = circle_offset(slot, CIRCLE_R_OUT);
    Rect::from_xywh(CIRCLE_CX + dx - 11, CIRCLE_CY + dy - 9, 22, 18)
}

/// Y coordinate for a treble-staff diatonic position (`0 = C4 .. 14 = C6`).
#[inline]
pub const fn staff_y_for_diatonic(pos: i32) -> i32 {
    STAFF_C4_Y - pos * STAFF_HALF_SP
}

/// Center X coordinate of step `0..16` on the treble staff.
#[inline]
pub const fn staff_x_for_step(step: usize) -> i32 {
    STAFF_GRID_X + (step as i32) * STAFF_STEP_W + STAFF_STEP_W / 2
}

// ---- Band 4: 2-Octave Piano Keyboard (`C4 = 60 ..= C6 = 84`) ----

/// Visual full-height rect for white key `white_idx` (`0..15` = `C4..C6`).
pub const fn white_key_visual_rect(white_idx: usize) -> Rect {
    Rect::from_xywh(
        PIANO_BED_RECT.left + (white_idx as i32) * WHITE_KEY_W,
        PIANO_BED_RECT.top,
        WHITE_KEY_W,
        WHITE_KEY_H,
    )
}

/// Non-overlapping lower-band semantic rect for white key `white_idx` (`0..15`), strictly below black keys.
pub const fn white_key_semantic_rect(white_idx: usize) -> Rect {
    Rect::from_xywh(
        PIANO_BED_RECT.left + (white_idx as i32) * WHITE_KEY_W + 1,
        PIANO_BED_RECT.top + BLACK_KEY_H + 2,
        WHITE_KEY_W - 2,
        WHITE_KEY_H - BLACK_KEY_H - 4,
    )
}

/// Mapping from MIDI `60..=84` to `(is_black, index)`:
/// - White keys return `(false, white_idx 0..15)`
/// - Black keys return `(true, left_white_idx)` where the black key straddles `left_white_idx` and `left_white_idx + 1`.
pub const fn midi_piano_slot(midi: u8) -> (bool, usize) {
    let m = if midi < MIN_MIDI {
        MIN_MIDI
    } else if midi > MAX_MIDI {
        MAX_MIDI
    } else {
        midi
    };
    let rel = (m - MIN_MIDI) as usize;
    let oct = rel / 12;
    let pc = rel % 12;
    let base_w = oct * 7;
    match pc {
        0 => (false, base_w),
        1 => (true, base_w),      // C#
        2 => (false, base_w + 1),
        3 => (true, base_w + 1),  // D#
        4 => (false, base_w + 2),
        5 => (false, base_w + 3),
        6 => (true, base_w + 3),  // F#
        7 => (false, base_w + 4),
        8 => (true, base_w + 4),  // G#
        9 => (false, base_w + 5),
        10 => (true, base_w + 5), // A#
        _ => (false, base_w + 6),
    }
}

/// Exact rect for black key sitting between `left_white_idx` and `left_white_idx + 1`.
pub const fn black_key_rect(left_white_idx: usize) -> Rect {
    let boundary_x = PIANO_BED_RECT.left + ((left_white_idx as i32) + 1) * WHITE_KEY_W;
    Rect::from_xywh(
        boundary_x - BLACK_KEY_W / 2,
        PIANO_BED_RECT.top,
        BLACK_KEY_W,
        BLACK_KEY_H,
    )
}

/// Non-overlapping semantic rect for any of the 25 piano keys (`midi 60..=84`).
pub const fn piano_key_semantic_rect(midi: u8) -> Rect {
    let (is_black, idx) = midi_piano_slot(midi);
    if is_black {
        black_key_rect(idx)
    } else {
        white_key_semantic_rect(idx)
    }
}

/// Hit-test mouse pointer `(x, y)` on the 2-octave piano keyboard (black keys checked first).
pub fn hit_piano_key(x: i32, y: i32) -> Option<u8> {
    if !PIANO_BED_RECT.contains_point(x, y) {
        return None;
    }
    // Check black keys first since they sit visually on top of white keys
    for midi in MIN_MIDI..=MAX_MIDI {
        let (is_black, idx) = midi_piano_slot(midi);
        if is_black && black_key_rect(idx).contains_point(x, y) {
            return Some(midi);
        }
    }
    // Then check full-height white keys
    for midi in MIN_MIDI..=MAX_MIDI {
        let (is_black, idx) = midi_piano_slot(midi);
        if !is_black && white_key_visual_rect(idx).contains_point(x, y) {
            return Some(midi);
        }
    }
    None
}

// ---- Guitar Fretboard Coordinates & Hit-Testing ----

/// Center `(cx, cy)` of string `row` (`0 = high e .. 5 = low E`) and `fret` (`0..=12`).
pub const fn fret_dot_center(row: usize, fret: u8) -> (i32, i32) {
    let cx = if fret == 0 {
        FRET_BOARD_RECT.left + FRET_NUT_W / 2
    } else {
        FRET_BOARD_RECT.left + FRET_NUT_W + ((fret as i32) - 1) * FRET_COL_W + FRET_COL_W / 2
    };
    let cy = FRET_BOARD_RECT.top + (row as i32) * FRET_ROW_H + FRET_ROW_H / 2 + 1;
    (cx, cy)
}

/// Hit-test `(x, y)` on the 6-string guitar fretboard -> `Some((string_row, fret))`.
pub fn hit_fretboard(x: i32, y: i32) -> Option<(usize, u8)> {
    if !FRET_BOARD_RECT.contains_point(x, y) {
        return None;
    }
    let row = ((y - FRET_BOARD_RECT.top) / FRET_ROW_H).clamp(0, 5) as usize;
    let rel_x = x - FRET_BOARD_RECT.left;
    let fret = if rel_x < FRET_NUT_W {
        0u8
    } else {
        (((rel_x - FRET_NUT_W) / FRET_COL_W) + 1).clamp(1, GUITAR_MAX_FRET as i32) as u8
    };
    Some((row, fret))
}

/// Hit-test `(x, y)` inside the treble staff note area -> `Some((step 0..16, diatonic_pos 0..=14))`.
pub fn hit_staff_note(x: i32, y: i32) -> Option<(usize, i32)> {
    let grid_right = STAFF_GRID_X + (NUM_STEPS as i32) * STAFF_STEP_W;
    if x < STAFF_GRID_X || x >= grid_right || y < 148 || y >= STAFF_PAPER_RECT.bottom {
        return None;
    }
    let step = ((x - STAFF_GRID_X) / STAFF_STEP_W).clamp(0, (NUM_STEPS - 1) as i32) as usize;
    let diatonic_pos = ((STAFF_C4_Y - y + STAFF_HALF_SP / 2) / STAFF_HALF_SP).clamp(0, 14);
    Some((step, diatonic_pos))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    ImportMid,
    ExportMid,
    ExportWav,
    ExportPdf,
    SaveJson,
    LoadJson,
    ReloadDemo,
    Undo,
    Redo,
    TransposeDown,
    TransposeUp,
    StepPrev,
    PlayPause,
    StepNext,
    BpmDown,
    BpmUp,
    Duration(usize),
    AppendNote,
    ClearStep,
    Scale(usize),
    Progression(usize),
    CycleChord,
    BarSelect(usize),
    CircleKey(usize),
    StaffNote(usize, i32),
    PianoKey(u8),
    FretDot(usize, u8),
}

/// Unified hit-test across all interactive UI regions.
pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    if import_mid_rect().contains_point(x, y) { return Some(UiTarget::ImportMid); }
    if export_mid_rect().contains_point(x, y) { return Some(UiTarget::ExportMid); }
    if export_wav_rect().contains_point(x, y) { return Some(UiTarget::ExportWav); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if save_json_rect().contains_point(x, y) { return Some(UiTarget::SaveJson); }
    if load_json_rect().contains_point(x, y) { return Some(UiTarget::LoadJson); }
    if reload_demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if transpose_down_rect().contains_point(x, y) { return Some(UiTarget::TransposeDown); }
    if transpose_up_rect().contains_point(x, y) { return Some(UiTarget::TransposeUp); }
    if step_prev_rect().contains_point(x, y) { return Some(UiTarget::StepPrev); }
    if play_pause_rect().contains_point(x, y) { return Some(UiTarget::PlayPause); }
    if step_next_rect().contains_point(x, y) { return Some(UiTarget::StepNext); }
    if bpm_down_rect().contains_point(x, y) { return Some(UiTarget::BpmDown); }
    if bpm_up_rect().contains_point(x, y) { return Some(UiTarget::BpmUp); }

    for i in 0..4 {
        if dur_rect(i).contains_point(x, y) {
            return Some(UiTarget::Duration(i));
        }
    }
    if append_note_rect().contains_point(x, y) { return Some(UiTarget::AppendNote); }
    if clear_step_rect().contains_point(x, y) { return Some(UiTarget::ClearStep); }
    for i in 0..5 {
        if scale_rect(i).contains_point(x, y) {
            return Some(UiTarget::Scale(i));
        }
    }
    for i in 0..4 {
        if prog_rect(i).contains_point(x, y) {
            return Some(UiTarget::Progression(i));
        }
    }
    if cycle_chord_rect().contains_point(x, y) { return Some(UiTarget::CycleChord); }
    for b in 0..NUM_BARS {
        if bar_btn_rect(b).contains_point(x, y) {
            return Some(UiTarget::BarSelect(b));
        }
    }
    for slot in 0..12 {
        if circle_key_rect(slot).contains_point(x, y) {
            return Some(UiTarget::CircleKey(slot));
        }
    }
    if let Some((step, dpos)) = hit_staff_note(x, y) {
        return Some(UiTarget::StaffNote(step, dpos));
    }
    if let Some(midi) = hit_piano_key(x, y) {
        return Some(UiTarget::PianoKey(midi));
    }
    if let Some((row, fret)) = hit_fretboard(x, y) {
        return Some(UiTarget::FretDot(row, fret));
    }
    None
}
