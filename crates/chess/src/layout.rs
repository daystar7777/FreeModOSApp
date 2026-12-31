//! Shared window layout geometry and hit-testing for FreeModOS Chess.
//! Compiled on both host (`cargo test`) and `target_os = "none"` to guarantee
//! pixel-accurate alignment between rendering and pointer interaction.

use crate::engine::{PieceKind, PresetKind, Square};
use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 560;
pub const TITLEBAR_H: i32 = 32;
pub const APP_CONTROL_RECT: Rect = Rect::from_xywh(0, 0, WIDTH as i32, TITLEBAR_H);

// Left side: Evaluation bar + 8x8 Chessboard (50px squares = 400x400 + dedicated coordinate rails)
pub const SQ_SIZE: i32 = 50;
pub const EVAL_LABEL_RECT: Rect = Rect::from_xywh(1, 42, 35, 18);
pub const EVAL_BAR_RECT: Rect = Rect::from_xywh(12, 66, 14, 440);

pub const TOP_PLAYER_RECT: Rect = Rect::from_xywh(36, 38, 440, 24);
pub const BOARD_FRAME_RECT: Rect = Rect::from_xywh(36, 66, 440, 440);
pub const BOARD_X: i32 = 56;
pub const BOARD_Y: i32 = 82;
pub const BOARD_RECT: Rect = Rect::from_xywh(BOARD_X, BOARD_Y, SQ_SIZE * 8, SQ_SIZE * 8);
pub const BOT_PLAYER_RECT: Rect = Rect::from_xywh(36, 510, 440, 24);

// Right side cards (x = 486..808, w = 322)
pub const STATUS_CARD: Rect = Rect::from_xywh(486, 38, 322, 62);
pub const STATUS_HEADLINE_RECT: Rect = Rect::from_xywh(496, 42, 302, 18);
pub const STATUS_OPENING_RECT: Rect = Rect::from_xywh(496, 62, 302, 16);
pub const STATUS_META_RECT: Rect = Rect::from_xywh(496, 80, 302, 16);

pub const SETTINGS_CARD: Rect = Rect::from_xywh(486, 106, 322, 92);
pub const INSPECTOR_CARD: Rect = Rect::from_xywh(486, 204, 322, 210);
pub const INPUT_MOVE_RECT: Rect = Rect::from_xywh(486, 419, 258, 28);
pub const BTN_PLAY_MOVE: Rect = Rect::from_xywh(750, 419, 58, 28);
pub const ACTIONS_CARD: Rect = Rect::from_xywh(486, 452, 322, 82);

// Bottom status bar
pub const FOOTER_RECT: Rect = Rect::from_xywh(1, 537, 818, 22);

// Settings Card buttons (Row 1: Opponent Mode, Row 2: AI Depth)
pub const DEPTH_SLIDER_RECT: Rect = Rect::from_xywh(494, 108, 306, 18);
pub const BTN_MODE_AI_W: Rect = Rect::from_xywh(494, 128, 98, 26);
pub const BTN_MODE_AI_B: Rect = Rect::from_xywh(598, 128, 98, 26);
pub const BTN_MODE_2P: Rect = Rect::from_xywh(702, 128, 98, 26);

pub const BTN_DEPTH_1: Rect = Rect::from_xywh(494, 162, 98, 26);
pub const BTN_DEPTH_2: Rect = Rect::from_xywh(598, 162, 98, 26);
pub const BTN_DEPTH_3: Rect = Rect::from_xywh(702, 162, 98, 26);

// Inspector Tabs
pub const TAB_MOVES: Rect = Rect::from_xywh(494, 210, 100, 26);
pub const TAB_OPENINGS: Rect = Rect::from_xywh(598, 210, 100, 26);
pub const TAB_PGN: Rect = Rect::from_xywh(702, 210, 98, 26);
pub const INSPECTOR_BODY: Rect = Rect::from_xywh(494, 240, 306, 170);

