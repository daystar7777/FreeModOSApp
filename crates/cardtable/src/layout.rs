//! Pure-integer deterministic layout & hit-testing for CardTable 4-in-1 (`880x580` at `(68, 46)`).
//! Every semantic and interactive rect is strictly in-bounds and pairwise non-overlapping.

use alloc::vec::Vec;
use gui_core::Rect;

use crate::cards::{Card, GameKind, PileRef};
use crate::freecell::{FC_CASCADES, FC_CELLS, FC_FOUNDATIONS};
use crate::klondike::{KL_COLS, KL_FOUNDATIONS};
use crate::spider::SP_COLS;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const TOPBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 38);
pub const TABLE_PANEL_RECT: Rect = Rect::from_xywh(10, 74, 606, 478);
pub const FELT_RECT: Rect = Rect::from_xywh(16, 104, 594, 412);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, 556, WIN_W, 24);

// Top bar controls (y: 37..65)
pub const fn game_tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(10, 37, 94, 28),
        1 => Rect::from_xywh(108, 37, 90, 28),
        2 => Rect::from_xywh(202, 37, 84, 28),
        _ => Rect::from_xywh(290, 37, 98, 28),
    }
}

pub const fn mode_btn_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(400, 37, 74, 28),
        _ => Rect::from_xywh(478, 37, 74, 28),
    }
}

pub const AUTO_BTN_RECT: Rect = Rect::from_xywh(564, 37, 70, 28);
pub const HINT_BTN_RECT: Rect = Rect::from_xywh(638, 37, 68, 28);
pub const UNDO_BTN_RECT: Rect = Rect::from_xywh(710, 37, 70, 28);
pub const NEW_BTN_RECT: Rect = Rect::from_xywh(784, 37, 86, 28);

// Felt header bar (inside TABLE_PANEL_RECT top strip)
pub const TABLE_BANNER_RECT: Rect = Rect::from_xywh(18, 78, 392, 22);
pub const TABLE_AUX1_RECT: Rect = Rect::from_xywh(416, 78, 92, 22);
pub const TABLE_AUX2_RECT: Rect = Rect::from_xywh(514, 78, 94, 22);

// Below-felt 10-slot quick action strip (y: 520..546)
pub const QUICK_STRIP_COUNT: usize = 10;

pub const fn quick_strip_rect(idx: usize) -> Rect {
    Rect::from_xywh(18 + (idx as i32) * 59, 520, 56, 26)
}

// ============================================================================
// Card Table Geometries (strictly inside FELT_RECT [16..610, 104..516])
// ============================================================================

// --- Game 1: Klondike (7 cols, card 76x100) ---
pub const KL_CARD_W: i32 = 76;
pub const KL_CARD_H: i32 = 100;

pub const fn kl_stock_rect() -> Rect {
    Rect::from_xywh(20, 112, KL_CARD_W, KL_CARD_H)
}

pub const fn kl_waste_rect() -> Rect {
    Rect::from_xywh(105, 112, 152, KL_CARD_H)
}

pub const fn kl_foundation_rect(fnd: usize) -> Rect {
    Rect::from_xywh(275 + (fnd as i32) * 85, 112, KL_CARD_W, KL_CARD_H)
}

pub const fn kl_col_rect(col: usize) -> Rect {
    Rect::from_xywh(20 + (col as i32) * 85, 222, KL_CARD_W, 288)
}

// --- Game 2: FreeCell (8 cascades, card 68x92) ---
pub const FC_CARD_W: i32 = 68;
pub const FC_CARD_H: i32 = 92;

pub const fn fc_cell_rect(cell: usize) -> Rect {
    Rect::from_xywh(20 + (cell as i32) * 74, 112, FC_CARD_W, FC_CARD_H)
}

pub const fn fc_foundation_rect(fnd: usize) -> Rect {
    Rect::from_xywh(316 + (fnd as i32) * 74, 112, FC_CARD_W, FC_CARD_H)
}

pub const fn fc_col_rect(col: usize) -> Rect {
    Rect::from_xywh(20 + (col as i32) * 74, 214, FC_CARD_W, 296)
}

