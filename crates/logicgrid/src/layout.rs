//! Pure-integer deterministic layout & hit-testing for LogicGrid 3-in-1 (`880x580` at `(68, 46)`).
//! Every interactive and semantic rect is strictly in-bounds and pairwise non-overlapping.

use gui_core::Rect;

use crate::minesweeper::{MINE_COLS, MINE_ROWS};
use crate::nonogram::NONO_SIZE;
use crate::sudoku::SUDO_SIZE;
use crate::types::GameKind;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CTL_RECT: Rect = Rect::from_xywh(8, 4, WIN_W - 16, 24);
pub const TOPBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 38);
pub const STAGE_RECT: Rect = Rect::from_xywh(10, 74, 540, 478);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, 556, WIN_W, 24);

// Top Studio Bar controls (y = 37, h = 28)
pub const fn game_tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(10, 37, 138, 28),
        1 => Rect::from_xywh(154, 37, 114, 28),
        _ => Rect::from_xywh(274, 37, 122, 28),
    }
}

pub const UNDO_BTN_RECT: Rect = Rect::from_xywh(414, 37, 68, 28);
pub const HINT_BTN_RECT: Rect = Rect::from_xywh(488, 37, 64, 28);
pub const CHECK_BTN_RECT: Rect = Rect::from_xywh(558, 37, 70, 28);
pub const RESET_BTN_RECT: Rect = Rect::from_xywh(634, 37, 66, 28);
pub const SAVE_BTN_RECT: Rect = Rect::from_xywh(716, 37, 74, 28);
pub const LOAD_BTN_RECT: Rect = Rect::from_xywh(796, 37, 74, 28);

// Left Puzzle Stage header & progress bar
pub const STAGE_BANNER_RECT: Rect = Rect::from_xywh(18, 79, 316, 24);
pub const STAGE_TOGGLE_A_RECT: Rect = Rect::from_xywh(340, 79, 100, 24);
pub const STAGE_TOGGLE_B_RECT: Rect = Rect::from_xywh(446, 79, 96, 24);
pub const PROGRESS_BAR_RECT: Rect = Rect::from_xywh(18, 108, 524, 10);

// Primary Interactive Puzzle Board Document viewport
pub const BOARD_RECT: Rect = Rect::from_xywh(18, 124, 524, 420);

// Nonogram 10x10 exact geometry inside BOARD_RECT
pub const NONO_FRAME_X: i32 = 69;
pub const NONO_FRAME_Y: i32 = 139;
pub const NONO_CLUE_W: i32 = 132;
pub const NONO_CLUE_H: i32 = 100;
pub const NONO_CELL: i32 = 29;
pub const NONO_GRID_X: i32 = NONO_FRAME_X + NONO_CLUE_W; // 201
pub const NONO_GRID_Y: i32 = NONO_FRAME_Y + NONO_CLUE_H; // 239
pub const NONO_GRID_W: i32 = NONO_CELL * (NONO_SIZE as i32); // 290
pub const NONO_PREVIEW_RECT: Rect = Rect::from_xywh(NONO_FRAME_X + 26, NONO_FRAME_Y + 4, 80, 80);

// Sudoku 9x9 exact geometry inside BOARD_RECT
pub const SUDO_CELL: i32 = 42;
pub const SUDO_GRID_W: i32 = SUDO_CELL * (SUDO_SIZE as i32); // 378
pub const SUDO_ORIGIN_X: i32 = 91; // 18 + (524 - 378) / 2
pub const SUDO_ORIGIN_Y: i32 = 145; // 124 + (420 - 378) / 2

// Minesweeper Pro 12x10 exact geometry inside BOARD_RECT
pub const MINE_CELL: i32 = 36;
pub const MINE_GRID_W: i32 = MINE_CELL * (MINE_COLS as i32); // 432
pub const MINE_GRID_H: i32 = MINE_CELL * (MINE_ROWS as i32); // 360
pub const MINE_ORIGIN_X: i32 = 64; // 18 + (524 - 432) / 2
pub const MINE_ORIGIN_Y: i32 = 154; // 124 + (420 - 360) / 2

// Right Sidebar Cards (x = 558..870, w = 312)
pub const CARD_PRESETS_RECT: Rect = Rect::from_xywh(558, 74, 312, 112);
pub const METRIC_LABEL_RECT: Rect = Rect::from_xywh(566, 160, 296, 20);

pub const fn preset_btn_rect(idx: usize) -> Rect {
    let col = (idx % 3) as i32;
    let row = (idx / 3) as i32;
    let x = match col {
        0 => 566,
        1 => 666,
        _ => 766,
    };
    let w = if col == 2 { 96 } else { 94 };
    Rect::from_xywh(x, 100 + row * 30, w, 24)
}

pub const CARD_CURSOR_RECT: Rect = Rect::from_xywh(558, 192, 312, 106);
pub const DPAD_UP_RECT: Rect = Rect::from_xywh(606, 218, 36, 22);
pub const DPAD_LEFT_RECT: Rect = Rect::from_xywh(566, 244, 36, 22);
pub const DPAD_ACT_RECT: Rect = Rect::from_xywh(606, 244, 36, 22);
pub const DPAD_RIGHT_RECT: Rect = Rect::from_xywh(646, 244, 36, 22);
pub const DPAD_DOWN_RECT: Rect = Rect::from_xywh(606, 270, 36, 22);

pub const fn act_btn_rect(slot: usize) -> Rect {
    Rect::from_xywh(694, 218 + (slot as i32) * 26, 168, 22)
}

pub const CARD_DIGITS_RECT: Rect = Rect::from_xywh(558, 304, 312, 104);

