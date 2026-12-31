//! Pure-integer deterministic layout & hit-testing for BoardClub 4-in-1 (`880x580` at `(68, 46)`).
//! Every interactive and semantic rect is strictly in-bounds and pairwise non-overlapping.

use gui_core::Rect;

use crate::checkers::CHK_SIZE;
use crate::connect4::{C4_COLS, C4_ROWS};
use crate::go::GO_SIZE;
use crate::othello::OTH_SIZE;
use crate::types::GameKind;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const TOPBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 38);
pub const STAGE_RECT: Rect = Rect::from_xywh(10, 74, 540, 478);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, 556, WIN_W, 24);

// Board header controls (inside STAGE_RECT top strip)
pub const TURN_BANNER_RECT: Rect = Rect::from_xywh(18, 78, 342, 22);
pub const COORDS_TOGGLE_RECT: Rect = Rect::from_xywh(368, 78, 84, 22);
pub const GUIDES_TOGGLE_RECT: Rect = Rect::from_xywh(458, 78, 84, 22);

// Primary interactive Board Document viewport
pub const BOARD_RECT: Rect = Rect::from_xywh(24, 106, 512, 410);

// Exact board rendering geometries inside BOARD_RECT
pub const GO_BOARD_RECT: Rect = Rect::from_xywh(77, 108, 406, 406);
pub const GO_ORIGIN_X: i32 = 120;
pub const GO_ORIGIN_Y: i32 = 151;
pub const GO_STEP: i32 = 40;

pub const GRID8_BOARD_RECT: Rect = Rect::from_xywh(78, 109, 404, 404);
pub const GRID8_ORIGIN_X: i32 = 104;
pub const GRID8_ORIGIN_Y: i32 = 135;
pub const GRID8_CELL: i32 = 44;

pub const C4_FRAME_RECT: Rect = Rect::from_xywh(62, 138, 436, 372);
pub const C4_ORIGIN_X: i32 = 77;
pub const C4_ORIGIN_Y: i32 = 156;
pub const C4_CELL_W: i32 = 58;
pub const C4_CELL_H: i32 = 56;

pub const QUICK_STRIP_COUNT: usize = 9;
pub const MAX_CANDIDATES: usize = 12;
pub const VISIBLE_HISTORY_ROWS: usize = 4;

// Sidebar cards
pub const CARD_MATCH_RECT: Rect = Rect::from_xywh(558, 74, 312, 96);
pub const SCORE_P1_RECT: Rect = Rect::from_xywh(566, 98, 144, 34);
pub const SCORE_P2_RECT: Rect = Rect::from_xywh(718, 98, 144, 34);
pub const PASS_BTN_RECT: Rect = Rect::from_xywh(566, 138, 70, 26);
pub const AI_STEP_BTN_RECT: Rect = Rect::from_xywh(641, 138, 70, 26);
pub const DEMO_BTN_RECT: Rect = Rect::from_xywh(716, 138, 70, 26);
pub const RESIGN_BTN_RECT: Rect = Rect::from_xywh(791, 138, 70, 26);

pub const CARD_CANDS_RECT: Rect = Rect::from_xywh(558, 176, 312, 110);

pub const CARD_HISTORY_RECT: Rect = Rect::from_xywh(558, 292, 312, 108);
pub const HIST_FIRST_RECT: Rect = Rect::from_xywh(758, 296, 24, 20);
pub const HIST_PREV_RECT: Rect = Rect::from_xywh(785, 296, 24, 20);
pub const HIST_NEXT_RECT: Rect = Rect::from_xywh(812, 296, 24, 20);
pub const HIST_LAST_RECT: Rect = Rect::from_xywh(839, 296, 24, 20);
pub const HIST_LIST_RECT: Rect = Rect::from_xywh(564, 318, 300, 80);

