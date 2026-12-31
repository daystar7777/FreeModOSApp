//! LogicGrid 3-in-1 — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//!
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, crisp geometric dark-glass puzzle studio aesthetic using
//! `desktop_theme().palette()`, strict `uitk::fonts::text_width` measurement & truncation
//! (ZERO text overflow/clipping), and full OS-Native Semantic UI (`app-semantic`).

use alloc::{boxed::Box, format, string::String};
use app_semantic::{
    dispatch_semantic_act_logged, LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL,
};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK,
    VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, LogicGridDoc};
use crate::layout::{
    self, UiTarget, BOARD_RECT, CARD_CURSOR_RECT, CARD_DIGITS_RECT, CARD_IO_RECT,
    CARD_PRESETS_RECT, CHECK_BTN_RECT, CMD_INPUT_RECT, CMD_RUN_RECT, DPAD_ACT_RECT,
    DPAD_DOWN_RECT, DPAD_LEFT_RECT, DPAD_RIGHT_RECT, DPAD_UP_RECT, FILE_LABEL_RECT, HINT_BTN_RECT,
    HINT_INFO_RECT, LOAD_BTN_RECT, METRIC_LABEL_RECT, MINE_CELL, MINE_GRID_H, MINE_GRID_W,
    MINE_ORIGIN_X, MINE_ORIGIN_Y, NONO_CELL, NONO_CLUE_H, NONO_CLUE_W, NONO_FRAME_X, NONO_FRAME_Y,
    NONO_GRID_W, NONO_GRID_X, NONO_GRID_Y, NONO_PREVIEW_RECT, PROGRESS_BAR_RECT, REC_LABEL_RECT,
    RESET_BTN_RECT, RESET_REC_RECT, SAVE_BTN_RECT, SAVE_REC_RECT, STAGE_BANNER_RECT, STAGE_RECT,
    STAGE_TOGGLE_A_RECT, STAGE_TOGGLE_B_RECT, STATUS_RECT, SUDO_CELL, SUDO_GRID_W, SUDO_ORIGIN_X,
    SUDO_ORIGIN_Y, TOPBAR_RECT, UNDO_BTN_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::minesweeper::{CellCover, MineDensity, MinesweeperGame, MINE_COLS, MINE_ROWS};
use crate::nonogram::{NonoCell, NONO_PRESETS, NONO_SIZE};
use crate::semantic::{
    self, NID_ACT_BASE, NID_BOARD, NID_CHECK, NID_CMD_INPUT, NID_CMD_RUN, NID_DIGIT_BASE,
    NID_DPAD_ACT, NID_DPAD_DOWN, NID_DPAD_LEFT, NID_DPAD_RIGHT, NID_DPAD_UP, NID_HINT, NID_LOAD,
    NID_PRESET_BASE, NID_RESET, NID_RESET_REC, NID_SAVE, NID_SAVE_REC, NID_STAGE_TOGGLE_A,
    NID_STAGE_TOGGLE_B, NID_TAB_BASE, NID_UNDO,
};
use crate::sudoku::{SudokuDiff, SUDO_SIZE};
use crate::types::{FocusField, GameKind, PuzzleOutcome, SESSION_PATH};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Crisp semantic puzzle accents (dark-glass high contrast)
const COL_EMERALD: Color = Color::rgb(52, 211, 153);
const COL_EMERALD_BG: Color = Color::rgb(16, 72, 56);
const COL_COBALT: Color = Color::rgb(59, 130, 246);
const COL_COBALT_HI: Color = Color::rgb(96, 165, 250);
const COL_COBALT_BORDER: Color = Color::rgb(37, 99, 235);
const COL_AMBER: Color = Color::rgb(251, 191, 36);
const COL_CORAL: Color = Color::rgb(248, 113, 113);
const COL_CORAL_BG: Color = Color::rgb(92, 26, 32);
const COL_FLAG_RED: Color = Color::rgb(239, 68, 68);

/// 5x7 crisp bitmap glyphs for Sudoku pencil-mark candidate mini-digits `1..=9` (pure integer).
const MINI_DIGITS: [[u8; 7]; 9] = [
    // 1
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    // 2
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
    // 3
    [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
    // 4
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
    // 5
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
    // 6
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    // 7
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
    // 8
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    // 9
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
];

fn draw_mini_digit(surf: &mut SurfaceMut<'_>, x: i32, y: i32, d: u8, color: Color, clip: Rect) {
    if !(1..=9).contains(&d) {
        return;
    }
    let rows = &MINI_DIGITS[(d - 1) as usize];
    let bounds = surf.bounds().intersect(clip);
    for (ry, &bits) in rows.iter().enumerate() {
        let py = y + ry as i32;
        if py < bounds.top || py >= bounds.bottom {
            continue;
        }
        for rx in 0..5 {
            if (bits & (1u8 << (4 - rx))) != 0 {
                let px = x + rx as i32;
                if px >= bounds.left && px < bounds.right {
                    surf.put_rgb(px, py, color);
                }
            }
        }
    }
}

/// Measure text with `uitk::fonts::text_width` and truncate cleanly with `..` so it NEVER overflows `max_w`.
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let dots = "..";
    let dots_w = fonts::text_width(weight, px, dots);
    if dots_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if fonts::text_width(weight, px, &probe) + dots_w > max_w {
            break;
        }
        out.push(ch);
    }
    out.push_str(dots);
    out
}

/// Draw a crisp 2px-thick `×` cross mark centered inside `rect`.
fn draw_cross_mark(surf: &mut SurfaceMut<'_>, rect: Rect, pad: i32, color: Color) {
    let x0 = rect.left + pad;
    let y0 = rect.top + pad;
    let x1 = rect.right - 1 - pad;
    let y1 = rect.bottom - 1 - pad;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let span = (x1 - x0).min(y1 - y0);
    let bounds = surf.bounds().intersect(rect);
    for i in 0..=span {
        let ax = x0 + i;
        let ay = y0 + i;
        let bx = x1 - i;
        let by = y0 + i;
        for dy in 0..=1 {
            for dx in 0..=1 {
                let p1x = ax + dx;
                let p1y = ay + dy;
                if p1x >= bounds.left && p1x < bounds.right && p1y >= bounds.top && p1y < bounds.bottom {
                    surf.put_rgb(p1x, p1y, color);
                }
                let p2x = bx - dx;
                let p2y = by + dy;
                if p2x >= bounds.left && p2x < bounds.right && p2y >= bounds.top && p2y < bounds.bottom {
                    surf.put_rgb(p2x, p2y, color);
                }
            }
        }
    }
}

/// Draw a crisp geometric flag icon inside a Minesweeper tile.
fn draw_flag_icon(surf: &mut SurfaceMut<'_>, rect: Rect, bad: bool) {
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    let mast_x = cx - 2;
    // Pedestal base
    surf.fill_rect(Rect::from_xywh(cx - 7, cy + 7, 14, 3), Color::rgb(203, 213, 225));
    surf.fill_rect(Rect::from_xywh(cx - 5, cy + 5, 10, 2), Color::rgb(148, 163, 184));
    // Mast pole
    surf.fill_rect(Rect::from_xywh(mast_x, cy - 9, 2, 15), Color::rgb(226, 232, 240));
    // Triangular red pennant
    let pennant_col = if bad { COL_AMBER } else { COL_FLAG_RED };
    for row in 0..9 {
        let len = if row <= 4 { row * 2 + 2 } else { (8 - row) * 2 + 2 };
        surf.fill_rect(
            Rect::from_xywh(mast_x + 2, cy - 9 + row, len.min(11), 1),
            pennant_col,
        );
    }
    if bad {
        draw_cross_mark(surf, rect, 5, Color::rgb(255, 80, 80));
    }
}