// --- Game 3: Spider (10 columns, card 54x76) ---
pub const SP_CARD_W: i32 = 54;
pub const SP_CARD_H: i32 = 76;

pub const fn sp_stock_rect() -> Rect {
    Rect::from_xywh(20, 110, 126, SP_CARD_H)
}

pub const fn sp_runs_rect() -> Rect {
    Rect::from_xywh(156, 110, 449, SP_CARD_H)
}

pub const fn sp_col_rect(col: usize) -> Rect {
    Rect::from_xywh(20 + (col as i32) * 59, 194, SP_CARD_W, 316)
}

// --- Game 4: Blackjack AI ---
pub const BJ_CARD_W: i32 = 82;
pub const BJ_CARD_H: i32 = 112;
pub const BJ_DEALER_RECT: Rect = Rect::from_xywh(28, 114, 570, 124);
pub const BJ_POT_RECT: Rect = Rect::from_xywh(28, 244, 570, 58);
pub const BJ_PLAYER_RECT: Rect = Rect::from_xywh(28, 308, 570, 128);

pub const fn bj_action_rect(idx: usize) -> Rect {
    Rect::from_xywh(32 + (idx as i32) * 144, 456, 134, 42)
}

// ============================================================================
// Right Sidebar Cards (x: 622..870)
// ============================================================================

pub const CARD_HUD_RECT: Rect = Rect::from_xywh(622, 74, 248, 102);
pub const METRIC_1_RECT: Rect = Rect::from_xywh(630, 96, 112, 36);
pub const METRIC_2_RECT: Rect = Rect::from_xywh(750, 96, 112, 36);

pub const fn primary_act_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(630, 138, 74, 28),
        1 => Rect::from_xywh(709, 138, 74, 28),
        _ => Rect::from_xywh(788, 138, 74, 28),
    }
}

pub const CARD_MOVES_RECT: Rect = Rect::from_xywh(622, 182, 248, 152);
pub const SMART_HDR_RECT: Rect = Rect::from_xywh(630, 186, 232, 16);
pub const MAX_SMART_MOVES: usize = 10;

pub const fn smart_move_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(630 + col * 119, 204 + row * 25, 113, 21)
}

pub const CARD_IO_RECT: Rect = Rect::from_xywh(622, 340, 248, 126);
pub const LOG_HDR_RECT: Rect = Rect::from_xywh(630, 343, 232, 15);
pub const VISIBLE_LOG_ROWS: usize = 2;

pub const fn log_row_rect(idx: usize) -> Rect {
    Rect::from_xywh(630, 360 + (idx as i32) * 18, 232, 16)
}

pub const CMD_INPUT_RECT: Rect = Rect::from_xywh(630, 400, 174, 24);
pub const CMD_RUN_RECT: Rect = Rect::from_xywh(810, 400, 52, 24);
pub const SAVE_BTN_RECT: Rect = Rect::from_xywh(630, 432, 113, 26);
pub const LOAD_BTN_RECT: Rect = Rect::from_xywh(749, 432, 113, 26);

pub const CARD_STATS_RECT: Rect = Rect::from_xywh(622, 472, 248, 80);
pub const SAVE_STATS_RECT: Rect = Rect::from_xywh(738, 478, 58, 20);
pub const RESET_STATS_RECT: Rect = Rect::from_xywh(802, 478, 60, 20);
pub const STATS_LINE1_RECT: Rect = Rect::from_xywh(630, 502, 232, 20);
pub const STATS_LINE2_RECT: Rect = Rect::from_xywh(630, 524, 232, 20);

// ============================================================================
// Pure-Integer Dynamic Card Stack Positioning (shared by renderer & hit-test)
// ============================================================================

