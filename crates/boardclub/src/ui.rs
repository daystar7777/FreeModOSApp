//! BoardClub 4-in-1 — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//!
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, warm refined tabletop studio dark-glass aesthetic,
//! strict `fonts::text_width` measurement & ellipsis truncation (ZERO overflow/clipping),
//! and full OS-Native Semantic UI (`app-semantic`) publishing & action routing.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_ESCAPE, VK_RETURN, WS_VISIBLE,
};

use crate::checkers::{is_king, piece_owner, CHK_COLS, CHK_SIZE, PIECE_EMPTY};
use crate::connect4::{drop_row, C4_COLS, C4_ROWS};
use crate::engine::BoardClubDoc;
use crate::go::{GoAreaScore, GoMove, GO_COLS, GO_SIZE, GO_STAR_POINTS};
use crate::layout::{
    self, UiTarget, AI_STEP_BTN_RECT, BOARD_RECT, C4_CELL_H, C4_CELL_W, C4_FRAME_RECT,
    C4_ORIGIN_X, C4_ORIGIN_Y, CARD_CANDS_RECT, CARD_HISTORY_RECT, CARD_IO_RECT, CARD_MATCH_RECT,
    CARD_STATS_RECT, CMD_INPUT_RECT, CMD_RUN_RECT, COORDS_TOGGLE_RECT, DEMO_BTN_RECT,
    EXPORT_SGF_RECT, GO_BOARD_RECT, GO_ORIGIN_X, GO_ORIGIN_Y, GO_STEP, GRID8_BOARD_RECT,
    GRID8_CELL, GRID8_ORIGIN_X, GRID8_ORIGIN_Y, GUIDES_TOGGLE_RECT, HINT_BTN_RECT,
    HIST_FIRST_RECT, HIST_LAST_RECT, HIST_NEXT_RECT, HIST_PREV_RECT, IMPORT_SGF_RECT,
    LOAD_JSON_RECT, MAX_CANDIDATES, NEW_BTN_RECT, PASS_BTN_RECT, QUICK_STRIP_COUNT,
    RESIGN_BTN_RECT, RESET_STATS_RECT, SAVE_JSON_RECT, SAVE_STATS_RECT, SCORE_P1_RECT,
    SCORE_P2_RECT, STAGE_RECT, STATS_LABEL_RECT, STATUS_RECT, TOPBAR_RECT, TURN_BANNER_RECT,
    UNDO_BTN_RECT, VISIBLE_HISTORY_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::othello::{OTH_COLS, OTH_SIZE};
use crate::semantic;
use crate::types::{Difficulty, FocusField, GameKind, GameStatus, Player};

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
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

/// Draw a hollow ring (pure integer, thickness `thick` pixels) centered at `(cx, cy)`.
fn draw_ring(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, radius: i32, thick: i32, color: Color, clip: Rect) {
    let r_out = radius.max(1);
    let r_in = (r_out - thick.max(1)).max(0);
    let ro2 = i64::from(r_out) * i64::from(r_out);
    let ri2 = i64::from(r_in) * i64::from(r_in);
    let bb = Rect::new(cx - r_out, cy - r_out, cx + r_out + 1, cy + r_out + 1)
        .intersect(surf.bounds())
        .intersect(clip);
    for y in bb.top..bb.bottom {
        let dy = i64::from(y - cy);
        let dy2 = dy * dy;
        for x in bb.left..bb.right {
            let dx = i64::from(x - cx);
            let d2 = dx * dx + dy2;
            if d2 <= ro2 && d2 >= ri2 {
                surf.put_rgb(x, y, color);
            }
        }
    }
}

/// Draw a semi-transparent filled circle (pure integer alpha blending).
fn fill_circle_alpha(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    radius: i32,
    color: Color,
    alpha: u8,
    clip: Rect,
) {
    if radius <= 0 || alpha == 0 {
        return;
    }
    let bb = Rect::new(cx - radius, cy - radius, cx + radius + 1, cy + radius + 1)
        .intersect(surf.bounds())
        .intersect(clip);
    let r2 = i64::from(radius) * i64::from(radius);
    for y in bb.top..bb.bottom {
        let dy = i64::from(y - cy);
        let dx = (r2 - dy * dy).isqrt() as i32;
        surf.fill_rect_alpha(
            Rect::new((cx - dx).max(bb.left), y, (cx + dx + 1).min(bb.right), y + 1),
            color,
            alpha,
        );
    }
}

pub struct App {
    doc: BoardClubDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    hover_cell: Option<(u8, u8)>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let fs = NativeFs::new();
        let mut doc = BoardClubDoc::new();
        doc.load_stats(&fs);
        doc.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "boardclub",
            &doc.board_summary_value(),
        );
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

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "boardclub",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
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
        let pad = 6;
        let max_w = (rect.width() - pad).max(4);
        let fitted = fit_text(weight, px, text, max_w);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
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
        warm_accent: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            if warm_accent {
                Color::rgb(196, 128, 42)
            } else {
                c(p.selection)
            }
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active {
            if warm_accent {
                Color::rgb(245, 190, 96)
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
            if warm_accent {
                Color::rgb(255, 250, 240)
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

    // ========================================================================
    // Event Handling
    // ========================================================================

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::GameTab(i) => {
                let kind = GameKind::from_index(i);
                self.doc.switch_game(kind);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TAB_BASE + i as u32,
                    "game.switch",
                    kind.title(),
                    self.doc.difficulty.label(),
                );
            }
            UiTarget::Difficulty(i) => {
                let diff = Difficulty::ALL[i];
                self.doc.set_difficulty(diff);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_DIFF_BASE + i as u32,
                    "difficulty.set",
                    diff.long_label(),
                    self.doc.active_game.short_code(),
                );
            }
            UiTarget::Hint => {
                self.doc.compute_hint();
                let status = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_HINT, "hint", "Hint (H)", &status);
            }
            UiTarget::Undo => {
                self.doc.undo();
                let status = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_UNDO, "undo", "Undo Move (U)", &status);
            }
            UiTarget::NewGame => {
                self.doc.new_game();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_NEW_GAME,
                    "game.new",
                    self.doc.active_game.title(),
                    "fresh match",
                );
            }
            UiTarget::ToggleCoords => {
                self.doc.toggle_coords();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TOGGLE_COORDS,
                    "toggle.coords",
                    "Show Board Coordinates",
                    if self.doc.show_coords { "on" } else { "off" },
                );
            }
            UiTarget::ToggleGuides => {
                self.doc.toggle_guides();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TOGGLE_GUIDES,
                    "toggle.guides",
                    "Show Move Guides",
                    if self.doc.show_guides { "on" } else { "off" },
                );
            }
            UiTarget::QuickStrip(i) => {
                self.doc.handle_quick_strip(i, &mut self.fs);
                let status = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_QUICK_BASE + i as u32,
                    "quick.click",
                    self.doc.active_game.short_code(),
                    &status,
                );
            }
            UiTarget::Pass => {
                self.doc.pass_turn(&mut self.fs);
                let status = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_PASS, "pass", "Pass Turn (P)", &status);
            }
            UiTarget::AiStep => {
                self.doc.play_ai_step(&mut self.fs);
                let status = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_AI_STEP, "ai.step", "AI Play Step", &status);
            }
            UiTarget::Demo => {
                self.doc.load_showcase_for_active();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_DEMO,
                    "demo.load",
                    self.doc.active_game.tab_label(),
                    "showcase",
                );
            }
            UiTarget::Resign => {
                self.doc.resign(&mut self.fs);
                let status = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_RESIGN, "resign", "Resign Match", &status);
            }
            UiTarget::Candidate(i) => {
                let ok = self.doc.invoke_candidate(i, &mut self.fs);
                let status = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CAND_BASE + i as u32,
                    "candidate.play",
                    if ok { "ok" } else { "miss" },
                    &status,
                );
            }
            UiTarget::HistFirst => {
                self.doc.history_first();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_HIST_FIRST,
                    "history.scroll",
                    "Move History List",
                    "first",
                );
            }
            UiTarget::HistPrev => {
                self.doc.history_prev();
                let detail = format!("offset={}", self.doc.history_scroll);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_HIST_PREV,
                    "history.scroll",
                    "Move History List",
                    &detail,
                );
            }
            UiTarget::HistNext => {
                self.doc.history_next();
                let detail = format!("offset={}", self.doc.history_scroll);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_HIST_NEXT,
                    "history.scroll",
                    "Move History List",
                    &detail,
                );
            }
            UiTarget::HistLast => {
                self.doc.history_last();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_HIST_LAST,
                    "history.scroll",
                    "Move History List",
                    "latest",
                );
            }
            UiTarget::HistRow(i) => {
                if let Some(entry) = self.doc.visible_history_slice().get(i).cloned() {
                    self.doc.status =
                        format!("Move #{}: {} {}", entry.ply, entry.notation, entry.detail);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_HIST_ROW_BASE + i as u32,
                        "history.select",
                        &entry.notation,
                        &entry.detail,
                    );
                }
            }
            UiTarget::CmdInput => {
                self.doc.focus = FocusField::CommandInput;
                self.doc.status =
                    String::from("Type a move command (e.g. play D5, drop 4, move C3 D4) + Enter");
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CMD_INPUT,
                    "focus",
                    "Move Command",
                    "editing",
                );
            }
            UiTarget::CmdRun => {
                let cmd = self.doc.command_input.clone();
                if cmd.trim().is_empty() {
                    self.doc.compute_hint();
                    let status = self.doc.status.clone();
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_CMD_RUN, "hint", "Run Move Command", &status);
                } else {
                    self.doc
                        .sem_log
                        .log_cmd(ts, LogActor::Human, 0, "cmd.run", "Move Command", cmd.trim());
                    match self.doc.exec_board_command(&cmd, &mut self.fs) {
                        Ok(_) => self.doc.command_input.clear(),
                        Err(e) => {
                            self.doc
                                .sem_log
                                .log_error(ts, semantic::NID_CMD_RUN, "cmd.err", cmd.trim(), &e);
                            self.doc.status = format!("Command error: {e}");
                        }
                    }
                }
                self.doc.focus = FocusField::None;
            }
            UiTarget::ExportSgf => {
                if let Err(e) = self.doc.export_sgf_to_fs(&mut self.fs) {
                    self.doc.status = format!("SGF export failed: {e}");
                }
            }
            UiTarget::ImportSgf => {
                if let Err(e) = self.doc.import_sgf_from_fs(&self.fs) {
                    self.doc.status = format!("SGF import failed: {e}");
                }
            }
            UiTarget::SaveJson => {
                if let Err(e) = self.doc.save_board_json_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save JSON failed: {e}");
                }
            }
            UiTarget::LoadJson => {
                if let Err(e) = self.doc.load_board_json_from_fs(&self.fs) {
                    self.doc.status = format!("Load JSON failed: {e}");
                }
            }
            UiTarget::SaveStats => self.doc.save_stats(&mut self.fs),
            UiTarget::ResetStats => self.doc.reset_stats(&mut self.fs),
            UiTarget::Board => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        if self.doc.focus == FocusField::CommandInput && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_CMD_INPUT,
                        "cmd.cancel",
                        "Move Command",
                        "esc",
                    );
                    return true;
                }
                VK_RETURN => {
                    let cmd = self.doc.command_input.clone();
                    if !cmd.trim().is_empty() {
                        self.doc.sem_log.log_cmd(
                            ts,
                            LogActor::Human,
                            0,
                            "cmd.enter",
                            "Move Command",
                            cmd.trim(),
                        );
                        match self.doc.exec_board_command(&cmd, &mut self.fs) {
                            Ok(_) => self.doc.command_input.clear(),
                            Err(e) => {
                                self.doc.sem_log.log_error(
                                    ts,
                                    semantic::NID_CMD_INPUT,
                                    "cmd.err",
                                    cmd.trim(),
                                    &e,
                                );
                                self.doc.status = format!("Command error: {e}");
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
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) {
                                Some(b as char)
                            } else {
                                None
                            }
                        })
                    });
                    if let Some(ch) = ch {
                        if self.doc.command_input.len() < 42 {
                            self.doc.command_input.push(ch);
                        }
                        return true;
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(
                            ts,
                            semantic::NID_UNDO,
                            "shortcut",
                            "Ctrl+Z",
                            if ok { "undo" } else { "empty" },
                        );
                        return ok;
                    }
                    b's' => {
                        self.doc
                            .sem_log
                            .log_human(ts, semantic::NID_SAVE_JSON, "shortcut", "Ctrl+S", "save");
                        if let Err(e) = self.doc.save_board_json_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save JSON failed: {e}");
                        }
                        return true;
                    }
                    b'e' => {
                        self.doc.sem_log.log_human(
                            ts,
                            semantic::NID_EXPORT_SGF,
                            "shortcut",
                            "Ctrl+E",
                            "sgf.export",
                        );
                        if let Err(e) = self.doc.export_sgf_to_fs(&mut self.fs) {
                            self.doc.status = format!("SGF export failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_ESCAPE {
            self.doc.focus = FocusField::None;
            self.doc.hint = None;
            self.doc.selected_col_filter = None;
            self.doc
                .sem_log
                .log_human(ts, semantic::NID_BOARD, "shortcut", "Esc", "clear selection");
            return true;
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'1' => {
                    self.doc.switch_game(GameKind::Go);
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_TAB_BASE, "shortcut", "1", "Go");
                    return true;
                }
                b'2' => {
                    self.doc.switch_game(GameKind::Othello);
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_TAB_BASE + 1, "shortcut", "2", "Othello");
                    return true;
                }
                b'3' => {
                    self.doc.switch_game(GameKind::Checkers);
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_TAB_BASE + 2, "shortcut", "3", "Checkers");
                    return true;
                }
                b'4' => {
                    self.doc.switch_game(GameKind::Connect4);
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_TAB_BASE + 3, "shortcut", "4", "Connect4");
                    return true;
                }
                b'p' => {
                    self.doc.pass_turn(&mut self.fs);
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_PASS, "shortcut", "P", "pass");
                    return true;
                }
                b'h' => {
                    self.doc.compute_hint();
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_HINT, "shortcut", "H", "hint");
                    return true;
                }
                b'u' => {
                    self.doc.undo();
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_UNDO, "shortcut", "U", "undo");
                    return true;
                }
                b'n' => {
                    self.doc.new_game();
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_NEW_GAME, "shortcut", "N", "new game");
                    return true;
                }
                b'd' => {
                    self.doc.load_showcase_for_active();
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_DEMO, "shortcut", "D", "demo");
                    return true;
                }
                b'a' => {
                    self.doc.play_ai_step(&mut self.fs);
                    self.doc
                        .sem_log
                        .log_human(ts, semantic::NID_AI_STEP, "shortcut", "A", "ai step");
                    return true;
                }
                b'c' => {
                    self.doc.toggle_coords();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TOGGLE_COORDS,
                        "shortcut",
                        "C",
                        if self.doc.show_coords { "on" } else { "off" },
                    );
                    return true;
                }
                b'g' => {
                    self.doc.toggle_guides();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TOGGLE_GUIDES,
                        "shortcut",
                        "G",
                        if self.doc.show_guides { "on" } else { "off" },
                    );
                    return true;
                }
                b'/' => {
                    self.doc.focus = FocusField::CommandInput;
                    self.doc.status = String::from("Command input active - type move + Enter");
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_CMD_INPUT,
                        "shortcut",
                        "/",
                        "focus command",
                    );
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let cands = self.doc.candidate_moves().len();
        let h_vis = self.doc.visible_history_slice().len();
        match layout::hit_ui(x, y, cands, h_vis) {
            Some(UiTarget::CmdInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Full Frame Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = format!("BoardClub 4-in-1 — {}", self.doc.active_game.title());
        widgets::draw_window_frame_themed(&mut surf, &self.font, &title, win.active, true, appearance);

        // Warm tabletop studio backdrop inside client area
        let client_area = Rect::new(1, layout::TITLEBAR_H, WIN_W - 1, WIN_H - 1);
        surf.fill_rect(client_area, c(p.inset));

        self.draw_top_bar(&mut surf, p);
        self.draw_board_stage(&mut surf, p);
        self.draw_sidebar(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_top_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOPBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOPBAR_RECT.bottom - 1, WIN_W, TOPBAR_RECT.bottom),
            c(p.line),
        );

        for (i, kind) in GameKind::ALL.iter().copied().enumerate() {
            let r = layout::game_tab_rect(i);
            let active = self.doc.active_game == kind;
            let hovered = self.hover == Some(UiTarget::GameTab(i));
            self.draw_pill(surf, r, kind.tab_label(), active, true, hovered, true, p);
        }

        // Subtle separator
        surf.fill_rect(Rect::from_xywh(433, 41, 1, 20), c(p.line));

        for (i, diff) in Difficulty::ALL.iter().copied().enumerate() {
            let r = layout::diff_btn_rect(i);
            let active = self.doc.difficulty == diff;
            let hovered = self.hover == Some(UiTarget::Difficulty(i));
            self.draw_pill(surf, r, diff.label(), active, true, hovered, false, p);
        }

        self.draw_pill(
            surf,
            HINT_BTN_RECT,
            "Hint",
            self.doc.hint.is_some(),
            !self.doc.active_status().is_finished(),
            self.hover == Some(UiTarget::Hint),
            true,
            p,
        );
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
            NEW_BTN_RECT,
            "New Game",
            false,
            true,
            self.hover == Some(UiTarget::NewGame),
            false,
            p,
        );
    }

    fn draw_board_stage(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Dark-glass tabletop stage card
        self.draw_card_bg(surf, STAGE_RECT, p);

        // Turn & status header strip
        let turn = self.doc.active_turn();
        let dot_color = match (self.doc.active_game, turn) {
            (GameKind::Go | GameKind::Othello, Player::P1) => Color::rgb(26, 30, 38),
            (GameKind::Go | GameKind::Othello, Player::P2) => Color::rgb(242, 239, 230),
            (GameKind::Checkers, Player::P1) => Color::rgb(210, 46, 62),
            (GameKind::Checkers, Player::P2) => Color::rgb(78, 92, 118),
            (GameKind::Connect4, Player::P1) => Color::rgb(220, 42, 48),
            (GameKind::Connect4, Player::P2) => Color::rgb(236, 184, 24),
        };
        surf.fill_circle(TURN_BANNER_RECT.left + 8, TURN_BANNER_RECT.top + 11, 6, dot_color, STAGE_RECT);
        draw_ring(surf, TURN_BANNER_RECT.left + 8, TURN_BANNER_RECT.top + 11, 6, 1, c(p.line), STAGE_RECT);

        let header_txt = match self.doc.active_status() {
            GameStatus::InProgress => {
                let who = if turn == Player::P1 {
                    self.doc.active_game.p1_name()
                } else {
                    self.doc.active_game.p2_name()
                };
                let role = if self.doc.difficulty.is_ai() && turn == Player::P1 {
                    "You"
                } else if self.doc.difficulty.is_ai() {
                    self.doc.difficulty.label()
                } else {
                    "2P"
                };
                if let Some(last) = self.doc.active_history().last() {
                    format!(
                        "{who} to move ({role})  |  Last: {} {}",
                        last.player.short_tag(self.doc.active_game),
                        last.notation
                    )
                } else {
                    format!("{who} to move ({role})")
                }
            }
            GameStatus::Finished { reason, .. } => format!("Finished: {reason}"),
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            TURN_BANNER_RECT.left + 20,
            TURN_BANNER_RECT.top + 3,
            TURN_BANNER_RECT.width() - 24,
            &header_txt,
            c(p.text),
            TURN_BANNER_RECT,
        );

        self.draw_pill(
            surf,
            COORDS_TOGGLE_RECT,
            if self.doc.show_coords { "Coords: ON" } else { "Coords: OFF" },
            self.doc.show_coords,
            true,
            self.hover == Some(UiTarget::ToggleCoords),
            false,
            p,
        );
        self.draw_pill(
            surf,
            GUIDES_TOGGLE_RECT,
            if self.doc.show_guides { "Guides: ON" } else { "Guides: OFF" },
            self.doc.show_guides,
            true,
            self.hover == Some(UiTarget::ToggleGuides),
            false,
            p,
        );

        // Recessed board stage well
        surf.fill_rounded_rect(BOARD_RECT, 6, c(p.inset));
        surf.draw_rounded_outline(BOARD_RECT, 6, c(p.line));

        match self.doc.active_game {
            GameKind::Go => self.draw_go_board(surf),
            GameKind::Othello => self.draw_othello_board(surf),
            GameKind::Checkers => self.draw_checkers_board(surf),
            GameKind::Connect4 => self.draw_connect4_board(surf),
        }

        // Below-board Quick Strip (9 direct buttons)
        let labels = self.doc.quick_strip_labels();
        for (i, &lbl) in labels.iter().enumerate().take(QUICK_STRIP_COUNT) {
            let r = layout::quick_strip_rect(i);
            let active = match self.doc.active_game {
                GameKind::Go | GameKind::Othello | GameKind::Checkers => {
                    self.doc.selected_col_filter == Some(i as u8)
                }
                GameKind::Connect4 => false,
            };
            let hovered = self.hover == Some(UiTarget::QuickStrip(i));
            let warm = self.doc.active_game == GameKind::Connect4 && i < 7;
            self.draw_pill(surf, r, lbl, active, true, hovered, warm && hovered, p);
        }
    }

    // ========================================================================
    // Game 1: Warm Wooden Kaya Goban (Go 9x9)
    // ========================================================================

    fn draw_go_board(&self, surf: &mut SurfaceMut<'_>) {
        let br = GO_BOARD_RECT;
        // Soft drop shadow & outer dark walnut bevel
        surf.draw_drop_shadow(br, 8, 6, BOARD_RECT);
        let frame = Rect::new(br.left - 3, br.top - 3, br.right + 3, br.bottom + 3);
        surf.fill_rounded_rect(frame, 8, Color::rgb(78, 49, 25));
        surf.draw_rounded_outline(frame, 8, Color::rgb(122, 82, 42));

        // Warm Kaya wooden gradient surface
        surf.fill_rounded_vgrad(br, 6, Color::rgb(224, 182, 108), Color::rgb(198, 150, 76));

        // Subtle horizontal wood-grain bands (pure integer)
        for y in (br.top + 6..br.bottom - 6).step_by(9) {
            let band_col = if (y / 9) % 2 == 0 {
                Color::rgb(176, 128, 56)
            } else {
                Color::rgb(236, 198, 130)
            };
            surf.fill_rect_alpha(Rect::new(br.left + 4, y, br.right - 4, y + 2), band_col, 24);
        }
        surf.draw_rounded_outline(br, 6, Color::rgb(138, 94, 44));

        let x0 = GO_ORIGIN_X;
        let y0 = GO_ORIGIN_Y;
        let span = (GO_SIZE as i32 - 1) * GO_STEP;
        let ink = Color::rgb(48, 30, 14);

        // 9x9 grid lines
        for i in 0..GO_SIZE as i32 {
            let gx = x0 + i * GO_STEP;
            let gy = y0 + i * GO_STEP;
            let thick = if i == 0 || i == (GO_SIZE as i32 - 1) { 2 } else { 1 };
            surf.fill_rect(Rect::from_xywh(gx, y0, thick, span + 1), ink);
            surf.fill_rect(Rect::from_xywh(x0, gy, span + 1, thick), ink);
        }

        // 5 Star Points (Hoshi)
        for &(sc, sr) in &GO_STAR_POINTS {
            let cx = x0 + (sc as i32) * GO_STEP;
            let cy = y0 + (sr as i32) * GO_STEP;
            surf.fill_circle(cx, cy, 4, ink, br);
        }

        // Coordinate labels on wood rim (measured & centered)
        if self.doc.show_coords {
            let coord_ink = Color::rgb(68, 42, 18);
            for i in 0..GO_SIZE {
                let ch_s = format!("{}", GO_COLS[i] as char);
                let tw = fonts::text_width(Weight::Bold, 12, &ch_s);
                let cx = x0 + (i as i32) * GO_STEP - tw / 2;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, cx, br.top + 6, &ch_s, coord_ink, br);
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, cx, br.bottom - 20, &ch_s, coord_ink, br);

                let num_s = format!("{}", GO_SIZE - i);
                let nw = fonts::text_width(Weight::Bold, 12, &num_s);
                let cy = y0 + (i as i32) * GO_STEP - FONT_H / 2;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, br.left + 12 - nw / 2, cy, &num_s, coord_ink, br);
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, br.right - 14 - nw / 2, cy, &num_s, coord_ink, br);
            }
        }

        // Live Chinese territory overlay markers when Guides ON
        if self.doc.show_guides {
            let area = self.doc.go.area_score();
            for r in 0..GO_SIZE as u8 {
                for c_idx in 0..GO_SIZE as u8 {
                    let t = area.territory_map[(r as usize) * GO_SIZE + (c_idx as usize)];
                    if t == 1 || t == 2 {
                        let cx = x0 + (c_idx as i32) * GO_STEP;
                        let cy = y0 + (r as i32) * GO_STEP;
                        let sq = Rect::from_xywh(cx - 4, cy - 4, 9, 9);
                        let col = if t == 1 { Color::rgb(26, 28, 34) } else { Color::rgb(248, 245, 236) };
                        surf.fill_rect_alpha(sq, col, 155);
                        surf.draw_rect_outline(sq, Color::rgb(96, 66, 30), 1);
                    }
                }
            }
        }

        // Ko forbidden marker
        if let Some((kc, kr)) = self.doc.go.ko_point {
            let cx = x0 + (kc as i32) * GO_STEP;
            let cy = y0 + (kr as i32) * GO_STEP;
            surf.draw_rect_outline(Rect::from_xywh(cx - 7, cy - 7, 15, 15), Color::rgb(220, 48, 48), 2);
        }

        // Hover legal stone preview
        if let Some((hc, hr)) = self.hover_cell {
            if self.doc.go.is_legal_place(hc, hr) {
                let cx = x0 + (hc as i32) * GO_STEP;
                let cy = y0 + (hr as i32) * GO_STEP;
                let ghost = if self.doc.go.turn == Player::P1 {
                    Color::rgb(20, 24, 30)
                } else {
                    Color::rgb(248, 246, 240)
                };
                fill_circle_alpha(surf, cx, cy, 16, ghost, 110, br);
            }
        }

        // Shaded Go stones
        for r in 0..GO_SIZE as u8 {
            for col in 0..GO_SIZE as u8 {
                let v = self.doc.go.cell(col, r);
                if v == 0 {
                    continue;
                }
                let cx = x0 + (col as i32) * GO_STEP;
                let cy = y0 + (r as i32) * GO_STEP;
                // Ground shadow
                fill_circle_alpha(surf, cx + 2, cy + 3, 17, Color::rgb(30, 18, 8), 95, br);
                if v == 1 {
                    // Obsidian Black stone with layered highlight
                    surf.fill_circle(cx, cy, 17, Color::rgb(18, 22, 28), br);
                    surf.fill_circle(cx - 2, cy - 2, 13, Color::rgb(30, 36, 46), br);
                    surf.fill_circle(cx - 5, cy - 5, 6, Color::rgb(64, 74, 92), br);
                    surf.fill_circle(cx - 6, cy - 6, 2, Color::rgb(138, 152, 174), br);
                    draw_ring(surf, cx, cy, 17, 1, Color::rgb(10, 12, 16), br);
                } else {
                    // Clamshell White stone with warm porcelain shading
                    surf.fill_circle(cx, cy, 17, Color::rgb(198, 192, 180), br);
                    surf.fill_circle(cx - 1, cy - 1, 15, Color::rgb(238, 234, 224), br);
                    surf.fill_circle(cx - 4, cy - 4, 8, Color::rgb(252, 250, 246), br);
                    surf.fill_circle(cx - 6, cy - 6, 3, Color::rgb(255, 255, 255), br);
                    draw_ring(surf, cx, cy, 17, 1, Color::rgb(136, 124, 106), br);
                }
            }
        }

        // Last-move indicator ring
        if let Some(GoMove::Place(lc, lr)) = self.doc.go.last_move {
            let cx = x0 + (lc as i32) * GO_STEP;
            let cy = y0 + (lr as i32) * GO_STEP;
            let v = self.doc.go.cell(lc, lr);
            let ring_col = if v == 1 {
                Color::rgb(251, 191, 36)
            } else {
                Color::rgb(220, 56, 48)
            };
            draw_ring(surf, cx, cy, 8, 2, ring_col, br);
        }

        // Hint ring
        if let Some(ref hint) = self.doc.hint {
            if let Some((hc, hr)) = hint.cell {
                let cx = x0 + (hc as i32) * GO_STEP;
                let cy = y0 + (hr as i32) * GO_STEP;
                draw_ring(surf, cx, cy, 14, 3, Color::rgb(245, 158, 11), br);
                surf.fill_circle(cx, cy, 4, Color::rgb(253, 224, 71), br);
            }
        }
    }

    // ========================================================================
    // Game 2: Emerald Baize Othello / Reversi (8x8)
    // ========================================================================

    fn draw_othello_board(&self, surf: &mut SurfaceMut<'_>) {
        let br = GRID8_BOARD_RECT;
        surf.draw_drop_shadow(br, 8, 6, BOARD_RECT);
        surf.fill_rounded_rect(br, 7, Color::rgb(68, 40, 24));
        surf.draw_rounded_outline(br, 7, Color::rgb(112, 72, 42));

        let inner = Rect::from_xywh(GRID8_ORIGIN_X, GRID8_ORIGIN_Y, GRID8_CELL * 8, GRID8_CELL * 8);
        surf.fill_rect(inner, Color::rgb(20, 104, 68));

        for r in 0..OTH_SIZE as i32 {
            for col in 0..OTH_SIZE as i32 {
                let cell_r = Rect::from_xywh(
                    GRID8_ORIGIN_X + col * GRID8_CELL,
                    GRID8_ORIGIN_Y + r * GRID8_CELL,
                    GRID8_CELL,
                    GRID8_CELL,
                );
                let felt = if (r + col) % 2 == 0 {
                    Color::rgb(24, 116, 76)
                } else {
                    Color::rgb(20, 102, 66)
                };
                surf.fill_rect(cell_r, felt);
                surf.draw_rect_outline(cell_r, Color::rgb(12, 68, 44), 1);
            }
        }

        // Classic 4 board dots
        for &(dc, dr) in &[(2, 2), (6, 2), (2, 6), (6, 6)] {
            surf.fill_circle(
                GRID8_ORIGIN_X + dc * GRID8_CELL,
                GRID8_ORIGIN_Y + dr * GRID8_CELL,
                3,
                Color::rgb(10, 52, 34),
                inner,
            );
        }

        // Coordinate rim labels
        if self.doc.show_coords {
            let lbl_ink = Color::rgb(228, 206, 172);
            for i in 0..OTH_SIZE {
                let cs = format!("{}", OTH_COLS[i] as char);
                let tw = fonts::text_width(Weight::Bold, 12, &cs);
                let cx = GRID8_ORIGIN_X + (i as i32) * GRID8_CELL + (GRID8_CELL - tw) / 2;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, cx, br.top + 5, &cs, lbl_ink, br);
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, cx, br.bottom - 20, &cs, lbl_ink, br);

                let rs = format!("{}", i + 1);
                let nw = fonts::text_width(Weight::Bold, 12, &rs);
                let cy = GRID8_ORIGIN_Y + (i as i32) * GRID8_CELL + (GRID8_CELL - FONT_H) / 2;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, br.left + 12 - nw / 2, cy, &rs, lbl_ink, br);
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, br.right - 13 - nw / 2, cy, &rs, lbl_ink, br);
            }
        }

        // Legal move dots
        if self.doc.show_guides {
            for (lc, lr) in self.doc.othello.legal_moves() {
                let cx = GRID8_ORIGIN_X + (lc as i32) * GRID8_CELL + GRID8_CELL / 2;
                let cy = GRID8_ORIGIN_Y + (lr as i32) * GRID8_CELL + GRID8_CELL / 2;
                let is_hov = self.hover_cell == Some((lc, lr));
                if is_hov {
                    fill_circle_alpha(surf, cx, cy, 15, Color::rgb(250, 204, 21), 85, inner);
                }
                surf.fill_circle(cx, cy, 5, Color::rgb(134, 239, 172), inner);
                draw_ring(surf, cx, cy, 8, 1, Color::rgb(187, 247, 208), inner);
            }
        }

        // Shaded 3D Othello discs
        for r in 0..OTH_SIZE as u8 {
            for col in 0..OTH_SIZE as u8 {
                let v = self.doc.othello.cell(col, r);
                if v == 0 {
                    continue;
                }
                let cx = GRID8_ORIGIN_X + (col as i32) * GRID8_CELL + GRID8_CELL / 2;
                let cy = GRID8_ORIGIN_Y + (r as i32) * GRID8_CELL + GRID8_CELL / 2;
                fill_circle_alpha(surf, cx + 2, cy + 3, 17, Color::rgb(6, 30, 18), 115, inner);
                if v == 1 {
                    // Black disc with silver-white underside rim
                    surf.fill_circle(cx, cy + 1, 17, Color::rgb(168, 176, 188), inner);
                    surf.fill_circle(cx, cy - 1, 16, Color::rgb(20, 24, 32), inner);
                    surf.fill_circle(cx - 3, cy - 4, 8, Color::rgb(52, 60, 74), inner);
                    surf.fill_circle(cx - 5, cy - 6, 3, Color::rgb(112, 124, 144), inner);
                } else {
                    // Ivory White disc with dark underside rim
                    surf.fill_circle(cx, cy + 1, 17, Color::rgb(52, 60, 70), inner);
                    surf.fill_circle(cx, cy - 1, 16, Color::rgb(238, 236, 230), inner);
                    surf.fill_circle(cx - 3, cy - 4, 9, Color::rgb(255, 255, 252), inner);
                }
                if self.doc.othello.last_flipped.contains(&(col, r)) {
                    draw_ring(surf, cx, cy, 18, 1, Color::rgb(110, 231, 183), inner);
                }
            }
        }

        if let Some((lc, lr)) = self.doc.othello.last_move {
            let cx = GRID8_ORIGIN_X + (lc as i32) * GRID8_CELL + GRID8_CELL / 2;
            let cy = GRID8_ORIGIN_Y + (lr as i32) * GRID8_CELL + GRID8_CELL / 2;
            draw_ring(surf, cx, cy, 8, 2, Color::rgb(251, 191, 36), inner);
        }
        if let Some(ref hint) = self.doc.hint {
            if let Some((hc, hr)) = hint.cell {
                let cx = GRID8_ORIGIN_X + (hc as i32) * GRID8_CELL + GRID8_CELL / 2;
                let cy = GRID8_ORIGIN_Y + (hr as i32) * GRID8_CELL + GRID8_CELL / 2;
                draw_ring(surf, cx, cy, 14, 3, Color::rgb(250, 204, 21), inner);
            }
        }
    }

    // ========================================================================
    // Game 3: Walnut & Maple Checkers / Draughts (8x8)
    // ========================================================================

    fn draw_checkers_board(&self, surf: &mut SurfaceMut<'_>) {
        let br = GRID8_BOARD_RECT;
        surf.draw_drop_shadow(br, 8, 6, BOARD_RECT);
        surf.fill_rounded_rect(br, 7, Color::rgb(64, 42, 26));
        surf.draw_rounded_outline(br, 7, Color::rgb(112, 78, 48));

        let inner = Rect::from_xywh(GRID8_ORIGIN_X, GRID8_ORIGIN_Y, GRID8_CELL * 8, GRID8_CELL * 8);
        let dests = self.doc.checkers.selected_destinations();
        let mandatory = self.doc.checkers.has_mandatory_jump();

        for r in 0..CHK_SIZE as u8 {
            for col in 0..CHK_SIZE as u8 {
                let cr = Rect::from_xywh(
                    GRID8_ORIGIN_X + (col as i32) * GRID8_CELL,
                    GRID8_ORIGIN_Y + (r as i32) * GRID8_CELL,
                    GRID8_CELL,
                    GRID8_CELL,
                );
                let is_dark = (r + col) % 2 == 1;
                let bg = if is_dark {
                    Color::rgb(104, 66, 40)
                } else {
                    Color::rgb(232, 209, 172)
                };
                surf.fill_rect(cr, bg);

                if self.doc.checkers.last_path.contains(&(col, r)) {
                    surf.fill_rect_alpha(cr, Color::rgb(251, 191, 36), 55);
                }
                if self.doc.checkers.selected == Some((col, r)) {
                    surf.fill_rect_alpha(cr, Color::rgb(56, 189, 248), 90);
                    surf.draw_rect_outline(cr, Color::rgb(125, 211, 252), 2);
                }
                if dests.contains(&(col, r)) {
                    let hl = if mandatory { Color::rgb(245, 158, 11) } else { Color::rgb(52, 211, 153) };
                    let cx = cr.left + GRID8_CELL / 2;
                    let cy = cr.top + GRID8_CELL / 2;
                    fill_circle_alpha(surf, cx, cy, 11, hl, 140, inner);
                    draw_ring(surf, cx, cy, 12, 2, hl, inner);
                }
            }
        }
        surf.draw_rect_outline(inner, Color::rgb(46, 28, 16), 1);

        if self.doc.show_coords {
            let lbl_ink = Color::rgb(232, 214, 184);
            for i in 0..CHK_SIZE {
                let cs = format!("{}", CHK_COLS[i] as char);
                let tw = fonts::text_width(Weight::Bold, 12, &cs);
                let cx = GRID8_ORIGIN_X + (i as i32) * GRID8_CELL + (GRID8_CELL - tw) / 2;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, cx, br.top + 5, &cs, lbl_ink, br);
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, cx, br.bottom - 20, &cs, lbl_ink, br);

                let rs = format!("{}", CHK_SIZE - i);
                let nw = fonts::text_width(Weight::Bold, 12, &rs);
                let cy = GRID8_ORIGIN_Y + (i as i32) * GRID8_CELL + (GRID8_CELL - FONT_H) / 2;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, br.left + 12 - nw / 2, cy, &rs, lbl_ink, br);
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, br.right - 13 - nw / 2, cy, &rs, lbl_ink, br);
            }
        }

        // Highlight movable pieces when guides ON & mandatory jump active
        if self.doc.show_guides && mandatory {
            for mv in self.doc.checkers.legal_moves() {
                let (fc, fr) = mv.from_sq();
                let cx = GRID8_ORIGIN_X + (fc as i32) * GRID8_CELL + GRID8_CELL / 2;
                let cy = GRID8_ORIGIN_Y + (fr as i32) * GRID8_CELL + GRID8_CELL / 2;
                draw_ring(surf, cx, cy, 19, 2, Color::rgb(251, 191, 36), inner);
            }
        }

        // Checkers pieces with concentric ridges & King crown (`K`)
        for r in 0..CHK_SIZE as u8 {
            for col in 0..CHK_SIZE as u8 {
                let p_val = self.doc.checkers.cell(col, r);
                if p_val == PIECE_EMPTY {
                    continue;
                }
                let cx = GRID8_ORIGIN_X + (col as i32) * GRID8_CELL + GRID8_CELL / 2;
                let cy = GRID8_ORIGIN_Y + (r as i32) * GRID8_CELL + GRID8_CELL / 2;
                fill_circle_alpha(surf, cx + 2, cy + 3, 17, Color::rgb(20, 12, 6), 115, inner);

                if piece_owner(p_val) == Some(Player::P1) {
                    // Crimson Red checker
                    surf.fill_circle(cx, cy + 1, 16, Color::rgb(138, 22, 34), inner);
                    surf.fill_circle(cx, cy - 1, 15, Color::rgb(206, 44, 58), inner);
                    draw_ring(surf, cx, cy - 1, 11, 2, Color::rgb(238, 92, 104), inner);
                    surf.fill_circle(cx - 4, cy - 5, 3, Color::rgb(252, 165, 172), inner);
                } else {
                    // Deep Slate / Obsidian checker
                    surf.fill_circle(cx, cy + 1, 16, Color::rgb(18, 24, 34), inner);
                    surf.fill_circle(cx, cy - 1, 15, Color::rgb(46, 58, 78), inner);
                    draw_ring(surf, cx, cy - 1, 11, 2, Color::rgb(88, 104, 130), inner);
                    surf.fill_circle(cx - 4, cy - 5, 3, Color::rgb(148, 164, 190), inner);
                }

                if is_king(p_val) {
                    // Gold King crown medallion + bold 'K'
                    surf.fill_circle(cx, cy - 1, 9, Color::rgb(245, 158, 11), inner);
                    draw_ring(surf, cx, cy - 1, 9, 1, Color::rgb(254, 240, 138), inner);
                    let kw = fonts::text_width(Weight::Bold, 12, "K");
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Bold,
                        12,
                        cx - kw / 2,
                        cy - 1 - FONT_H / 2,
                        "K",
                        Color::rgb(34, 20, 6),
                        inner,
                    );
                }
            }
        }

        if let Some(ref hint) = self.doc.hint {
            if let Some((hc, hr)) = hint.cell {
                let cx = GRID8_ORIGIN_X + (hc as i32) * GRID8_CELL + GRID8_CELL / 2;
                let cy = GRID8_ORIGIN_Y + (hr as i32) * GRID8_CELL + GRID8_CELL / 2;
                draw_ring(surf, cx, cy, 15, 3, Color::rgb(250, 204, 21), inner);
            }
        }
    }

    // ========================================================================
    // Game 4: Royal Cobalt Connect 4 (7x6)
    // ========================================================================

    fn draw_connect4_board(&self, surf: &mut SurfaceMut<'_>) {
        // Top column selector indicators (y = 112..134)
        for col in 0..C4_COLS as u8 {
            let cx = C4_ORIGIN_X + (col as i32) * C4_CELL_W + C4_CELL_W / 2;
            let is_hov = self.hover_cell.map(|x| x.0) == Some(col);
            let is_hint = self.doc.hint.as_ref().and_then(|h| h.cell).map(|x| x.0) == Some(col);
            let playable = drop_row(&self.doc.connect4.board, col).is_some()
                && !self.doc.connect4.status.is_finished();

            if is_hov && playable {
                let preview = if self.doc.connect4.turn == Player::P1 {
                    Color::rgb(220, 42, 48)
                } else {
                    Color::rgb(236, 184, 24)
                };
                surf.fill_circle(cx, 122, 11, preview, BOARD_RECT);
                draw_ring(surf, cx, 122, 11, 2, Color::rgb(255, 255, 255), BOARD_RECT);
            } else if is_hint {
                surf.fill_circle(cx, 122, 11, Color::rgb(245, 158, 11), BOARD_RECT);
            }

            if self.doc.show_coords {
                let s = format!("{}", col + 1);
                let tw = fonts::text_width(Weight::Bold, 12, &s);
                let ink = if is_hov || is_hint {
                    Color::rgb(255, 255, 255)
                } else {
                    Color::rgb(174, 194, 224)
                };
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    cx - tw / 2,
                    114,
                    &s,
                    ink,
                    BOARD_RECT,
                );
            }
        }

        let fr = C4_FRAME_RECT;
        surf.draw_drop_shadow(fr, 10, 6, BOARD_RECT);
        surf.fill_rounded_vgrad(fr, 10, Color::rgb(34, 86, 178), Color::rgb(20, 54, 124));
        surf.draw_rounded_outline(fr, 10, Color::rgb(78, 134, 228));

        // Base feet accents
        surf.fill_rounded_rect(Rect::from_xywh(fr.left - 6, fr.bottom - 10, 26, 12), 4, Color::rgb(24, 62, 136));
        surf.fill_rounded_rect(Rect::from_xywh(fr.right - 20, fr.bottom - 10, 26, 12), 4, Color::rgb(24, 62, 136));

        for r in 0..C4_ROWS as u8 {
            for col in 0..C4_COLS as u8 {
                let cx = C4_ORIGIN_X + (col as i32) * C4_CELL_W + C4_CELL_W / 2;
                let cy = C4_ORIGIN_Y + (r as i32) * C4_CELL_H + C4_CELL_H / 2;
                // Recessed slot bezel
                surf.fill_circle(cx, cy, 23, Color::rgb(14, 34, 78), fr);
                surf.fill_circle(cx, cy, 21, Color::rgb(13, 19, 32), fr);

                let v = self.doc.connect4.cell(col, r);
                if v == 1 {
                    // Ruby Red disc
                    surf.fill_circle(cx, cy, 20, Color::rgb(180, 24, 34), fr);
                    surf.fill_circle(cx, cy, 17, Color::rgb(228, 46, 56), fr);
                    draw_ring(surf, cx, cy, 13, 2, Color::rgb(246, 104, 112), fr);
                    surf.fill_circle(cx - 5, cy - 6, 4, Color::rgb(254, 178, 182), fr);
                } else if v == 2 {
                    // Burnished Gold disc
                    surf.fill_circle(cx, cy, 20, Color::rgb(190, 136, 10), fr);
                    surf.fill_circle(cx, cy, 17, Color::rgb(242, 190, 24), fr);
                    draw_ring(surf, cx, cy, 13, 2, Color::rgb(252, 224, 96), fr);
                    surf.fill_circle(cx - 5, cy - 6, 4, Color::rgb(254, 249, 195), fr);
                } else if self.doc.show_guides {
                    // Show landing preview dot in hovered column
                    if self.hover_cell.map(|x| x.0) == Some(col)
                        && drop_row(&self.doc.connect4.board, col) == Some(r)
                    {
                        let gcol = if self.doc.connect4.turn == Player::P1 {
                            Color::rgb(228, 46, 56)
                        } else {
                            Color::rgb(242, 190, 24)
                        };
                        fill_circle_alpha(surf, cx, cy, 12, gcol, 90, fr);
                    }
                }
            }
        }

        // Last drop ring
        if let Some((lc, lr)) = self.doc.connect4.last_move {
            let cx = C4_ORIGIN_X + (lc as i32) * C4_CELL_W + C4_CELL_W / 2;
            let cy = C4_ORIGIN_Y + (lr as i32) * C4_CELL_H + C4_CELL_H / 2;
            draw_ring(surf, cx, cy, 10, 2, Color::rgb(255, 255, 255), fr);
        }

        // 4-in-a-row Winning Line highlight!
        if let Some(line) = self.doc.connect4.win_line {
            for (wc, wr) in line {
                let cx = C4_ORIGIN_X + (wc as i32) * C4_CELL_W + C4_CELL_W / 2;
                let cy = C4_ORIGIN_Y + (wr as i32) * C4_CELL_H + C4_CELL_H / 2;
                draw_ring(surf, cx, cy, 22, 3, Color::rgb(254, 240, 138), fr);
                draw_ring(surf, cx, cy, 19, 2, Color::rgb(255, 255, 255), fr);
            }
        }
    }

    // ========================================================================
    // Right Tabletop Studio Sidebar (5 Cards)
    // ========================================================================

    fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_match_card(surf, p);
        self.draw_candidates_card(surf, p);
        self.draw_history_card(surf, p);
        self.draw_io_card(surf, p);
        self.draw_stats_card(surf, p);
    }

    fn draw_match_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_MATCH_RECT, p);
        let title = format!("Scoreboard  —  {}", self.doc.difficulty.long_label());
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_MATCH_RECT.left + 10,
            CARD_MATCH_RECT.top + 5,
            CARD_MATCH_RECT.width() - 20,
            &title,
            c(p.text),
            CARD_MATCH_RECT,
        );

        let (p1_top, p1_sub, p2_top, p2_sub) = match self.doc.active_game {
            GameKind::Go => {
                let sc = self.doc.go.area_score();
                (
                    format!("Black  {}", GoAreaScore::format_half(sc.black_half)),
                    format!("Cap: {}  Stones: {}", self.doc.go.black_captures, sc.black_stones),
                    format!("White  {}", GoAreaScore::format_half(sc.white_half)),
                    format!("Cap: {}  Komi +6.5", self.doc.go.white_captures),
                )
            }
            GameKind::Othello => {
                let (b, w) = self.doc.othello.counts();
                (
                    format!("Black  {b}"),
                    format!("{} legal moves", self.doc.othello.legal_moves().len()),
                    format!("White  {w}"),
                    format!("{} total discs", b + w),
                )
            }
            GameKind::Checkers => {
                let (p1, k1, p2, k2) = self.doc.checkers.counts();
                (
                    format!("Red  {p1}"),
                    format!("Kings: {k1}"),
                    format!("Slate  {p2}"),
                    format!("Kings: {k2}"),
                )
            }
            GameKind::Connect4 => {
                let (r, y) = self.doc.connect4.disc_counts();
                (
                    format!("Red  {r}"),
                    String::from("Player 1"),
                    format!("Gold  {y}"),
                    String::from(self.doc.difficulty.long_label()),
                )
            }
        };

        let turn = self.doc.active_turn();
        let active_p1 = turn == Player::P1 && !self.doc.active_status().is_finished();
        let active_p2 = turn == Player::P2 && !self.doc.active_status().is_finished();

        for (rect, top, sub, active) in [
            (SCORE_P1_RECT, p1_top, p1_sub, active_p1),
            (SCORE_P2_RECT, p2_top, p2_sub, active_p2),
        ] {
            surf.fill_rounded_rect(rect, 5, c(p.inset));
            let bcol = if active { Color::rgb(245, 174, 72) } else { c(p.line) };
            surf.draw_rounded_outline(rect, 5, bcol);
            self.draw_text_fit(surf, Weight::Bold, 12, rect.left + 6, rect.top + 2, rect.width() - 12, &top, c(p.text), rect);
            self.draw_text_fit(surf, Weight::Regular, 12, rect.left + 6, rect.top + 17, rect.width() - 12, &sub, c(p.muted), rect);
        }

        let finished = self.doc.active_status().is_finished();
        self.draw_pill(
            surf,
            PASS_BTN_RECT,
            "Pass (P)",
            false,
            self.doc.active_game == GameKind::Go && !finished,
            self.hover == Some(UiTarget::Pass),
            false,
            p,
        );
        self.draw_pill(
            surf,
            AI_STEP_BTN_RECT,
            "AI Step",
            false,
            !finished,
            self.hover == Some(UiTarget::AiStep),
            false,
            p,
        );
        self.draw_pill(
            surf,
            DEMO_BTN_RECT,
            "Demo",
            false,
            true,
            self.hover == Some(UiTarget::Demo),
            false,
            p,
        );
        self.draw_pill(
            surf,
            RESIGN_BTN_RECT,
            "Resign",
            false,
            !finished,
            self.hover == Some(UiTarget::Resign),
            false,
            p,
        );
    }

    fn draw_candidates_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_CANDS_RECT, p);
        let cands = self.doc.candidate_moves();
        let header = if let Some(col) = self.doc.selected_col_filter {
            let ch = match self.doc.active_game {
                GameKind::Go => GO_COLS.get(col as usize).copied().unwrap_or(b'?') as char,
                GameKind::Othello => OTH_COLS.get(col as usize).copied().unwrap_or(b'?') as char,
                GameKind::Checkers => CHK_COLS.get(col as usize).copied().unwrap_or(b'?') as char,
                GameKind::Connect4 => (b'1' + col) as char,
            };
            format!("Quick Moves (Col {ch} filter)")
        } else {
            format!("Quick Moves ({} tactical)", cands.len())
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_CANDS_RECT.left + 10,
            CARD_CANDS_RECT.top + 5,
            CARD_CANDS_RECT.width() - 20,
            &header,
            c(p.text),
            CARD_CANDS_RECT,
        );

        let finished = self.doc.active_status().is_finished();
        for (i, cand) in cands.iter().enumerate().take(MAX_CANDIDATES) {
            let r = layout::cand_btn_rect(i);
            let is_hint = self.doc.hint.as_ref().map(|h| h.command == cand.command).unwrap_or(false);
            let hovered = self.hover == Some(UiTarget::Candidate(i));
            self.draw_pill(surf, r, &cand.label, is_hint, !finished, hovered, true, p);
        }
        if cands.is_empty() {
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                CARD_CANDS_RECT.left + 12,
                CARD_CANDS_RECT.top + 46,
                CARD_CANDS_RECT.width() - 24,
                "Match ended - press New Game or Demo",
                c(p.muted),
                CARD_CANDS_RECT,
            );
        }
    }

    fn draw_history_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_HISTORY_RECT, p);
        let total = self.doc.active_history().len();
        let hdr = format!("Move History ({total})");
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_HISTORY_RECT.left + 10,
            CARD_HISTORY_RECT.top + 6,
            180,
            &hdr,
            c(p.text),
            CARD_HISTORY_RECT,
        );

        let can_up = self.doc.history_scroll > 0;
        let can_dn = self.doc.history_scroll + VISIBLE_HISTORY_ROWS < total;
        self.draw_pill(surf, HIST_FIRST_RECT, "|<", false, can_up, self.hover == Some(UiTarget::HistFirst), false, p);
        self.draw_pill(surf, HIST_PREV_RECT, "<", false, can_up, self.hover == Some(UiTarget::HistPrev), false, p);
        self.draw_pill(surf, HIST_NEXT_RECT, ">", false, can_dn, self.hover == Some(UiTarget::HistNext), false, p);
        self.draw_pill(surf, HIST_LAST_RECT, ">|", false, can_dn, self.hover == Some(UiTarget::HistLast), false, p);

        let vis = self.doc.visible_history_slice();
        if vis.is_empty() {
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                CARD_HISTORY_RECT.left + 10,
                CARD_HISTORY_RECT.top + 44,
                CARD_HISTORY_RECT.width() - 20,
                "No moves yet - click the board or a quick move",
                c(p.muted),
                CARD_HISTORY_RECT,
            );
            return;
        }

        for (i, entry) in vis.iter().enumerate().take(VISIBLE_HISTORY_ROWS) {
            let r = layout::hist_row_rect(i);
            let is_last = entry.ply as usize == total;
            let hovered = self.hover == Some(UiTarget::HistRow(i));
            let bg = if is_last {
                c(p.raised)
            } else if hovered {
                c(p.bar)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 4, bg);
            if is_last {
                surf.draw_rounded_outline(r, 4, Color::rgb(196, 128, 42));
            }
            let tag = entry.player.short_tag(self.doc.active_game);
            let line = if entry.detail.is_empty() {
                format!("#{:>2}  {}  {}", entry.ply, tag, entry.notation)
            } else {
                format!("#{:>2}  {}  {}  ({})", entry.ply, tag, entry.notation, entry.detail)
            };
            self.draw_text_fit(
                surf,
                if is_last { Weight::Bold } else { Weight::Regular },
                12,
                r.left + 8,
                r.top + 1,
                r.width() - 14,
                &line,
                if is_last { c(p.text) } else { c(p.muted) },
                r,
            );
        }
    }

    fn draw_io_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_IO_RECT, p);

        // Command input box
        let focused = self.doc.focus == FocusField::CommandInput;
        surf.fill_rounded_rect(CMD_INPUT_RECT, 4, c(p.inset));
        surf.draw_rounded_outline(
            CMD_INPUT_RECT,
            4,
            if focused { Color::rgb(245, 174, 72) } else { c(p.line) },
        );
        let (txt, ink) = if self.doc.command_input.is_empty() && !focused {
            let placeholder = match self.doc.active_game {
                GameKind::Go => "Cmd: play D5 | pass (/ to type)",
                GameKind::Othello => "Cmd: play D3 (/ to type)",
                GameKind::Checkers => "Cmd: move C3 D4 (/ to type)",
                GameKind::Connect4 => "Cmd: drop 4 (/ to type)",
            };
            (String::from(placeholder), c(p.muted))
        } else if focused {
            (format!("{}_", self.doc.command_input), c(p.text))
        } else {
            (self.doc.command_input.clone(), c(p.text))
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            CMD_INPUT_RECT.left + 7,
            CMD_INPUT_RECT.top + 4,
            CMD_INPUT_RECT.width() - 14,
            &txt,
            ink,
            CMD_INPUT_RECT,
        );

        self.draw_pill(surf, CMD_RUN_RECT, "Run", false, true, self.hover == Some(UiTarget::CmdRun), true, p);
        self.draw_pill(surf, EXPORT_SGF_RECT, "Export Go .sgf", false, true, self.hover == Some(UiTarget::ExportSgf), false, p);
        self.draw_pill(surf, IMPORT_SGF_RECT, "Import Go .sgf", false, true, self.hover == Some(UiTarget::ImportSgf), false, p);
        self.draw_pill(surf, SAVE_JSON_RECT, "Save .board.json", false, true, self.hover == Some(UiTarget::SaveJson), false, p);
        self.draw_pill(surf, LOAD_JSON_RECT, "Load .board.json", false, true, self.hover == Some(UiTarget::LoadJson), false, p);
    }

    fn draw_stats_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_card_bg(surf, CARD_STATS_RECT, p);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            CARD_STATS_RECT.left + 10,
            CARD_STATS_RECT.top + 5,
            155,
            "Club Record (W-L-D)",
            c(p.text),
            CARD_STATS_RECT,
        );
        self.draw_pill(surf, SAVE_STATS_RECT, "Save", false, true, self.hover == Some(UiTarget::SaveStats), false, p);
        self.draw_pill(surf, RESET_STATS_RECT, "Reset", false, true, self.hover == Some(UiTarget::ResetStats), false, p);

        let stats_line = self.doc.stats_summary_line();
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            STATS_LABEL_RECT.left,
            STATS_LABEL_RECT.top + 1,
            STATS_LABEL_RECT.width(),
            &stats_line,
            c(p.muted),
            STATS_LABEL_RECT,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let right_keys = "1-4:Games  P:Pass  H:Hint  U:Undo  N:New  /:Cmd";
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
        "BoardClub 4-in-1",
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
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("boardclub"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts,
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
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                        if win.close_btn_rect().contains_point(p.x, p.y) {
                            app.log_exit(&mut client, win.wid, "close_button");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if win.is_in_titlebar(p.x, p.y) {
                            app.win_drag = Some((p.x, p.y));
                            continue;
                        }
                        let cands = app.doc.candidate_moves().len();
                        let h_vis = app.doc.visible_history_slice().len();
                        match layout::hit_ui(p.x, p.y, cands, h_vis) {
                            Some(UiTarget::Board) => {
                                if let Some((bc, br)) =
                                    layout::screen_to_board_cell(app.doc.active_game, p.x, p.y)
                                {
                                    let ts = now_ms();
                                    let app_ref = &mut *app;
                                    if app_ref.doc.click_board_cell(bc, br, &mut app_ref.fs) {
                                        let detail = format!("({bc},{br}) {}", app_ref.doc.status);
                                        app_ref.doc.sem_log.log_human(
                                            ts,
                                            semantic::NID_BOARD,
                                            "board.click",
                                            app_ref.doc.active_game.short_code(),
                                            &detail,
                                        );
                                        redraw = true;
                                        publish_sem = true;
                                    }
                                }
                            }
                            Some(target) => {
                                app.handle_ui_click(target);
                                redraw = true;
                                publish_sem = true;
                            }
                            None => {
                                if app.doc.focus != FocusField::None {
                                    app.doc.focus = FocusField::None;
                                    redraw = true;
                                    publish_sem = true;
                                }
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let cands = app.doc.candidate_moves().len();
                            let h_vis = app.doc.visible_history_slice().len();
                            let nh = layout::hit_ui(p.x, p.y, cands, h_vis);
                            let nc = if nh == Some(UiTarget::Board) {
                                layout::screen_to_board_cell(app.doc.active_game, p.x, p.y)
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
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL if p.wheel != 0 => {
                        if CARD_HISTORY_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.history_prev();
                            } else {
                                app.doc.history_next();
                            }
                            let detail = format!("offset={}", app.doc.history_scroll);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                semantic::NID_HIST_LIST,
                                "wheel.scroll",
                                "Move History List",
                                &detail,
                            );
                            redraw = true;
                            publish_sem = true;
                        }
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