/// Draw a crisp geometric spiky mine icon inside a Minesweeper tile.
fn draw_mine_icon(surf: &mut SurfaceMut<'_>, rect: Rect, exploded: bool) {
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    let body = if exploded {
        Color::rgb(30, 12, 16)
    } else {
        Color::rgb(226, 232, 240)
    };
    let spike = if exploded {
        Color::rgb(55, 16, 20)
    } else {
        Color::rgb(148, 163, 184)
    };
    // Horizontal & vertical spikes
    surf.fill_rect(Rect::from_xywh(cx - 10, cy - 1, 21, 3), spike);
    surf.fill_rect(Rect::from_xywh(cx - 1, cy - 10, 3, 21), spike);
    // Diagonal spikes
    for d in -7..=7 {
        surf.fill_rect(Rect::from_xywh(cx + d - 1, cy + d - 1, 2, 2), spike);
        surf.fill_rect(Rect::from_xywh(cx + d - 1, cy - d - 1, 2, 2), spike);
    }
    // Core sphere
    surf.fill_circle(cx, cy, 7, body, rect);
    // Specular glint dot
    surf.fill_rect(Rect::from_xywh(cx - 3, cy - 3, 3, 3), Color::rgb(255, 255, 255));
}

pub struct App {
    doc: LogicGridDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_cell: Option<(usize, usize)>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let fs = NativeFs::new();
        let mut doc = LogicGridDoc::new();
        doc.load_records(&fs);
        Self {
            doc,
            fs,
            font: Font8x16::embedded(),
            hover: None,
            hover_cell: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "logicgrid",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn draw_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        let fitted = fit_text(weight, px, text, max_w);
        if !fitted.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, clip);
        }
    }

    fn draw_centered_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        rect: Rect,
        text: &str,
        color: Color,
    ) {
        let max_w = (rect.width() - 6).max(4);
        let fitted = fit_text(weight, px, text, max_w);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let line_h = (px as i32).max(FONT_H);
        let ty = rect.top + (rect.height() - line_h) / 2;
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &fitted, color, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        emerald: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            if emerald {
                COL_EMERALD_BG
            } else {
                c(p.selection)
            }
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active {
            if emerald {
                COL_EMERALD
            } else {
                c(p.accent)
            }
        } else if hovered && enabled {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            if emerald {
                COL_EMERALD
            } else {
                c(p.on_selection)
            }
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let weight = if active { Weight::Bold } else { Weight::Regular };
        self.draw_centered_text_fit(surf, weight, 12, rect, label, ink);
    }

    fn draw_card_bg(&self, surf: &mut SurfaceMut<'_>, rect: Rect, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(rect, 7, c(p.surface));
        surf.draw_rounded_outline(rect, 7, c(p.line));
    }

    // =========================================================================
    // Event Handling
    // =========================================================================

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::GameTab(i) => {
                let kind = GameKind::from_index(i);
                self.doc.switch_game(kind);
                self.doc
                    .sem_log
                    .log_human(ts, NID_TAB_BASE + i as u32, "tab", kind.title(), "");
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, NID_UNDO, "click", "Undo", "");
            }
            UiTarget::Hint => {
                self.doc.apply_hint(&mut self.fs);
                self.doc.sem_log.log_human(ts, NID_HINT, "click", "Hint", "");
            }
            UiTarget::Check => {
                self.doc.verify_board();
                self.doc.sem_log.log_human(ts, NID_CHECK, "click", "Verify", "");
            }
            UiTarget::Reset => {
                self.doc.reset_active();
                self.doc.sem_log.log_human(ts, NID_RESET, "click", "Reset", "");
            }
            UiTarget::Save => {
                self.doc.sem_log.log_human(ts, NID_SAVE, "click", "Save", "");
                if let Err(e) = self.doc.save_session(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::Load => {
                self.doc.sem_log.log_human(ts, NID_LOAD, "click", "Load", "");
                if let Err(e) = self.doc.load_session(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::StageToggleA => {
                self.doc.toggle_stage_a();
                self.doc
                    .sem_log
                    .log_human(ts, NID_STAGE_TOGGLE_A, "toggle", "StageToggleA", "");
            }
            UiTarget::StageToggleB => {
                self.doc.trigger_stage_b(&mut self.fs);
                self.doc
                    .sem_log
                    .log_human(ts, NID_STAGE_TOGGLE_B, "click", "StageToggleB", "");
            }
            UiTarget::Preset(i) => {
                self.doc.trigger_preset_slot(i, &mut self.fs);
                self.doc.sem_log.log_human(
                    ts,
                    NID_PRESET_BASE + i as u32,
                    "preset",
                    self.doc.active_game.tab_label(),
                    &format!("slot={}", i),
                );
            }
            UiTarget::DpadUp => {
                self.doc.move_cursor(0, -1);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DPAD_UP, "cursor", "up", &format!("({c},{r})"));
            }
            UiTarget::DpadLeft => {
                self.doc.move_cursor(-1, 0);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DPAD_LEFT, "cursor", "left", &format!("({c},{r})"));
            }
            UiTarget::DpadAct => {
                self.doc.act_on_cursor(false, &mut self.fs);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DPAD_ACT, "board.act", "cursor", &format!("({c},{r})"));
            }
            UiTarget::DpadRight => {
                self.doc.move_cursor(1, 0);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DPAD_RIGHT, "cursor", "right", &format!("({c},{r})"));
            }
            UiTarget::DpadDown => {
                self.doc.move_cursor(0, 1);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DPAD_DOWN, "cursor", "down", &format!("({c},{r})"));
            }
            UiTarget::ActionBtn(slot) => {
                self.doc.trigger_card2_action(slot, &mut self.fs);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ACT_BASE + slot as u32,
                    "board.action",
                    self.doc.active_game.tab_label(),
                    &format!("slot={}", slot),
                );
            }
            UiTarget::DigitPad(idx) => {
                let d = if idx < 9 { (idx + 1) as u8 } else { 0 };
                self.doc.press_digit_pad(d, &mut self.fs);
                self.doc.sem_log.log_human(
                    ts,
                    NID_DIGIT_BASE + idx as u32,
                    "digit",
                    "Digit Pad",
                    &format!("{}", d),
                );
            }
            UiTarget::CmdInput => {
                self.doc.focus = FocusField::CommandInput;
                self.doc
                    .sem_log
                    .log_human(ts, NID_CMD_INPUT, "focus", "Move Command", "");
                self.doc.status = String::from(
                    "Type command (fill 3 4 | mark 3 4 | set 0 1 7 | reveal 5 5 | flag 2 3) + Enter",
                );
            }
            UiTarget::CmdRun => {
                let cmd = self.doc.command_input.clone();
                if cmd.trim().is_empty() {
                    self.doc.apply_hint(&mut self.fs);
                    self.doc.sem_log.log_human(ts, NID_CMD_RUN, "click", "Hint", "");
                } else {
                    self.doc
                        .sem_log
                        .log_cmd(ts, LogActor::Human, 0, "cmd.run", "Move Command", &cmd);
                    match self.doc.exec_command(&cmd, &mut self.fs) {
                        Ok(_) => self.doc.command_input.clear(),
                        Err(e) => {
                            self.doc.sem_log.log_error(ts, NID_CMD_RUN, "cmd.err", &cmd, &e);
                            self.doc.status = format!("Cmd error: {e}");
                        }
                    }
                }
                self.doc.focus = FocusField::None;
            }
            UiTarget::SaveRec => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_SAVE_REC, "click", "Save Records", "");
                self.doc.save_records(&mut self.fs);
            }
            UiTarget::ResetRec => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_RESET_REC, "click", "Reset Records", "");
                self.doc.reset_records(&mut self.fs);
            }
            UiTarget::Board => {}
        }
    }

    fn handle_board_pointer_down(&mut self, x: i32, y: i32, secondary: bool) -> bool {
        self.doc.focus = FocusField::None;
        let Some((bc, br)) = layout::screen_to_cell(self.doc.active_game, x, y) else {
            return false;
        };
        let ts = now_ms();
        match self.doc.active_game {
            GameKind::Nonogram => {
                let changed = self.doc.begin_nono_click(bc, br, secondary, &mut self.fs);
                if changed {
                    self.doc.sem_log.log_human(
                        ts,
                        NID_BOARD,
                        if secondary { "nono.mark" } else { "nono.fill" },
                        "Nonogram Board",
                        &format!("({bc},{br})"),
                    );
                }
                changed
            }
            GameKind::Sudoku => {
                self.doc.set_cursor(bc, br);
                if secondary {
                    self.doc.sudo_erase(bc, br);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_BOARD,
                        "sudo.erase",
                        "Sudoku Board",
                        &format!("({bc},{br})"),
                    );
                } else {
                    let v = self.doc.sudo.value(bc, br);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_BOARD,
                        "sudo.select",
                        "Sudoku Board",
                        &format!("({bc},{br})"),
                    );
                    self.doc.status = if v != 0 {
                        format!("Selected Sudoku ({bc},{br}) = {v}")
                    } else {
                        format!("Selected Sudoku ({bc},{br}) — type 1-9 or click Digit Pad")
                    };
                }
                true
            }
            GameKind::Minesweeper => {
                if secondary || self.doc.mines.flag_mode {
                    let changed = self.doc.mines_flag(bc, br);
                    if changed {
                        self.doc.sem_log.log_human(
                            ts,
                            NID_BOARD,
                            "mines.flag",
                            "Minesweeper Board",
                            &format!("({bc},{br})"),
                        );
                    }
                    changed
                } else {
                    let changed = self.doc.mines_reveal(bc, br, &mut self.fs);
                    if changed {
                        self.doc.sem_log.log_human(
                            ts,
                            NID_BOARD,
                            "mines.reveal",
                            "Minesweeper Board",
                            &format!("({bc},{br})"),
                        );
                    }
                    changed
                }
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        if self.doc.focus == FocusField::CommandInput && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    let cmd = self.doc.command_input.clone();
                    if !cmd.trim().is_empty() {
                        self.doc
                            .sem_log
                            .log_cmd(ts, LogActor::Human, 0, "cmd.enter", "Move Command", &cmd);
                        match self.doc.exec_command(&cmd, &mut self.fs) {
                            Ok(_) => self.doc.command_input.clear(),
                            Err(e) => {
                                self.doc
                                    .sem_log
                                    .log_error(ts, NID_CMD_INPUT, "cmd.err", &cmd, &e);
                                self.doc.status = format!("Cmd error: {e}");
                            }
                        }
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    self.doc.command_input.pop();
                    return true;
                }
                _ => {
                    if let Some(ch) = vk_to_ascii(vk, mods) {
                        if (0x20..0x7F).contains(&(ch as u32)) && self.doc.command_input.len() < 48 {
                            self.doc.command_input.push(ch as char);
                            return true;
                        }
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(ch) = vk_to_ascii(vk, mods) {
                match (ch as char).to_ascii_lowercase() {
                    'z' => {
                        self.doc
                            .sem_log
                            .log_human(ts, NID_UNDO, "shortcut", "Ctrl+Z", "undo");
                        return self.doc.undo();
                    }
                    's' => {
                        self.doc
                            .sem_log
                            .log_human(ts, NID_SAVE, "shortcut", "Ctrl+S", "save");
                        if let Err(e) = self.doc.save_session(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        return true;
                    }
                    'o' => {
                        self.doc
                            .sem_log
                            .log_human(ts, NID_LOAD, "shortcut", "Ctrl+O", "load");
                        if let Err(e) = self.doc.load_session(&self.fs) {
                            self.doc.status = format!("Load failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
        }

        match vk {
            VK_UP => {
                self.doc.move_cursor(0, -1);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_BOARD, "key.cursor", "up", &format!("({c},{r})"));
                return true;
            }
            VK_DOWN => {
                self.doc.move_cursor(0, 1);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_BOARD, "key.cursor", "down", &format!("({c},{r})"));
                return true;
            }
            VK_LEFT => {
                self.doc.move_cursor(-1, 0);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_BOARD, "key.cursor", "left", &format!("({c},{r})"));
                return true;
            }
            VK_RIGHT => {
                self.doc.move_cursor(1, 0);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_BOARD, "key.cursor", "right", &format!("({c},{r})"));
                return true;
            }
            VK_SPACE | VK_RETURN => {
                self.doc.act_on_cursor(false, &mut self.fs);
                let (c, r) = self.doc.cursor();
                self.doc
                    .sem_log
                    .log_human(ts, NID_BOARD, "key.act", "cursor", &format!("({c},{r})"));
                return true;
            }
            VK_BACK | VK_DELETE => {
                self.doc.press_digit_pad(0, &mut self.fs);
                self.doc
                    .sem_log
                    .log_human(ts, NID_BOARD, "key.erase", "cursor", "");
                return true;
            }
            VK_ESCAPE => {
                self.doc.focus = FocusField::None;
                return true;
            }
            _ => {}
        }

        if let Some(ch) = vk_to_ascii(vk, mods) {
            let c_low = (ch as char).to_ascii_lowercase();
            if self.doc.active_game == GameKind::Sudoku && ('1'..='9').contains(&c_low) {
                let d = (c_low as u8) - b'0';
                self.doc.press_digit_pad(d, &mut self.fs);
                self.doc.sem_log.log_human(
                    ts,
                    NID_BOARD,
                    "key.digit",
                    "Sudoku Board",
                    &format!("{}", d),
                );
                return true;
            }
            if self.doc.active_game == GameKind::Sudoku && c_low == '0' {
                self.doc.press_digit_pad(0, &mut self.fs);
                self.doc
                    .sem_log
                    .log_human(ts, NID_BOARD, "key.erase", "Sudoku Board", "0");
                return true;
            }
            match c_low {
                'h' => {
                    self.doc.apply_hint(&mut self.fs);
                    self.doc
                        .sem_log
                        .log_human(ts, NID_HINT, "shortcut", "H", "hint");
                    return true;
                }
                'v' => {
                    self.doc.verify_board();
                    self.doc
                        .sem_log
                        .log_human(ts, NID_CHECK, "shortcut", "V", "verify");
                    return true;
                }
                'u' => {
                    self.doc.undo();
                    self.doc
                        .sem_log
                        .log_human(ts, NID_UNDO, "shortcut", "U", "undo");
                    return true;
                }
                'r' => {
                    self.doc.reset_active();
                    self.doc
                        .sem_log
                        .log_human(ts, NID_RESET, "shortcut", "R", "reset");
                    return true;
                }
                'n' => {
                    if self.doc.active_game == GameKind::Sudoku {
                        self.doc.toggle_stage_a();
                        self.doc.sem_log.log_human(
                            ts,
                            NID_STAGE_TOGGLE_A,
                            "shortcut",
                            "N",
                            "notes",
                        );
                        return true;
                    }
                }
                'a' => {
                    if self.doc.active_game == GameKind::Sudoku {
                        self.doc.sudo_auto_notes();
                        self.doc.sem_log.log_human(
                            ts,
                            NID_STAGE_TOGGLE_B,
                            "shortcut",
                            "A",
                            "autonotes",
                        );
                        return true;
                    }
                }
                'x' => {
                    if self.doc.active_game == GameKind::Nonogram {
                        let (cc, cr) = self.doc.cursor();
                        self.doc.begin_nono_click(cc, cr, true, &mut self.fs);
                        self.doc.end_drag();
                        self.doc.sem_log.log_human(
                            ts,
                            NID_BOARD,
                            "shortcut",
                            "X",
                            &format!("({cc},{cr})"),
                        );
                        return true;
                    }
                }
                'e' => {
                    if self.doc.active_game == GameKind::Nonogram {
                        self.doc.toggle_nono_custom_edit();
                        self.doc.sem_log.log_human(
                            ts,
                            NID_STAGE_TOGGLE_B,
                            "shortcut",
                            "E",
                            "custom_edit",
                        );
                        return true;
                    }
                }
                'f' => {
                    if self.doc.active_game == GameKind::Minesweeper {
                        let (cc, cr) = self.doc.cursor();
                        self.doc.mines_flag(cc, cr);
                        self.doc.sem_log.log_human(
                            ts,
                            NID_BOARD,
                            "shortcut",
                            "F",
                            &format!("({cc},{cr})"),
                        );
                        return true;
                    }
                }
                'c' => {
                    if self.doc.active_game == GameKind::Minesweeper {
                        let (cc, cr) = self.doc.cursor();
                        self.doc.mines_chord(cc, cr, &mut self.fs);
                        self.doc.sem_log.log_human(
                            ts,
                            NID_BOARD,
                            "shortcut",
                            "C",
                            &format!("({cc},{cr})"),
                        );
                        return true;
                    }
                }
                '/' => {
                    self.doc.focus = FocusField::CommandInput;
                    self.doc
                        .sem_log
                        .log_human(ts, NID_CMD_INPUT, "shortcut", "/", "focus_cmd");
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y) {
            Some(UiTarget::CmdInput) => CURSOR_IBEAM,
            Some(UiTarget::Board) => {
                if layout::screen_to_cell(self.doc.active_game, x, y).is_some() {
                    CURSOR_HAND
                } else {
                    CURSOR_ARROW
                }
            }
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // =========================================================================
    // Drawing
    // =========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let p = *desktop_theme().palette();
        let mut surf = client.surface_mut(win);

        widgets::draw_window_frame(&mut surf, &self.font, "LogicGrid 3-in-1", win.active, true);
        surf.fill_rect(
            Rect::new(0, layout::TITLEBAR_H, WIN_W, WIN_H),
            c(p.inset),
        );

        self.draw_topbar(&mut surf, &p);
        self.draw_stage(&mut surf, &p);
        self.draw_presets_card(&mut surf, &p);
        self.draw_cursor_card(&mut surf, &p);
        self.draw_digits_card(&mut surf, &p);
        self.draw_io_card(&mut surf, &p);
        self.draw_status_bar(&mut surf, &p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_topbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOPBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOPBAR_RECT.bottom - 1, WIN_W, TOPBAR_RECT.bottom),
            c(p.line),
        );
        for (i, kind) in GameKind::ALL.iter().copied().enumerate() {
            let r = layout::game_tab_rect(i);
            let active = self.doc.active_game == kind;
            let hov = self.hover == Some(UiTarget::GameTab(i));
            self.draw_pill(surf, r, kind.tab_label(), active, true, hov, false, p);
        }
        self.draw_pill(
            surf,
            UNDO_BTN_RECT,
            "Undo",
            false,
            self.doc.can_undo(),
            self.hover == Some(UiTarget::Undo),
            false,
            p,
        );
        self.draw_pill(
            surf,
            HINT_BTN_RECT,
            "Hint",
            false,
            !self.doc.active_outcome().is_finished(),
            self.hover == Some(UiTarget::Hint),
            true,
            p,
        );
        self.draw_pill(
            surf,
            CHECK_BTN_RECT,
            "Verify",
            false,
            true,
            self.hover == Some(UiTarget::Check),
            false,
            p,
        );
        self.draw_pill(
            surf,
            RESET_BTN_RECT,
            "Reset",
            false,
            true,
            self.hover == Some(UiTarget::Reset),
            false,
            p,
        );
        self.draw_pill(
            surf,
            SAVE_BTN_RECT,
            "Save",
            false,
            true,
            self.hover == Some(UiTarget::Save),
            false,
            p,
        );
        self.draw_pill(
            surf,
            LOAD_BTN_RECT,
            "Load",
            false,
            true,
            self.hover == Some(UiTarget::Load),
            false,
            p,
        );
    }

    fn draw_stage(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, STAGE_RECT, p);

        // Header banner
        let banner = self.doc.board_summary_value();
        let banner_col = match self.doc.active_outcome() {
            PuzzleOutcome::Won => COL_EMERALD,
            PuzzleOutcome::Lost => COL_CORAL,
            PuzzleOutcome::Playing => c(p.text),
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            14,
            STAGE_BANNER_RECT.left,
            STAGE_BANNER_RECT.top + 3,
            STAGE_BANNER_RECT.width(),
            &banner,
            banner_col,
            STAGE_BANNER_RECT,
        );

        // Stage Toggles A & B
        match self.doc.active_game {
            GameKind::Nonogram => {
                self.draw_pill(
                    surf,
                    STAGE_TOGGLE_A_RECT,
                    if self.doc.nono.mark_x_mode { "[x] Mark X" } else { "[ ] Mark X" },
                    self.doc.nono.mark_x_mode,
                    !self.doc.nono.editing_solution,
                    self.hover == Some(UiTarget::StageToggleA),
                    false,
                    p,
                );
                self.draw_pill(
                    surf,
                    STAGE_TOGGLE_B_RECT,
                    if self.doc.nono.editing_solution { "Play Custom" } else { "Custom Edit" },
                    self.doc.nono.editing_solution,
                    true,
                    self.hover == Some(UiTarget::StageToggleB),
                    true,
                    p,
                );
            }
            GameKind::Sudoku => {
                self.draw_pill(
                    surf,
                    STAGE_TOGGLE_A_RECT,
                    if self.doc.sudo.pencil_mode { "[x] Notes" } else { "[ ] Notes" },
                    self.doc.sudo.pencil_mode,
                    true,
                    self.hover == Some(UiTarget::StageToggleA),
                    true,
                    p,
                );
                self.draw_pill(
                    surf,
                    STAGE_TOGGLE_B_RECT,
                    "Auto-Notes",
                    false,
                    !self.doc.sudo.outcome.is_finished(),
                    self.hover == Some(UiTarget::StageToggleB),
                    false,
                    p,
                );
            }
            GameKind::Minesweeper => {
                self.draw_pill(
                    surf,
                    STAGE_TOGGLE_A_RECT,
                    if self.doc.mines.flag_mode { "[x] Flag" } else { "[ ] Flag" },
                    self.doc.mines.flag_mode,
                    true,
                    self.hover == Some(UiTarget::StageToggleA),
                    true,
                    p,
                );
                self.draw_pill(
                    surf,
                    STAGE_TOGGLE_B_RECT,
                    "Chord (C)",
                    false,
                    !self.doc.mines.outcome.is_finished(),
                    self.hover == Some(UiTarget::StageToggleB),
                    false,
                    p,
                );
            }
        }

        // Crisp Progress % Bar
        surf.fill_rounded_rect(PROGRESS_BAR_RECT, 4, c(p.inset));
        surf.draw_rounded_outline(PROGRESS_BAR_RECT, 4, c(p.line));
        let pct = self.doc.active_progress_pct().min(100) as i32;
        let fill_w = ((PROGRESS_BAR_RECT.width() - 2) * pct) / 100;
        if fill_w > 0 {
            let bar_col = match self.doc.active_outcome() {
                PuzzleOutcome::Won => COL_EMERALD,
                PuzzleOutcome::Lost => COL_CORAL,
                PuzzleOutcome::Playing => {
                    if self.doc.active_game == GameKind::Nonogram && self.doc.nono.editing_solution {
                        COL_AMBER
                    } else {
                        COL_COBALT
                    }
                }
            };
            surf.fill_rounded_rect(
                Rect::from_xywh(
                    PROGRESS_BAR_RECT.left + 1,
                    PROGRESS_BAR_RECT.top + 1,
                    fill_w,
                    PROGRESS_BAR_RECT.height() - 2,
                ),
                3,
                bar_col,
            );
        }

        // Primary Board Viewport
        surf.fill_rounded_rect(BOARD_RECT, 6, c(p.inset));
        surf.draw_rounded_outline(BOARD_RECT, 6, c(p.line));

        match self.doc.active_game {
            GameKind::Nonogram => self.draw_nonogram_board(surf, p),
            GameKind::Sudoku => self.draw_sudoku_board(surf, p),
            GameKind::Minesweeper => self.draw_minesweeper_board(surf, p),
        }
    }

    fn draw_nonogram_board(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let nono = &self.doc.nono;
        let won = nono.outcome == PuzzleOutcome::Won;
        let (cur_c, cur_r) = self.doc.cursor();

        // 1. Live Mini Pixel-Art Preview in Top-Left Corner (132x100)
        let preview_box = Rect::from_xywh(NONO_FRAME_X, NONO_FRAME_Y, NONO_CLUE_W - 4, NONO_CLUE_H - 4);
        surf.fill_rounded_rect(preview_box, 6, c(p.bar));
        surf.draw_rounded_outline(
            preview_box,
            6,
            if won {
                COL_EMERALD
            } else if nono.editing_solution {
                COL_AMBER
            } else {
                c(p.line)
            },
        );
        // 80x80 mini pixel grid (8px per cell)
        surf.fill_rect(NONO_PREVIEW_RECT, Color::rgb(10, 16, 26));
        for r in 0..NONO_SIZE {
            for col in 0..NONO_SIZE {
                let idx = r * NONO_SIZE + col;
                let filled = if nono.editing_solution {
                    nono.solution[idx]
                } else {
                    nono.grid[idx] == NonoCell::Filled
                };
                if filled {
                    let px_col = if won {
                        c(nono.colors[idx])
                    } else if nono.editing_solution {
                        COL_AMBER
                    } else {
                        COL_COBALT_HI
                    };
                    surf.fill_rect(
                        Rect::from_xywh(
                            NONO_PREVIEW_RECT.left + (col as i32) * 8,
                            NONO_PREVIEW_RECT.top + (r as i32) * 8,
                            8,
                            8,
                        ),
                        px_col,
                    );
                }
            }
        }
        surf.draw_rect_outline(NONO_PREVIEW_RECT, c(p.line), 1);

        let cap_rect = Rect::from_xywh(NONO_FRAME_X + 4, NONO_PREVIEW_RECT.bottom + 1, NONO_CLUE_W - 12, 14);
        let cap_text = if won {
            format!("{} 100%", NONO_PRESETS[nono.puzzle_idx].short_name)
        } else if nono.editing_solution {
            String::from("CUSTOM ART")
        } else {
            format!(
                "{} {}%",
                if nono.custom_mode { "Custom" } else { NONO_PRESETS[nono.puzzle_idx].short_name },
                nono.progress_pct()
            )
        };
        self.draw_centered_text_fit(
            surf,
            Weight::Bold,
            12,
            cap_rect,
            &cap_text,
            if won { COL_EMERALD } else { c(p.accent) },
        );

        // 2. Column Run-Length Clues (above grid)
        for col in 0..NONO_SIZE {
            let st = nono.col_status(col);
            let x = NONO_GRID_X + (col as i32) * NONO_CELL;
            let bg_rect = Rect::from_xywh(x + 1, NONO_FRAME_Y, NONO_CELL - 2, NONO_CLUE_H - 4);
            let bg = if st.line_satisfied {
                COL_EMERALD_BG
            } else if st.over_filled {
                COL_CORAL_BG
            } else if col == cur_c {
                c(p.raised)
            } else {
                c(p.bar)
            };
            surf.fill_rounded_rect(bg_rect, 4, bg);
            if st.line_satisfied {
                surf.draw_rounded_outline(bg_rect, 4, COL_EMERALD);
            }

            let count = st.runs.len() as i32;
            let step = if count >= 5 { 18 } else { 20 };
            let bottom_y = bg_rect.bottom - 3;
            for (k, run) in st.runs.iter().enumerate() {
                let from_bot = count - 1 - k as i32;
                let ry = bottom_y - (from_bot + 1) * step;
                let num_rect = Rect::from_xywh(bg_rect.left, ry, bg_rect.width(), step);
                let num_s = format!("{}", run.len);
                let col_ink = if run.satisfied {
                    COL_EMERALD
                } else if st.over_filled {
                    COL_CORAL
                } else {
                    c(p.text)
                };
                self.draw_centered_text_fit(surf, Weight::Bold, 12, num_rect, &num_s, col_ink);
            }
        }

        // 3. Row Run-Length Clues (left of grid)
        for r in 0..NONO_SIZE {
            let st = nono.row_status(r);
            let y = NONO_GRID_Y + (r as i32) * NONO_CELL;
            let bg_rect = Rect::from_xywh(NONO_FRAME_X, y + 1, NONO_CLUE_W - 4, NONO_CELL - 2);
            let bg = if st.line_satisfied {
                COL_EMERALD_BG
            } else if st.over_filled {
                COL_CORAL_BG
            } else if r == cur_r {
                c(p.raised)
            } else {
                c(p.bar)
            };
            surf.fill_rounded_rect(bg_rect, 4, bg);
            if st.line_satisfied {
                surf.draw_rounded_outline(bg_rect, 4, COL_EMERALD);
            }

            let count = st.runs.len() as i32;
            let slot_w = if count >= 5 { 22 } else { 24 };
            let right_x = bg_rect.right - 4;
            for (k, run) in st.runs.iter().enumerate() {
                let from_right = count - 1 - k as i32;
                let rx = right_x - (from_right + 1) * slot_w;
                let num_rect = Rect::from_xywh(rx, bg_rect.top, slot_w, bg_rect.height());
                let num_s = format!("{}", run.len);
                let col_ink = if run.satisfied {
                    COL_EMERALD
                } else if st.over_filled {
                    COL_CORAL
                } else {
                    c(p.text)
                };
                self.draw_centered_text_fit(surf, Weight::Bold, 12, num_rect, &num_s, col_ink);
            }
        }

        // 4. 10x10 Grid Cells
        let grid_outer = Rect::from_xywh(NONO_GRID_X, NONO_GRID_Y, NONO_GRID_W, NONO_GRID_W);
        surf.fill_rect(grid_outer, Color::rgb(13, 21, 33));

        for r in 0..NONO_SIZE {
            for col in 0..NONO_SIZE {
                let idx = r * NONO_SIZE + col;
                let cell_rect = Rect::from_xywh(
                    NONO_GRID_X + (col as i32) * NONO_CELL,
                    NONO_GRID_Y + (r as i32) * NONO_CELL,
                    NONO_CELL,
                    NONO_CELL,
                );
                let inner = Rect::from_xywh(
                    cell_rect.left + 2,
                    cell_rect.top + 2,
                    NONO_CELL - 4,
                    NONO_CELL - 4,
                );
                let is_cur = (col, r) == (cur_c, cur_r);
                let is_hov = self.hover_cell == Some((col, r));

                let base_bg = if nono.mistakes[idx] {
                    COL_CORAL_BG
                } else if is_hov {
                    c(p.raised)
                } else if (col / 5 + r / 5) % 2 == 0 {
                    Color::rgb(20, 31, 46)
                } else {
                    Color::rgb(16, 26, 40)
                };
                surf.fill_rect(cell_rect, base_bg);
                surf.draw_rect_outline(cell_rect, Color::rgb(42, 58, 78), 1);

                let cell_state = if nono.editing_solution {
                    if nono.solution[idx] {
                        NonoCell::Filled
                    } else {
                        NonoCell::Empty
                    }
                } else {
                    nono.grid[idx]
                };

                match cell_state {
                    NonoCell::Filled => {
                        let fill_c = if won {
                            c(nono.colors[idx])
                        } else if nono.editing_solution {
                            COL_AMBER
                        } else if nono.mistakes[idx] {
                            COL_CORAL
                        } else {
                            COL_COBALT
                        };
                        surf.fill_rounded_rect(inner, 3, fill_c);
                        if !won && !nono.mistakes[idx] && !nono.editing_solution {
                            surf.fill_rect(
                                Rect::from_xywh(inner.left + 2, inner.top + 1, inner.width() - 4, 2),
                                COL_COBALT_HI,
                            );
                            surf.draw_rounded_outline(inner, 3, COL_COBALT_BORDER);
                        }
                    }
                    NonoCell::Cross => {
                        let x_col = if nono.mistakes[idx] {
                            COL_CORAL
                        } else {
                            Color::rgb(112, 138, 168)
                        };
                        draw_cross_mark(surf, cell_rect, 7, x_col);
                    }
                    NonoCell::Empty => {}
                }

                if nono.hint_cell == Some((col, r)) {
                    surf.draw_rect_outline(cell_rect, COL_EMERALD, 2);
                } else if is_cur {
                    surf.draw_rect_outline(cell_rect, c(p.accent), 2);
                }
            }
        }

        // Bold 5x5 divider crosshairs & outer crisp border
        let mid_x = NONO_GRID_X + 5 * NONO_CELL;
        let mid_y = NONO_GRID_Y + 5 * NONO_CELL;
        surf.fill_rect(Rect::from_xywh(mid_x - 1, NONO_GRID_Y, 2, NONO_GRID_W), c(p.accent));
        surf.fill_rect(Rect::from_xywh(NONO_GRID_X, mid_y - 1, NONO_GRID_W, 2), c(p.accent));
        surf.draw_rect_outline(grid_outer, if won { COL_EMERALD } else { c(p.line) }, 2);
    }

    fn draw_sudoku_board(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let sudo = &self.doc.sudo;
        let conflicts = sudo.conflicts();
        let (cur_c, cur_r) = self.doc.cursor();
        let cur_val = sudo.value(cur_c, cur_r);
        let won = sudo.outcome == PuzzleOutcome::Won;

        // Coordinate labels 0..8 along top & left so direct commands (`set 0 1 7`) align cleanly
        for i in 0..SUDO_SIZE {
            let lbl = format!("{i}");
            let top_r = Rect::from_xywh(SUDO_ORIGIN_X + (i as i32) * SUDO_CELL, SUDO_ORIGIN_Y - 18, SUDO_CELL, 16);
            self.draw_centered_text_fit(surf, Weight::Regular, 12, top_r, &lbl, c(p.muted));
            let left_r = Rect::from_xywh(SUDO_ORIGIN_X - 22, SUDO_ORIGIN_Y + (i as i32) * SUDO_CELL, 18, SUDO_CELL);
            self.draw_centered_text_fit(surf, Weight::Regular, 12, left_r, &lbl, c(p.muted));
        }

        let outer = Rect::from_xywh(SUDO_ORIGIN_X, SUDO_ORIGIN_Y, SUDO_GRID_W, SUDO_GRID_W);
        surf.fill_rect(outer, c(p.bar));

        for r in 0..SUDO_SIZE {
            for col in 0..SUDO_SIZE {
                let idx = r * SUDO_SIZE + col;
                let cell_rect = Rect::from_xywh(
                    SUDO_ORIGIN_X + (col as i32) * SUDO_CELL,
                    SUDO_ORIGIN_Y + (r as i32) * SUDO_CELL,
                    SUDO_CELL,
                    SUDO_CELL,
                );
                let v = sudo.values[idx];
                let given = sudo.givens[idx] != 0;
                let is_cur = (col, r) == (cur_c, cur_r);
                let is_peer = col == cur_c || r == cur_r || (col / 3 == cur_c / 3 && r / 3 == cur_r / 3);
                let is_same_num = cur_val != 0 && v == cur_val;
                let is_bad = conflicts[idx] || sudo.check_wrong[idx];

                let bg = if is_bad {
                    COL_CORAL_BG
                } else if is_cur {
                    Color::rgb(38, 66, 102)
                } else if is_same_num {
                    Color::rgb(30, 52, 82)
                } else if is_peer {
                    Color::rgb(24, 38, 56)
                } else if given {
                    Color::rgb(20, 31, 46)
                } else {
                    Color::rgb(15, 24, 37)
                };
                surf.fill_rect(cell_rect, bg);
                surf.draw_rect_outline(cell_rect, Color::rgb(46, 62, 82), 1);

                if v != 0 {
                    let s = format!("{v}");
                    let ink = if is_bad {
                        COL_CORAL
                    } else if won {
                        COL_EMERALD
                    } else if given {
                        c(p.text)
                    } else {
                        COL_COBALT_HI
                    };
                    let w = if given { Weight::Bold } else { Weight::Bold };
                    self.draw_centered_text_fit(surf, w, 20, cell_rect, &s, ink);
                } else {
                    // Render 3x3 Pencil-Mark Candidate Notes!
                    let mask = sudo.notes[idx];
                    if mask != 0 {
                        for d in 1u8..=9 {
                            if (mask & (1u16 << d)) != 0 {
                                let sub_c = ((d - 1) % 3) as i32;
                                let sub_r = ((d - 1) / 3) as i32;
                                let nx = cell_rect.left + sub_c * 14 + 4;
                                let ny = cell_rect.top + sub_r * 14 + 3;
                                let note_col = if cur_val == d {
                                    COL_AMBER
                                } else {
                                    c(p.muted)
                                };
                                draw_mini_digit(surf, nx, ny, d, note_col, cell_rect);
                            }
                        }
                    }
                }

                if sudo.hint_cell == Some((col, r)) {
                    surf.draw_rect_outline(cell_rect, COL_EMERALD, 2);
                } else if is_cur {
                    surf.draw_rect_outline(cell_rect, c(p.accent), 2);
                }
            }
        }

        // Bold 3x3 box divider lines
        for k in 1..3 {
            let bx = SUDO_ORIGIN_X + k * 3 * SUDO_CELL;
            let by = SUDO_ORIGIN_Y + k * 3 * SUDO_CELL;
            surf.fill_rect(Rect::from_xywh(bx - 1, SUDO_ORIGIN_Y, 3, SUDO_GRID_W), c(p.accent));
            surf.fill_rect(Rect::from_xywh(SUDO_ORIGIN_X, by - 1, SUDO_GRID_W, 3), c(p.accent));
        }
        surf.draw_rect_outline(outer, if won { COL_EMERALD } else { c(p.accent) }, 2);
    }

    fn draw_minesweeper_board(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let m = &self.doc.mines;
        let (cur_c, cur_r) = self.doc.cursor();
        let won = m.outcome == PuzzleOutcome::Won;
        let lost = m.outcome == PuzzleOutcome::Lost;

        // Column coords 0..11 & Row coords 0..9
        for col in 0..MINE_COLS {
            let lbl = format!("{col}");
            let r = Rect::from_xywh(MINE_ORIGIN_X + (col as i32) * MINE_CELL, MINE_ORIGIN_Y - 19, MINE_CELL, 16);
            self.draw_centered_text_fit(surf, Weight::Regular, 12, r, &lbl, c(p.muted));
        }
        for row in 0..MINE_ROWS {
            let lbl = format!("{row}");
            let r = Rect::from_xywh(MINE_ORIGIN_X - 22, MINE_ORIGIN_Y + (row as i32) * MINE_CELL, 18, MINE_CELL);
            self.draw_centered_text_fit(surf, Weight::Regular, 12, r, &lbl, c(p.muted));
        }

        let outer = Rect::from_xywh(MINE_ORIGIN_X, MINE_ORIGIN_Y, MINE_GRID_W, MINE_GRID_H);
        surf.fill_rect(outer, Color::rgb(12, 19, 30));

        for row in 0..MINE_ROWS {
            for col in 0..MINE_COLS {
                let idx = MinesweeperGame::idx(col, row);
                let cell_rect = Rect::from_xywh(
                    MINE_ORIGIN_X + (col as i32) * MINE_CELL,
                    MINE_ORIGIN_Y + (row as i32) * MINE_CELL,
                    MINE_CELL,
                    MINE_CELL,
                );
                let is_cur = (col, row) == (cur_c, cur_r);
                let is_hov = self.hover_cell == Some((col, row));

                match m.cover[idx] {
                    CellCover::Hidden | CellCover::Flagged => {
                        let bg = if m.bad_flags[idx] {
                            COL_CORAL_BG
                        } else if is_hov {
                            Color::rgb(52, 74, 102)
                        } else {
                            c(p.raised)
                        };
                        surf.fill_rect(cell_rect, bg);
                        // Crisp beveled 3D dark-glass tile edges
                        surf.fill_rect(
                            Rect::from_xywh(cell_rect.left + 1, cell_rect.top + 1, MINE_CELL - 2, 2),
                            Color::rgb(72, 98, 130),
                        );
                        surf.fill_rect(
                            Rect::from_xywh(cell_rect.left + 1, cell_rect.top + 1, 2, MINE_CELL - 2),
                            Color::rgb(64, 88, 118),
                        );
                        surf.fill_rect(
                            Rect::from_xywh(cell_rect.left + 1, cell_rect.bottom - 2, MINE_CELL - 2, 2),
                            Color::rgb(16, 24, 36),
                        );
                        surf.draw_rect_outline(cell_rect, Color::rgb(28, 40, 56), 1);

                        if m.cover[idx] == CellCover::Flagged {
                            draw_flag_icon(surf, cell_rect, m.bad_flags[idx]);
                        }
                    }
                    CellCover::Revealed => {
                        let exploded = m.exploded_cell == Some((col, row));
                        let bg = if exploded {
                            Color::rgb(220, 56, 48)
                        } else if m.mines[idx] {
                            COL_CORAL_BG
                        } else {
                            Color::rgb(16, 25, 38)
                        };
                        surf.fill_rect(cell_rect, bg);
                        surf.draw_rect_outline(cell_rect, Color::rgb(36, 50, 68), 1);

                        if m.mines[idx] {
                            draw_mine_icon(surf, cell_rect, exploded);
                        } else {
                            let adj = m.adjacent[idx];
                            if adj > 0 {
                                let num_col = match adj {
                                    1 => Color::rgb(96, 165, 250),
                                    2 => COL_EMERALD,
                                    3 => COL_CORAL,
                                    4 => Color::rgb(167, 139, 250),
                                    5 => Color::rgb(251, 146, 60),
                                    6 => Color::rgb(34, 211, 238),
                                    7 => Color::rgb(244, 114, 182),
                                    _ => Color::rgb(203, 213, 225),
                                };
                                let s = format!("{adj}");
                                self.draw_centered_text_fit(surf, Weight::Bold, 16, cell_rect, &s, num_col);
                            }
                        }
                    }
                }

                if m.hint_cell == Some((col, row)) {
                    surf.draw_rect_outline(cell_rect, COL_EMERALD, 2);
                } else if is_cur {
                    surf.draw_rect_outline(cell_rect, c(p.accent), 2);
                }
            }
        }

        let border = if won {
            COL_EMERALD
        } else if lost {
            COL_CORAL
        } else {
            c(p.line)
        };
        surf.draw_rect_outline(outer, border, 2);
    }

    fn draw_presets_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_PRESETS_RECT, p);
        let hdr = match self.doc.active_game {
            GameKind::Nonogram => "Nonogram Puzzles (6 Curated)",
            GameKind::Sudoku => "Sudoku Difficulty & Notes",
            GameKind::Minesweeper => "Minesweeper Density & Tools",
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_PRESETS_RECT.left + 10,
            CARD_PRESETS_RECT.top + 6,
            292,
            hdr,
            c(p.text),
            CARD_PRESETS_RECT,
        );

        for i in 0..6 {
            let r = layout::preset_btn_rect(i);
            let hov = self.hover == Some(UiTarget::Preset(i));
            let (lbl, active, emerald) = match self.doc.active_game {
                GameKind::Nonogram => {
                    let solved = (self.doc.records.nonogram_mask & (1u32 << i)) != 0;
                    let name = if solved {
                        format!("* {}", NONO_PRESETS[i].short_name)
                    } else {
                        String::from(NONO_PRESETS[i].short_name)
                    };
                    let sel = !self.doc.nono.custom_mode && self.doc.nono.puzzle_idx == i;
                    (name, sel, solved && !sel)
                }
                GameKind::Sudoku => match i {
                    0..=2 => {
                        let d = SudokuDiff::from_index(i);
                        (String::from(d.label()), self.doc.sudo.diff == d, false)
                    }
                    3 => (String::from("Auto-Notes"), false, true),
                    4 => (String::from("Clr Notes"), false, false),
                    _ => (String::from("Restart"), false, false),
                },
                GameKind::Minesweeper => match i {
                    0..=2 => {
                        let d = MineDensity::from_index(i);
                        (String::from(d.label()), self.doc.mines.density == d, false)
                    }
                    3 => (String::from("Safe Hint"), false, true),
                    4 => (String::from("Chord"), false, false),
                    _ => (String::from("New Field"), false, false),
                },
            };
            self.draw_pill(surf, r, &lbl, active, true, hov, emerald, p);
        }

        let metric = self.doc.metric_summary();
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            METRIC_LABEL_RECT.left,
            METRIC_LABEL_RECT.top + 2,
            METRIC_LABEL_RECT.width(),
            &metric,
            c(p.muted),
            METRIC_LABEL_RECT,
        );
    }

    fn draw_cursor_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_CURSOR_RECT, p);
        let (cc, cr) = self.doc.cursor();
        let hdr = format!("Cursor Pad ({cc},{cr}) & Actions");
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_CURSOR_RECT.left + 10,
            CARD_CURSOR_RECT.top + 6,
            292,
            &hdr,
            c(p.text),
            CARD_CURSOR_RECT,
        );

        self.draw_pill(surf, DPAD_UP_RECT, "^", false, true, self.hover == Some(UiTarget::DpadUp), false, p);
        self.draw_pill(surf, DPAD_LEFT_RECT, "<", false, true, self.hover == Some(UiTarget::DpadLeft), false, p);
        self.draw_pill(surf, DPAD_ACT_RECT, "OK", true, true, self.hover == Some(UiTarget::DpadAct), false, p);
        self.draw_pill(surf, DPAD_RIGHT_RECT, ">", false, true, self.hover == Some(UiTarget::DpadRight), false, p);
        self.draw_pill(surf, DPAD_DOWN_RECT, "v", false, true, self.hover == Some(UiTarget::DpadDown), false, p);

        let act_labels: [&str; 3] = match self.doc.active_game {
            GameKind::Nonogram => ["Fill Cell (Space)", "Mark X (X)", "Clear Cell (Del)"],
            GameKind::Sudoku => ["Erase Cell (Del)", "Auto-Notes (A)", "Verify Board (V)"],
            GameKind::Minesweeper => ["Reveal Tile (Space)", "Toggle Flag (F)", "Chord Tile (C)"],
        };
        for (i, &lbl) in act_labels.iter().enumerate() {
            self.draw_pill(
                surf,
                layout::act_btn_rect(i),
                lbl,
                false,
                true,
                self.hover == Some(UiTarget::ActionBtn(i)),
                i == 0,
                p,
            );
        }
    }

    fn draw_digits_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_DIGITS_RECT, p);
        let hdr = match self.doc.active_game {
            GameKind::Sudoku => {
                if self.doc.sudo.pencil_mode {
                    "Digit Pad 1-9 (Pencil Notes Mode)"
                } else {
                    "Digit Pad 1-9 (Place Digit Mode)"
                }
            }
            GameKind::Nonogram => "Digit Pad 1-9 (Jump Col) & Clear",
            GameKind::Minesweeper => "Digit Pad 1-9 (Jump Col) & Flag",
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_DIGITS_RECT.left + 10,
            CARD_DIGITS_RECT.top + 6,
            292,
            hdr,
            c(p.text),
            CARD_DIGITS_RECT,
        );

        for idx in 0..10 {
            let r = layout::digit_btn_rect(idx);
            let hov = self.hover == Some(UiTarget::DigitPad(idx));
            if idx < 9 {
                let d = (idx + 1) as u8;
                let done = self.doc.active_game == GameKind::Sudoku && self.doc.sudo.digit_count(d) >= 9;
                let lbl = format!("{d}");
                self.draw_pill(surf, r, &lbl, done, true, hov, done, p);
            } else {
                let lbl = match self.doc.active_game {
                    GameKind::Sudoku => "Erase",
                    GameKind::Nonogram => "Clear",
                    GameKind::Minesweeper => "Flag",
                };
                self.draw_pill(surf, r, lbl, false, true, hov, false, p);
            }
        }
    }

    fn draw_io_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_IO_RECT, p);

        // Command input box
        let focused = self.doc.focus == FocusField::CommandInput;
        surf.fill_rounded_rect(CMD_INPUT_RECT, 5, c(p.inset));
        surf.draw_rounded_outline(
            CMD_INPUT_RECT,
            5,
            if focused { c(p.accent) } else { c(p.line) },
        );
        let placeholder = match self.doc.active_game {
            GameKind::Nonogram => "fill 3 4 | mark 3 4",
            GameKind::Sudoku => "set 0 1 7 | note 0 1 7",
            GameKind::Minesweeper => "reveal 5 5 | flag 2 3",
        };
        let display = if self.doc.command_input.is_empty() && !focused {
            String::from(placeholder)
        } else if focused {
            format!("{}_", self.doc.command_input)
        } else {
            self.doc.command_input.clone()
        };
        let ink = if self.doc.command_input.is_empty() && !focused {
            c(p.muted)
        } else {
            c(p.text)
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            CMD_INPUT_RECT.left + 7,
            CMD_INPUT_RECT.top + 4,
            CMD_INPUT_RECT.width() - 14,
            &display,
            ink,
            CMD_INPUT_RECT,
        );
        self.draw_pill(
            surf,
            CMD_RUN_RECT,
            "Run",
            false,
            true,
            self.hover == Some(UiTarget::CmdRun),
            true,
            p,
        );

        // Live Hint / Tip line
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            HINT_INFO_RECT.left,
            HINT_INFO_RECT.top + 1,
            HINT_INFO_RECT.width(),
            &self.doc.hint_info,
            c(p.accent),
            HINT_INFO_RECT,
        );

        // Persistent Records Header + Buttons
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_IO_RECT.left + 10,
            SAVE_REC_RECT.top + 3,
            152,
            "Puzzle Records",
            c(p.text),
            CARD_IO_RECT,
        );
        self.draw_pill(
            surf,
            SAVE_REC_RECT,
            "Save",
            false,
            true,
            self.hover == Some(UiTarget::SaveRec),
            false,
            p,
        );
        self.draw_pill(
            surf,
            RESET_REC_RECT,
            "Reset",
            false,
            true,
            self.hover == Some(UiTarget::ResetRec),
            false,
            p,
        );

        let rec_line = self.doc.records.summary_line();
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            REC_LABEL_RECT.left,
            REC_LABEL_RECT.top + 1,
            REC_LABEL_RECT.width(),
            &rec_line,
            COL_EMERALD,
            REC_LABEL_RECT,
        );

        let file_line = format!("Session: {SESSION_PATH}");
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            FILE_LABEL_RECT.left,
            FILE_LABEL_RECT.top + 1,
            FILE_LABEL_RECT.width(),
            &file_line,
            c(p.muted),
            FILE_LABEL_RECT,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let right_keys = "H:Hint  V:Verify  Ctrl+Z:Undo  N:Notes  F:Flag  R:Reset";
        let keys_w = fonts::text_width(Weight::Regular, 12, right_keys);
        let keys_x = WIN_W - keys_w - 10;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            keys_x,
            STATUS_RECT.top + 4,
            right_keys,
            c(p.muted),
            STATUS_RECT,
        );

        let max_status_w = (keys_x - 22).max(120);
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 4,
            max_status_w,
            &self.doc.status,
            c(p.text),
            STATUS_RECT,
        );
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "LogicGrid 3-in-1",
    ) else {
        return 2;
    };

    // Heap-boxed App guarantees minimal 64 KiB bare-metal stack usage
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut publish_sem = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.doc.end_drag();
                    }
                    redraw = true;
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("logicgrid"),
                    );
                    let mutated = dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        now_ms(),
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let inner_log = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &inner_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN if (p.buttons & (MK_LBUTTON | MK_RBUTTON)) != 0 => {
                        let secondary = (p.buttons & MK_RBUTTON) != 0;
                        if !secondary && win.close_btn_rect().contains_point(p.x, p.y) {
                            app.log_exit(&mut client, win.wid, "close_button");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if !secondary && win.is_in_titlebar(p.x, p.y) {
                            app.win_drag = Some((p.x, p.y));
                            continue;
                        }
                        match layout::hit_ui(p.x, p.y) {
                            Some(UiTarget::Board) => {
                                if app.handle_board_pointer_down(p.x, p.y, secondary) {
                                    redraw = true;
                                    publish_sem = true;
                                }
                            }
                            Some(target) if !secondary => {
                                app.handle_ui_click(target);
                                redraw = true;
                                publish_sem = true;
                            }
                            None if !secondary => {
                                if app.doc.focus != FocusField::None {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                    publish_sem = true;
                                }
                            }
                            _ => {}
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else if app.doc.active_game == GameKind::Nonogram
                            && app.doc.drag_paint.is_some()
                        {
                            if let Some((bc, br)) = layout::screen_to_nono(p.x, p.y) {
                                app.hover_cell = Some((bc, br));
                                let app_ref = &mut *app;
                                if app_ref.doc.drag_nono_cell(bc, br, &mut app_ref.fs) {
                                    redraw = true;
                                    publish_sem = true;
                                }
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y);
                            let nc = if nh == Some(UiTarget::Board) {
                                layout::screen_to_cell(app.doc.active_game, p.x, p.y)
                            } else {
                                None
                            };
                            if nh != app.hover || nc != app.hover_cell {
                                app.hover = nh;
                                app.hover_cell = nc;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        app.doc.end_drag();
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