pub const CARD_IO_RECT: Rect = Rect::from_xywh(558, 406, 312, 92);
pub const CMD_INPUT_RECT: Rect = Rect::from_xywh(566, 412, 236, 24);
pub const CMD_RUN_RECT: Rect = Rect::from_xywh(808, 412, 54, 24);
pub const EXPORT_SGF_RECT: Rect = Rect::from_xywh(566, 442, 145, 24);
pub const IMPORT_SGF_RECT: Rect = Rect::from_xywh(717, 442, 145, 24);
pub const SAVE_JSON_RECT: Rect = Rect::from_xywh(566, 470, 145, 24);
pub const LOAD_JSON_RECT: Rect = Rect::from_xywh(717, 470, 145, 24);

pub const CARD_STATS_RECT: Rect = Rect::from_xywh(558, 504, 312, 48);
pub const SAVE_STATS_RECT: Rect = Rect::from_xywh(730, 508, 68, 18);
pub const RESET_STATS_RECT: Rect = Rect::from_xywh(804, 508, 58, 18);
pub const STATS_LABEL_RECT: Rect = Rect::from_xywh(566, 530, 296, 18);

pub const fn game_tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(10, 37, 88, 28),
        1 => Rect::from_xywh(104, 37, 104, 28),
        2 => Rect::from_xywh(214, 37, 110, 28),
        _ => Rect::from_xywh(330, 37, 96, 28),
    }
}

pub const fn diff_btn_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(442, 37, 52, 28),
        1 => Rect::from_xywh(498, 37, 62, 28),
        2 => Rect::from_xywh(564, 37, 52, 28),
        _ => Rect::from_xywh(620, 37, 44, 28),
    }
}

pub const HINT_BTN_RECT: Rect = Rect::from_xywh(674, 37, 54, 28);
pub const UNDO_BTN_RECT: Rect = Rect::from_xywh(732, 37, 56, 28);
pub const NEW_BTN_RECT: Rect = Rect::from_xywh(792, 37, 78, 28);

pub const fn quick_strip_rect(idx: usize) -> Rect {
    Rect::from_xywh(24 + (idx as i32) * 57, 522, 54, 26)
}

pub const fn cand_btn_rect(idx: usize) -> Rect {
    let col = (idx % 4) as i32;
    let row = (idx / 4) as i32;
    Rect::from_xywh(566 + col * 75, 200 + row * 28, 70, 24)
}

pub const fn hist_row_rect(idx: usize) -> Rect {
    Rect::from_xywh(566, 320 + (idx as i32) * 20, 296, 18)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    GameTab(usize),
    Difficulty(usize),
    Hint,
    Undo,
    NewGame,
    ToggleCoords,
    ToggleGuides,
    Board,
    QuickStrip(usize),
    Pass,
    AiStep,
    Demo,
    Resign,
    Candidate(usize),
    HistFirst,
    HistPrev,
    HistNext,
    HistLast,
    HistRow(usize),
    CmdInput,
    CmdRun,
    ExportSgf,
    ImportSgf,
    SaveJson,
    LoadJson,
    SaveStats,
    ResetStats,
}