/// Compute exact top-Y offset for card `idx` in a vertical cascade so the stack
/// ALWAYS stays cleanly within `col_rect` regardless of how deep the column grows.
pub fn stack_card_rect(col_rect: Rect, card_h: i32, cards: &[Card], idx: usize) -> Rect {
    if cards.is_empty() || idx >= cards.len() {
        return Rect::from_xywh(col_rect.left, col_rect.top, col_rect.width(), card_h);
    }
    let avail = (col_rect.height() - card_h).max(0);
    let mut down_n: i32 = 0;
    let mut up_n: i32 = 0;
    for c in &cards[..cards.len() - 1] {
        if c.face_up {
            up_n += 1;
        } else {
            down_n += 1;
        }
    }
    let mut down_step: i32 = 10;
    let mut up_step: i32 = 22;
    let raw = down_n * down_step + up_n * up_step;
    if raw > avail && raw > 0 {
        // Pure-integer proportional compression while keeping face-up ranks legible
        down_step = ((down_step * avail) / raw).max(5);
        let rem = (avail - down_n * down_step).max(0);
        if up_n > 0 {
            up_step = (rem / up_n).clamp(11, 22);
        }
        // Final clamp if still slightly over
        if down_n * down_step + up_n * up_step > avail && down_n > 0 {
            let rem2 = (avail - up_n * up_step).max(0);
            down_step = (rem2 / down_n).max(3);
        }
    }
    let mut y = col_rect.top;
    for c in &cards[..idx] {
        y += if c.face_up { up_step } else { down_step };
    }
    let max_y = (col_rect.bottom - card_h).max(col_rect.top);
    Rect::from_xywh(col_rect.left, y.min(max_y), col_rect.width(), card_h)
}

/// Hit-test a vertical card cascade from topmost (last) card down to index 0.
pub fn hit_stack_card(
    col_rect: Rect,
    card_h: i32,
    cards: &[Card],
    px: i32,
    py: i32,
) -> Option<usize> {
    if !col_rect.contains_point(px, py) || cards.is_empty() {
        return None;
    }
    for idx in (0..cards.len()).rev() {
        let r = stack_card_rect(col_rect, card_h, cards, idx);
        if r.contains_point(px, py) {
            return Some(idx);
        }
    }
    None
}

/// Compute horizontal card rect for Blackjack dealer/player hand centered inside `zone`.
pub fn bj_hand_card_rect(zone: Rect, count: usize, idx: usize) -> Rect {
    let n = count.max(1) as i32;
    let step = if n <= 5 {
        BJ_CARD_W + 10
    } else {
        ((zone.width() - 24 - BJ_CARD_W) / (n - 1)).clamp(30, BJ_CARD_W + 10)
    };
    let total_w = BJ_CARD_W + (n - 1) * step;
    let start_x = zone.left + ((zone.width() - total_w) / 2).max(8);
    let y = zone.top + ((zone.height() - BJ_CARD_H) / 2).max(4);
    Rect::from_xywh(start_x + (idx as i32) * step, y, BJ_CARD_W, BJ_CARD_H)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    GameTab(usize),
    ModeBtn(usize),
    AutoBtn,
    HintBtn,
    UndoBtn,
    NewBtn,
    TableAux1,
    TableAux2,
    QuickStrip(usize),
    PrimaryAct(usize),
    SmartMove(usize),
    LogRow(usize),
    CmdInput,
    CmdRun,
    SaveGame,
    LoadGame,
    SaveStats,
    ResetStats,
    FeltPile(PileRef),
}