/// Indices 0..8 map to digits `1..=9`; index 9 maps to `Erase`/`0`.
pub const fn digit_btn_rect(idx: usize) -> Rect {
    let col = (idx % 5) as i32;
    let row = (idx / 5) as i32;
    Rect::from_xywh(566 + col * 60, 332 + row * 36, 56, 28)
}

pub const CARD_IO_RECT: Rect = Rect::from_xywh(558, 414, 312, 138);
pub const CMD_INPUT_RECT: Rect = Rect::from_xywh(566, 422, 236, 24);
pub const CMD_RUN_RECT: Rect = Rect::from_xywh(808, 422, 54, 24);
pub const HINT_INFO_RECT: Rect = Rect::from_xywh(566, 452, 296, 18);
pub const SAVE_REC_RECT: Rect = Rect::from_xywh(724, 476, 68, 22);
pub const RESET_REC_RECT: Rect = Rect::from_xywh(798, 476, 64, 22);
pub const REC_LABEL_RECT: Rect = Rect::from_xywh(566, 504, 296, 18);
pub const FILE_LABEL_RECT: Rect = Rect::from_xywh(566, 526, 296, 18);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    GameTab(usize),
    Undo,
    Hint,
    Check,
    Reset,
    Save,
    Load,
    StageToggleA,
    StageToggleB,
    Board,
    Preset(usize),
    DpadUp,
    DpadLeft,
    DpadAct,
    DpadRight,
    DpadDown,
    ActionBtn(usize),
    DigitPad(usize),
    CmdInput,
    CmdRun,
    SaveRec,
    ResetRec,
}

pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    for i in 0..3 {
        if game_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::GameTab(i));
        }
    }
    if UNDO_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Undo);
    }
    if HINT_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Hint);
    }
    if CHECK_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Check);
    }
    if RESET_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Reset);
    }
    if SAVE_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Save);
    }
    if LOAD_BTN_RECT.contains_point(x, y) {
        return Some(UiTarget::Load);
    }
    if STAGE_TOGGLE_A_RECT.contains_point(x, y) {
        return Some(UiTarget::StageToggleA);
    }
    if STAGE_TOGGLE_B_RECT.contains_point(x, y) {
        return Some(UiTarget::StageToggleB);
    }
    if BOARD_RECT.contains_point(x, y) {
        return Some(UiTarget::Board);
    }
    for i in 0..6 {
        if preset_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::Preset(i));
        }
    }
    if DPAD_UP_RECT.contains_point(x, y) {
        return Some(UiTarget::DpadUp);
    }
    if DPAD_LEFT_RECT.contains_point(x, y) {
        return Some(UiTarget::DpadLeft);
    }
    if DPAD_ACT_RECT.contains_point(x, y) {
        return Some(UiTarget::DpadAct);
    }
    if DPAD_RIGHT_RECT.contains_point(x, y) {
        return Some(UiTarget::DpadRight);
    }
    if DPAD_DOWN_RECT.contains_point(x, y) {
        return Some(UiTarget::DpadDown);
    }
    for i in 0..3 {
        if act_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::ActionBtn(i));
        }
    }
    for i in 0..10 {
        if digit_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::DigitPad(i));
        }
    }
    if CMD_INPUT_RECT.contains_point(x, y) {
        return Some(UiTarget::CmdInput);
    }
    if CMD_RUN_RECT.contains_point(x, y) {
        return Some(UiTarget::CmdRun);
    }
    if SAVE_REC_RECT.contains_point(x, y) {
        return Some(UiTarget::SaveRec);
    }
    if RESET_REC_RECT.contains_point(x, y) {
        return Some(UiTarget::ResetRec);
    }
    None
}

pub fn screen_to_nono(x: i32, y: i32) -> Option<(usize, usize)> {
    let dx = x - NONO_GRID_X;
    let dy = y - NONO_GRID_Y;
    if dx < 0 || dy < 0 || dx >= NONO_GRID_W || dy >= NONO_GRID_W {
        return None;
    }
    let c = (dx / NONO_CELL) as usize;
    let r = (dy / NONO_CELL) as usize;
    if c < NONO_SIZE && r < NONO_SIZE {
        Some((c, r))
    } else {
        None
    }
}

pub fn screen_to_sudo(x: i32, y: i32) -> Option<(usize, usize)> {
    let dx = x - SUDO_ORIGIN_X;
    let dy = y - SUDO_ORIGIN_Y;
    if dx < 0 || dy < 0 || dx >= SUDO_GRID_W || dy >= SUDO_GRID_W {
        return None;
    }
    let c = (dx / SUDO_CELL) as usize;
    let r = (dy / SUDO_CELL) as usize;
    if c < SUDO_SIZE && r < SUDO_SIZE {
        Some((c, r))
    } else {
        None
    }
}

pub fn screen_to_mine(x: i32, y: i32) -> Option<(usize, usize)> {
    let dx = x - MINE_ORIGIN_X;
    let dy = y - MINE_ORIGIN_Y;
    if dx < 0 || dy < 0 || dx >= MINE_GRID_W || dy >= MINE_GRID_H {
        return None;
    }
    let c = (dx / MINE_CELL) as usize;
    let r = (dy / MINE_CELL) as usize;
    if c < MINE_COLS && r < MINE_ROWS {
        Some((c, r))
    } else {
        None
    }
}

pub fn screen_to_cell(kind: GameKind, x: i32, y: i32) -> Option<(usize, usize)> {
    match kind {
        GameKind::Nonogram => screen_to_nono(x, y),
        GameKind::Sudoku => screen_to_sudo(x, y),
        GameKind::Minesweeper => screen_to_mine(x, y),
    }
}