pub fn hit_ui(x: i32, y: i32, cand_count: usize, hist_count: usize) -> Option<UiTarget> {
    for i in 0..4 {
        if game_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::GameTab(i));
        }
    }
    for i in 0..4 {
        if diff_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::Difficulty(i));
        }
    }
    if HINT_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Hint);
    }
    if UNDO_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Undo);
    }
    if NEW_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::NewGame);
    }
    if COORDS_TOGGLE_RECT.contains_point(x, y) {
        return Some(UiTarget::ToggleCoords);
    }
    if GUIDES_TOGGLE_RECT.contains_point(x, y) {
        return Some(UiTarget::ToggleGuides);
    }
    if BOARD_RECT.contains_point(x, y) {
        return Some(UiTarget::Board);
    }
    for i in 0..QUICK_STRIP_COUNT {
        if quick_strip_rect(i).contains_point(x, y) {
            return Some(UiTarget::QuickStrip(i));
        }
    }
    if PASS_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Pass);
    }
    if AI_STEP_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::AiStep);
    }
    if DEMO_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Demo);
    }
    if RESIGN_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Resign);
    }
    for i in 0..cand_count.min(MAX_CANDIDATES) {
        if cand_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::Candidate(i));
        }
    }
    if HIST_FIRST_RECT.contains_point(x, y) {
        return Some(UiTarget::HistFirst);
    }
    if HIST_PREV_RECT.contains_point(x, y) {
        return Some(UiTarget::HistPrev);
    }
    if HIST_NEXT_RECT.contains_point(x, y) {
        return Some(UiTarget::HistNext);
    }
    if HIST_LAST_RECT.contains_point(x, y) {
        return Some(UiTarget::HistLast);
    }
    for i in 0..hist_count.min(VISIBLE_HISTORY_ROWS) {
        if hist_row_rect(i).contains_point(x, y) {
            return Some(UiTarget::HistRow(i));
        }
    }
    if CMD_INPUT_RECT.contains_point(x, y) {
        return Some(UiTarget::CmdInput);
    }
    if CMD_RUN_RECT.contains_point(x, y) {
        return Some(UiTarget::CmdRun);
    }
    if EXPORT_SGF_RECT.contains_point(x, y) {
        return Some(UiTarget::ExportSgf);
    }
    if IMPORT_SGF_RECT.contains_point(x, y) {
        return Some(UiTarget::ImportSgf);
    }
    if SAVE_JSON_RECT.contains_point(x, y) {
        return Some(UiTarget::SaveJson);
    }
    if LOAD_JSON_RECT.contains_point(x, y) {
        return Some(UiTarget::LoadJson);
    }
    if SAVE_STATS_RECT.contains_point(x, y) {
        return Some(UiTarget::SaveStats);
    }
    if RESET_STATS_RECT.contains_point(x, y) {
        return Some(UiTarget::ResetStats);
    }
    None
}

/// Map a window coordinate `(x, y)` to a board cell `(col, row)` for the active game.
pub fn screen_to_board_cell(game: GameKind, x: i32, y: i32) -> Option<(u8, u8)> {
    match game {
        GameKind::Go => {
            let rx = x - GO_ORIGIN_X + GO_STEP / 2;
            let ry = y - GO_ORIGIN_Y + GO_STEP / 2;
            if rx < 0 || ry < 0 {
                return None;
            }
            let c = rx / GO_STEP;
            let r = ry / GO_STEP;
            if c >= 0 && (c as usize) < GO_SIZE && r >= 0 && (r as usize) < GO_SIZE {
                Some((c as u8, r as u8))
            } else {
                None
            }
        }
        GameKind::Othello | GameKind::Checkers => {
            let rx = x - GRID8_ORIGIN_X;
            let ry = y - GRID8_ORIGIN_Y;
            if rx < 0 || ry < 0 {
                return None;
            }
            let c = rx / GRID8_CELL;
            let r = ry / GRID8_CELL;
            let dim = if game == GameKind::Othello { OTH_SIZE } else { CHK_SIZE };
            if c >= 0 && (c as usize) < dim && r >= 0 && (r as usize) < dim {
                Some((c as u8, r as u8))
            } else {
                None
            }
        }
        GameKind::Connect4 => {
            if !BOARD_RECT.contains_point(x, y) {
                return None;
            }
            let rx = x - C4_ORIGIN_X;
            if rx < 0 || rx >= (C4_COLS as i32) * C4_CELL_W {
                return None;
            }
            let c = rx / C4_CELL_W;
            let r = ((y - C4_ORIGIN_Y).max(0) / C4_CELL_H).min(C4_ROWS as i32 - 1);
            if c >= 0 && (c as usize) < C4_COLS {
                Some((c as u8, r as u8))
            } else {
                None
            }
        }
    }
}