// Move list scroll controls inside Moves tab
pub const BTN_SCROLL_UP: Rect = Rect::from_xywh(752, 241, 22, 18);
pub const BTN_SCROLL_DOWN: Rect = Rect::from_xywh(777, 241, 22, 18);
pub const MOVE_ROWS_VISIBLE: usize = 7;

// PGN / FEN tab subregions inside INSPECTOR_BODY
pub const PGN_BOX_RECT: Rect = Rect::from_xywh(496, 242, 302, 88);
pub const FEN_BOX_RECT: Rect = Rect::from_xywh(496, 333, 302, 52);
pub const SEARCH_STATS_RECT: Rect = Rect::from_xywh(496, 388, 302, 18);

// Action Buttons Card (Row 1 & Row 2)
pub const BTN_NEW: Rect = Rect::from_xywh(494, 458, 72, 32);
pub const BTN_UNDO: Rect = Rect::from_xywh(572, 458, 72, 32);
pub const BTN_HINT: Rect = Rect::from_xywh(650, 458, 72, 32);
pub const BTN_FLIP: Rect = Rect::from_xywh(728, 458, 72, 32);

pub const BTN_AI_MOVE: Rect = Rect::from_xywh(494, 496, 72, 32);
pub const BTN_PGN: Rect = Rect::from_xywh(572, 496, 72, 32);
pub const BTN_SAVE: Rect = Rect::from_xywh(650, 496, 72, 32);
pub const BTN_THEME: Rect = Rect::from_xywh(728, 496, 72, 32);

// Promotion picker modal (centered over board)
pub const PROMO_MODAL_RECT: Rect = Rect::from_xywh(112, 220, 288, 132);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Moves,
    Openings,
    Pgn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Square(Square),
    PromoteChoice(PieceKind),
    PromoteCancel,
    ModeAiBlack, // Human = White, AI = Black
    ModeAiWhite, // Human = Black, AI = White
    ModeTwoPlayer,
    Depth(u8),
    Tab(InspectorTab),
    ScrollUp,
    ScrollDown,
    Preset(PresetKind),
    MoveInput,
    BtnPlayMove,
    BtnNew,
    BtnUndo,
    BtnHint,
    BtnFlip,
    BtnAiMove,
    BtnPgn,
    BtnSave,
    BtnTheme,
}

pub fn preset_row_rect(index: usize) -> Rect {
    Rect::from_xywh(498, 243 + (index as i32) * 33, 298, 31)
}

pub fn move_row_rect(row: usize) -> Rect {
    Rect::from_xywh(496, 263 + (row as i32) * 21, 302, 20)
}

pub fn promo_choice_rect(index: usize) -> Rect {
    // 4 cards of 62x74 with 8px gaps inside x=124..388, y=260..334
    Rect::from_xywh(124 + (index as i32) * 68, 260, 60, 76)
}

pub const PROMO_CHOICES: [PieceKind; 4] = [
    PieceKind::Queen,
    PieceKind::Rook,
    PieceKind::Bishop,
    PieceKind::Knight,
];

/// Converts a board `Square` to its on-screen `Rect` respecting board orientation.
pub fn square_rect(sq: Square, flipped: bool) -> Rect {
    let col = if flipped { 7 - sq.file() } else { sq.file() } as i32;
    let row = if flipped { sq.rank() } else { 7 - sq.rank() } as i32;
    Rect::from_xywh(BOARD_X + col * SQ_SIZE, BOARD_Y + row * SQ_SIZE, SQ_SIZE, SQ_SIZE)
}

/// Converts window-local `(x, y)` inside the chessboard to a `Square`.
pub fn point_to_square(x: i32, y: i32, flipped: bool) -> Option<Square> {
    if !BOARD_RECT.contains_point(x, y) {
        return None;
    }
    let col = ((x - BOARD_X) / SQ_SIZE) as u8;
    let row = ((y - BOARD_Y) / SQ_SIZE) as u8;
    let file = if flipped { 7 - col } else { col };
    let rank = if flipped { row } else { 7 - row };
    Square::from_coords(file, rank)
}