/// Hit-test all non-felt chrome/sidebar/quick-strip controls first, then active felt piles.
pub fn hit_chrome_ui(
    px: i32,
    py: i32,
    smart_count: usize,
    log_count: usize,
) -> Option<UiTarget> {
    for i in 0..4 {
        if game_tab_rect(i).contains_point(px, py) {
            return Some(UiTarget::GameTab(i));
        }
    }
    for i in 0..2 {
        if mode_btn_rect(i).contains_point(px, py) {
            return Some(UiTarget::ModeBtn(i));
        }
    }
    if AUTO_BTN_RECT.contains_point(px, py) { return Some(UiTarget::AutoBtn); }
    if HINT_BTN_RECT.contains_point(px, py) { return Some(UiTarget::HintBtn); }
    if UNDO_BTN_RECT.contains_point(px, py) { return Some(UiTarget::UndoBtn); }
    if NEW_BTN_RECT.contains_point(px, py) { return Some(UiTarget::NewBtn); }

    if TABLE_AUX1_RECT.contains_point(px, py) { return Some(UiTarget::TableAux1); }
    if TABLE_AUX2_RECT.contains_point(px, py) { return Some(UiTarget::TableAux2); }

    for i in 0..QUICK_STRIP_COUNT {
        if quick_strip_rect(i).contains_point(px, py) {
            return Some(UiTarget::QuickStrip(i));
        }
    }
    for i in 0..3 {
        if primary_act_rect(i).contains_point(px, py) {
            return Some(UiTarget::PrimaryAct(i));
        }
    }
    for i in 0..smart_count.min(MAX_SMART_MOVES) {
        if smart_move_rect(i).contains_point(px, py) {
            return Some(UiTarget::SmartMove(i));
        }
    }
    for i in 0..log_count.min(VISIBLE_LOG_ROWS) {
        if log_row_rect(i).contains_point(px, py) {
            return Some(UiTarget::LogRow(i));
        }
    }
    if CMD_INPUT_RECT.contains_point(px, py) { return Some(UiTarget::CmdInput); }
    if CMD_RUN_RECT.contains_point(px, py) { return Some(UiTarget::CmdRun); }
    if SAVE_BTN_RECT.contains_point(px, py) { return Some(UiTarget::SaveGame); }
    if LOAD_BTN_RECT.contains_point(px, py) { return Some(UiTarget::LoadGame); }
    if SAVE_STATS_RECT.contains_point(px, py) { return Some(UiTarget::SaveStats); }
    if RESET_STATS_RECT.contains_point(px, py) { return Some(UiTarget::ResetStats); }
    None
}

/// Hit-test exact card/pile on the active emerald felt surface.
pub fn hit_felt(
    game: GameKind,
    kl_cols: &[Vec<Card>; KL_COLS],
    fc_cols: &[Vec<Card>; FC_CASCADES],
    sp_cols: &[Vec<Card>; SP_COLS],
    px: i32,
    py: i32,
) -> Option<PileRef> {
    if !FELT_RECT.contains_point(px, py) {
        return None;
    }
    match game {
        GameKind::Klondike => {
            if kl_stock_rect().contains_point(px, py) {
                return Some(PileRef::Stock);
            }
            if kl_waste_rect().contains_point(px, py) {
                return Some(PileRef::Waste);
            }
            for f in 0..KL_FOUNDATIONS {
                if kl_foundation_rect(f).contains_point(px, py) {
                    return Some(PileRef::Foundation(f));
                }
            }
            for c in 0..KL_COLS {
                let cr = kl_col_rect(c);
                if cr.contains_point(px, py) {
                    if let Some(idx) = hit_stack_card(cr, KL_CARD_H, &kl_cols[c], px, py) {
                        return Some(PileRef::ColumnCard(c, idx));
                    }
                    return Some(PileRef::Column(c));
                }
            }
            None
        }
        GameKind::FreeCell => {
            for cell in 0..FC_CELLS {
                if fc_cell_rect(cell).contains_point(px, py) {
                    return Some(PileRef::FreeCell(cell));
                }
            }
            for f in 0..FC_FOUNDATIONS {
                if fc_foundation_rect(f).contains_point(px, py) {
                    return Some(PileRef::Foundation(f));
                }
            }
            for c in 0..FC_CASCADES {
                let cr = fc_col_rect(c);
                if cr.contains_point(px, py) {
                    if let Some(idx) = hit_stack_card(cr, FC_CARD_H, &fc_cols[c], px, py) {
                        return Some(PileRef::ColumnCard(c, idx));
                    }
                    return Some(PileRef::Column(c));
                }
            }
            None
        }
        GameKind::Spider => {
            if sp_stock_rect().contains_point(px, py) {
                return Some(PileRef::Stock);
            }
            for c in 0..SP_COLS {
                let cr = sp_col_rect(c);
                if cr.contains_point(px, py) {
                    if let Some(idx) = hit_stack_card(cr, SP_CARD_H, &sp_cols[c], px, py) {
                        return Some(PileRef::ColumnCard(c, idx));
                    }
                    return Some(PileRef::Column(c));
                }
            }
            None
        }
        GameKind::Blackjack => {
            for i in 0..4 {
                if bj_action_rect(i).contains_point(px, py) {
                    return Some(PileRef::BjAction(i));
                }
            }
            None
        }
    }
}