/// Hit-tests window-local `(x, y)` against all interactive elements.
pub fn hit_test(x: i32, y: i32, flipped: bool, tab: InspectorTab, promo_open: bool) -> Option<Hit> {
    if promo_open {
        if PROMO_MODAL_RECT.contains_point(x, y) {
            for (i, &kind) in PROMO_CHOICES.iter().enumerate() {
                if promo_choice_rect(i).contains_point(x, y) {
                    return Some(Hit::PromoteChoice(kind));
                }
            }
            return None;
        }
        return Some(Hit::PromoteCancel);
    }

    if let Some(sq) = point_to_square(x, y, flipped) {
        return Some(Hit::Square(sq));
    }
    if BTN_MODE_AI_W.contains_point(x, y) {
        return Some(Hit::ModeAiBlack);
    }
    if BTN_MODE_AI_B.contains_point(x, y) {
        return Some(Hit::ModeAiWhite);
    }
    if BTN_MODE_2P.contains_point(x, y) {
        return Some(Hit::ModeTwoPlayer);
    }
    if BTN_DEPTH_1.contains_point(x, y) {
        return Some(Hit::Depth(1));
    }
    if BTN_DEPTH_2.contains_point(x, y) {
        return Some(Hit::Depth(2));
    }
    if BTN_DEPTH_3.contains_point(x, y) {
        return Some(Hit::Depth(3));
    }
    if TAB_MOVES.contains_point(x, y) {
        return Some(Hit::Tab(InspectorTab::Moves));
    }
    if TAB_OPENINGS.contains_point(x, y) {
        return Some(Hit::Tab(InspectorTab::Openings));
    }
    if TAB_PGN.contains_point(x, y) {
        return Some(Hit::Tab(InspectorTab::Pgn));
    }

    match tab {
        InspectorTab::Moves => {
            if BTN_SCROLL_UP.contains_point(x, y) {
                return Some(Hit::ScrollUp);
            }
            if BTN_SCROLL_DOWN.contains_point(x, y) {
                return Some(Hit::ScrollDown);
            }
        }
        InspectorTab::Openings => {
            for (i, &preset) in PresetKind::ALL.iter().enumerate() {
                if preset_row_rect(i).contains_point(x, y) {
                    return Some(Hit::Preset(preset));
                }
            }
        }
        InspectorTab::Pgn => {}
    }

    if INPUT_MOVE_RECT.contains_point(x, y) {
        return Some(Hit::MoveInput);
    }
    if BTN_PLAY_MOVE.contains_point(x, y) {
        return Some(Hit::BtnPlayMove);
    }
    if BTN_NEW.contains_point(x, y) {
        return Some(Hit::BtnNew);
    }
    if BTN_UNDO.contains_point(x, y) {
        return Some(Hit::BtnUndo);
    }
    if BTN_HINT.contains_point(x, y) {
        return Some(Hit::BtnHint);
    }
    if BTN_FLIP.contains_point(x, y) {
        return Some(Hit::BtnFlip);
    }
    if BTN_AI_MOVE.contains_point(x, y) {
        return Some(Hit::BtnAiMove);
    }
    if BTN_PGN.contains_point(x, y) {
        return Some(Hit::BtnPgn);
    }
    if BTN_SAVE.contains_point(x, y) {
        return Some(Hit::BtnSave);
    }
    if BTN_THEME.contains_point(x, y) {
        return Some(Hit::BtnTheme);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_squares_roundtrip_both_orientations() {
        for flipped in [false, true] {
            for idx in 0..64u8 {
                let sq = Square(idx);
                let r = square_rect(sq, flipped);
                let cx = (r.left + r.right) / 2;
                let cy = (r.top + r.bottom) / 2;
                assert_eq!(point_to_square(cx, cy, flipped), Some(sq));
                assert_eq!(hit_test(cx, cy, flipped, InspectorTab::Moves, false), Some(Hit::Square(sq)));
            }
        }
    }

    #[test]
    fn interactive_controls_stay_within_window_and_hit_cleanly() {
        let win_bounds = Rect::from_xywh(0, TITLEBAR_H, WIDTH as i32, HEIGHT as i32 - TITLEBAR_H);
        let controls = [
            (BTN_MODE_AI_W, Hit::ModeAiBlack),
            (BTN_MODE_AI_B, Hit::ModeAiWhite),
            (BTN_MODE_2P, Hit::ModeTwoPlayer),
            (BTN_DEPTH_1, Hit::Depth(1)),
            (BTN_DEPTH_2, Hit::Depth(2)),
            (BTN_DEPTH_3, Hit::Depth(3)),
            (TAB_MOVES, Hit::Tab(InspectorTab::Moves)),
            (TAB_OPENINGS, Hit::Tab(InspectorTab::Openings)),
            (TAB_PGN, Hit::Tab(InspectorTab::Pgn)),
            (INPUT_MOVE_RECT, Hit::MoveInput),
            (BTN_PLAY_MOVE, Hit::BtnPlayMove),
            (BTN_NEW, Hit::BtnNew),
            (BTN_UNDO, Hit::BtnUndo),
            (BTN_HINT, Hit::BtnHint),
            (BTN_FLIP, Hit::BtnFlip),
            (BTN_AI_MOVE, Hit::BtnAiMove),
            (BTN_PGN, Hit::BtnPgn),
            (BTN_SAVE, Hit::BtnSave),
            (BTN_THEME, Hit::BtnTheme),
        ];
        for (rect, expected) in controls {
            assert_eq!(rect.intersect(win_bounds), rect, "control out of bounds: {expected:?}");
            let cx = (rect.left + rect.right) / 2;
            let cy = (rect.top + rect.bottom) / 2;
            assert_eq!(hit_test(cx, cy, false, InspectorTab::Moves, false), Some(expected));
        }
        // Preset rows in Openings tab
        for (i, &preset) in PresetKind::ALL.iter().enumerate() {
            let r = preset_row_rect(i);
            assert_eq!(r.intersect(INSPECTOR_BODY), r);
            assert_eq!(
                hit_test((r.left + r.right) / 2, (r.top + r.bottom) / 2, false, InspectorTab::Openings, false),
                Some(Hit::Preset(preset))
            );
        }
        // Move rows and PGN subregions strictly inside INSPECTOR_BODY
        for row in 0..MOVE_ROWS_VISIBLE {
            let r = move_row_rect(row);
            assert_eq!(r.intersect(INSPECTOR_BODY), r);
        }
        for sub in [PGN_BOX_RECT, FEN_BOX_RECT, SEARCH_STATS_RECT] {
            assert_eq!(sub.intersect(INSPECTOR_BODY), sub);
        }
        assert!(PGN_BOX_RECT.bottom <= FEN_BOX_RECT.top);
        assert!(FEN_BOX_RECT.bottom <= SEARCH_STATS_RECT.top);
        assert!(INSPECTOR_CARD.bottom < INPUT_MOVE_RECT.top);
        assert!(INPUT_MOVE_RECT.bottom < ACTIONS_CARD.top);
        assert!(INPUT_MOVE_RECT.right < BTN_PLAY_MOVE.left);
        // Promotion modal blocks clicks outside and selects pieces inside
        for (i, &kind) in PROMO_CHOICES.iter().enumerate() {
            let r = promo_choice_rect(i);
            assert_eq!(
                hit_test((r.left + r.right) / 2, (r.top + r.bottom) / 2, false, InspectorTab::Moves, true),
                Some(Hit::PromoteChoice(kind))
            );
        }
        assert_eq!(hit_test(10, 40, false, InspectorTab::Moves, true), Some(Hit::PromoteCancel));
    }
}
