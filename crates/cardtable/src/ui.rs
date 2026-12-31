//! CardTable 4-in-1 — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//!
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, lush emerald-felt casino tabletop dark-glass aesthetic,
//! crisp custom-drawn playing cards (ivory fronts, crimson/obsidian vector suit emblems,
//! royal diamond-lattice card backs, glowing selection & hint highlights), strict
//! `uitk::fonts::text_width` zero-overflow truncation, and full OS-Native Semantic UI.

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
    MK_RBUTTON, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_ESCAPE, VK_RETURN, VK_SPACE, WS_VISIBLE,
};

use crate::blackjack::{format_hand_val, BjOutcome, BjPhase};
use crate::cards::{Card, FocusField, GameKind, PileRef, Suit};
use crate::engine::{now_ms, CardTableDoc};
use crate::freecell::{FC_CASCADES, FC_CELLS, FC_FOUNDATIONS};
use crate::klondike::{KlondikeDraw, KL_COLS, KL_FOUNDATIONS};
use crate::layout::{
    self, UiTarget, AUTO_BTN_RECT, BJ_DEALER_RECT, BJ_PLAYER_RECT, BJ_POT_RECT, CARD_HUD_RECT,
    CARD_IO_RECT, CARD_MOVES_RECT, CARD_STATS_RECT, CMD_INPUT_RECT, CMD_RUN_RECT, FC_CARD_H,
    FELT_RECT, HINT_BTN_RECT, KL_CARD_H, KL_CARD_W, LOAD_BTN_RECT, MAX_SMART_MOVES, METRIC_1_RECT,
    METRIC_2_RECT, NEW_BTN_RECT, QUICK_STRIP_COUNT, RESET_STATS_RECT, SAVE_BTN_RECT,
    SAVE_STATS_RECT, SP_CARD_H, STATS_LINE1_RECT, STATS_LINE2_RECT, STATUS_RECT, TABLE_AUX1_RECT,
    TABLE_AUX2_RECT, TABLE_BANNER_RECT, TABLE_PANEL_RECT, TOPBAR_RECT, UNDO_BTN_RECT,
    VISIBLE_LOG_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::semantic;
use crate::spider::{SpiderMode, SP_COLS, SP_TARGET_RUNS};

const DOUBLE_CLICK_NS: u64 = 400_000_000;

// Signature emerald felt & playing card palette (pure integer RGB)
const FELT_DARK: Color = Color::rgb(9, 52, 33);
const FELT_MID: Color = Color::rgb(13, 74, 46);
const FELT_CENTER: Color = Color::rgb(18, 92, 57);
const FELT_WELL: Color = Color::rgb(7, 40, 26);
const FELT_WELL_RIM: Color = Color::rgb(34, 118, 76);
const WOOD_RIM: Color = Color::rgb(64, 38, 22);
const GOLD_TRIM: Color = Color::rgb(212, 174, 88);
const GOLD_BRIGHT: Color = Color::rgb(255, 214, 72);
const HINT_SRC_COL: Color = Color::rgb(64, 232, 200);
const HINT_DST_COL: Color = Color::rgb(255, 192, 62);

const CARD_IVORY: Color = Color::rgb(251, 248, 240);
const CARD_COURT_BG: Color = Color::rgb(250, 244, 228);
const CARD_EDGE: Color = Color::rgb(188, 182, 166);
const CARD_SHADOW: Color = Color::rgb(6, 28, 17);
const CRIMSON_SUIT: Color = Color::rgb(204, 32, 48);
const OBSIDIAN_SUIT: Color = Color::rgb(24, 28, 38);

const BACK_NAVY: Color = Color::rgb(22, 46, 94);
const BACK_LATTICE: Color = Color::rgb(44, 82, 152);
const BACK_GOLD: Color = Color::rgb(220, 182, 92);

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

/// Draw a horizontal scanline clipped to `clip` & surface bounds.
#[inline]
fn hline(surf: &mut SurfaceMut<'_>, x0: i32, x1: i32, y: i32, color: Color, clip: Rect) {
    if x1 < x0 {
        return;
    }
    let r = Rect::new(x0, y, x1 + 1, y + 1).intersect(clip).intersect(surf.bounds());
    if r.width() > 0 && r.height() > 0 {
        surf.fill_rect(r, color);
    }
}

/// Draw crisp pure-integer custom vector suit emblem (`Spades`, `Hearts`, `Clubs`, `Diamonds`)
/// centered at `(cx, cy)` with half-size `s` pixels.
fn draw_suit_emblem(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    s: i32,
    suit: Suit,
    clip: Rect,
) {
    let s = s.max(4);
    let col = if suit.is_red() { CRIMSON_SUIT } else { OBSIDIAN_SUIT };
    match suit {
        Suit::Diamonds => {
            for dy in -s..=s {
                let hw = ((s - dy.abs()) * 78) / 100;
                hline(surf, cx - hw, cx + hw, cy + dy, col, clip);
            }
        }
        Suit::Hearts => {
            let lobe_r = ((s * 48) / 100).max(2);
            let lx = (s * 42) / 100;
            let ly = cy - (s * 24) / 100;
            surf.fill_circle(cx - lx, ly, lobe_r, col, clip);
            surf.fill_circle(cx + lx, ly, lobe_r, col, clip);
            // Tapered lower V body
            let y_top = cy - (s * 10) / 100;
            let y_bot = cy + s;
            let span = (y_bot - y_top).max(1);
            let max_hw = (s * 88) / 100;
            for y in y_top..=y_bot {
                let hw = (max_hw * (y_bot - y)) / span;
                hline(surf, cx - hw, cx + hw, y, col, clip);
            }
        }
        Suit::Spades => {
            // Upward pointed leaf
            let y_top = cy - s;
            let y_mid = cy + (s * 16) / 100;
            let span = (y_mid - y_top).max(1);
            let max_hw = (s * 88) / 100;
            for y in y_top..=y_mid {
                let hw = (max_hw * (y - y_top)) / span;
                hline(surf, cx - hw, cx + hw, y, col, clip);
            }
            // Lower rounded lobes
            let lobe_r = ((s * 44) / 100).max(2);
            let lx = (s * 42) / 100;
            let ly = cy + (s * 20) / 100;
            surf.fill_circle(cx - lx, ly, lobe_r, col, clip);
            surf.fill_circle(cx + lx, ly, lobe_r, col, clip);
            // Flared pedestal stem
            let stem_top = cy + (s * 30) / 100;
            let stem_bot = cy + s;
            let stem_span = (stem_bot - stem_top).max(1);
            let top_w = (s * 14) / 100;
            let bot_w = ((s * 46) / 100).max(2);
            for y in stem_top..=stem_bot {
                let hw = top_w + ((bot_w - top_w) * (y - stem_top)) / stem_span;
                hline(surf, cx - hw, cx + hw, y, col, clip);
            }
        }
        Suit::Clubs => {
            let lobe_r = ((s * 44) / 100).max(2);
            let top_y = cy - (s * 42) / 100;
            let side_x = (s * 46) / 100;
            let side_y = cy + (s * 12) / 100;
            surf.fill_circle(cx, top_y, lobe_r, col, clip);
            surf.fill_circle(cx - side_x, side_y, lobe_r, col, clip);
            surf.fill_circle(cx + side_x, side_y, lobe_r, col, clip);
            // Central bridge + flared stem
            surf.fill_circle(cx, cy + (s * 2) / 100, (lobe_r * 70) / 100, col, clip);
            let stem_top = cy + (s * 24) / 100;
            let stem_bot = cy + s;
            let stem_span = (stem_bot - stem_top).max(1);
            let top_w = (s * 14) / 100;
            let bot_w = ((s * 46) / 100).max(2);
            for y in stem_top..=stem_bot {
                let hw = top_w + ((bot_w - top_w) * (y - stem_top)) / stem_span;
                hline(surf, cx - hw, cx + hw, y, col, clip);
            }
        }
    }
}

/// Draw a tiny crisp 3-pointed royal crown above J/Q/K center emblems (pure integer).
fn draw_royal_crown(surf: &mut SurfaceMut<'_>, cx: i32, cy: i32, w: i32, clip: Rect) {
    let hw = (w / 2).max(4);
    let h = (hw * 65) / 100;
    // Crown base band
    surf.fill_rect(
        Rect::new(cx - hw, cy + h / 2, cx + hw + 1, cy + h / 2 + 3).intersect(clip),
        GOLD_TRIM,
    );
    // 3 triangular peaks
    for peak_x in [cx - hw + 2, cx, cx + hw - 2] {
        for dy in 0..=h / 2 {
            let pw = (dy * 3) / 4;
            hline(surf, peak_x - pw, peak_x + pw, cy + dy, GOLD_TRIM, clip);
        }
    }
}

/// Draw a casino chip graphic (pure integer concentric circle with white edge notches).
fn draw_casino_chip(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    r: i32,
    rim_col: Color,
    inner_col: Color,
    clip: Rect,
) {
    surf.fill_circle(cx + 1, cy + 2, r, CARD_SHADOW, clip);
    surf.fill_circle(cx, cy, r, rim_col, clip);
    // 4 white edge notches (N/S/E/W)
    let notch = (r / 4).max(2);
    surf.fill_rect(Rect::new(cx - notch, cy - r, cx + notch, cy - r + 3).intersect(clip), CARD_IVORY);
    surf.fill_rect(Rect::new(cx - notch, cy + r - 3, cx + notch, cy + r).intersect(clip), CARD_IVORY);
    surf.fill_rect(Rect::new(cx - r, cy - notch, cx - r + 3, cy + notch).intersect(clip), CARD_IVORY);
    surf.fill_rect(Rect::new(cx + r - 3, cy - notch, cx + r, cy + notch).intersect(clip), CARD_IVORY);
    surf.fill_circle(cx, cy, (r * 70) / 100, inner_col, clip);
    surf.fill_circle(cx, cy, (r * 52) / 100, CARD_IVORY, clip);
    surf.fill_circle(cx, cy, (r * 44) / 100, inner_col, clip);
}

/// Draw a glowing outer selection/hint highlight around `rect`.
fn draw_glow_box(surf: &mut SurfaceMut<'_>, rect: Rect, color: Color, radius: i32) {
    let outer = Rect::new(rect.left - 2, rect.top - 2, rect.right + 2, rect.bottom + 2);
    let mid = Rect::new(rect.left - 1, rect.top - 1, rect.right + 1, rect.bottom + 1);
    surf.draw_rounded_outline(outer, radius + 2, color);
    surf.draw_rounded_outline(mid, radius + 1, color);
}

pub struct App {
    doc: CardTableDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    last_click: Option<(PileRef, u64)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let fs = NativeFs::new();
        let mut doc = CardTableDoc::new();
        doc.load_stats(&fs);
        Self {
            doc,
            fs,
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            last_click: None,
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
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "cardtable",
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
        emerald_accent: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            if emerald_accent {
                Color::rgb(20, 118, 72)
            } else {
                c(p.selection)
            }
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active {
            if emerald_accent {
                GOLD_TRIM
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
            if emerald_accent {
                Color::rgb(252, 248, 236)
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

    fn draw_sidebar_card(&self, surf: &mut SurfaceMut<'_>, rect: Rect, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(rect, 7, c(p.surface));
        surf.draw_rounded_outline(rect, 7, c(p.line));
    }

    // ========================================================================
    // Crisp Custom-Drawn Playing Cards
    // ========================================================================

    fn draw_empty_slot(&self, surf: &mut SurfaceMut<'_>, rect: Rect, label: &str, suit_hint: Option<Suit>) {
        surf.fill_rounded_rect(rect, 6, FELT_WELL);
        surf.draw_rounded_outline(rect, 6, FELT_WELL_RIM);
        if let Some(s) = suit_hint {
            // Subtle watermark emblem inside foundation slot
            let cx = rect.left + rect.width() / 2;
            let cy = rect.top + rect.height() / 2 - 4;
            let inner = Rect::new(rect.left + 4, rect.top + 4, rect.right - 4, rect.bottom - 4);
            draw_suit_emblem(surf, cx, cy, (rect.width() / 6).clamp(7, 11), s, inner);
            surf.fill_rect_alpha(inner, FELT_WELL, 165);
        }
        if !label.is_empty() {
            self.draw_centered_text_fit(surf, Weight::Bold, 12, rect, label, Color::rgb(96, 170, 128));
        }
    }

    fn draw_card_back(&self, surf: &mut SurfaceMut<'_>, rect: Rect, show_medallion: bool) {
        let radius = if rect.width() >= 68 { 6 } else { 5 };
        // Drop shadow
        surf.fill_rounded_rect(
            Rect::from_xywh(rect.left + 2, rect.top + 2, rect.width(), rect.height()),
            radius,
            CARD_SHADOW,
        );
        // Ivory outer border
        surf.fill_rounded_rect(rect, radius, CARD_IVORY);
        surf.draw_rounded_outline(rect, radius, CARD_EDGE);

        // Royal sapphire interior
        let inner = Rect::new(rect.left + 3, rect.top + 3, rect.right - 3, rect.bottom - 3);
        if inner.width() <= 6 || inner.height() <= 6 {
            return;
        }
        surf.fill_rounded_rect(inner, (radius - 2).max(2), BACK_NAVY);

        // Crisp royal diamond lattice pattern (pure integer)
        let pat = Rect::new(inner.left + 2, inner.top + 2, inner.right - 2, inner.bottom - 2)
            .intersect(surf.bounds());
        for y in pat.top..pat.bottom {
            let dy = y - pat.top;
            for x in pat.left..pat.right {
                let dx = x - pat.left;
                let a = (dx + dy).rem_euclid(8);
                let b = (dx - dy).rem_euclid(8);
                if a == 0 && b == 0 {
                    surf.put_rgb(x, y, BACK_GOLD);
                } else if a == 0 || b == 0 {
                    surf.put_rgb(x, y, BACK_LATTICE);
                }
            }
        }

        // Gold inner filigree frame
        let frame = Rect::new(inner.left + 2, inner.top + 2, inner.right - 2, inner.bottom - 2);
        surf.draw_rounded_outline(frame, 2, BACK_GOLD);

        // Central gold diamond crest on full-height backs
        if show_medallion && rect.height() >= 70 {
            let cx = rect.left + rect.width() / 2;
            let cy = rect.top + rect.height() / 2;
            let s = (rect.width() / 6).clamp(7, 12);
            for dy in -s..=s {
                let hw = ((s - dy.abs()) * 78) / 100;
                hline(surf, cx - hw, cx + hw, cy + dy, BACK_GOLD, frame);
            }
            let s2 = (s - 3).max(2);
            for dy in -s2..=s2 {
                let hw = ((s2 - dy.abs()) * 78) / 100;
                hline(surf, cx - hw, cx + hw, cy + dy, BACK_NAVY, frame);
            }
        }
    }

    fn draw_card_face(&self, surf: &mut SurfaceMut<'_>, rect: Rect, card: Card, exposed_full: bool) {
        let radius = if rect.width() >= 68 { 6 } else { 5 };
        let compact = rect.width() <= 58;
        let is_court = card.rank >= 11;
        let bg = if is_court { CARD_COURT_BG } else { CARD_IVORY };
        let ink = if card.suit.is_red() { CRIMSON_SUIT } else { OBSIDIAN_SUIT };

        // Soft drop shadow
        surf.fill_rounded_rect(
            Rect::from_xywh(rect.left + 2, rect.top + 2, rect.width(), rect.height()),
            radius,
            CARD_SHADOW,
        );
        // Ivory body + crisp edge
        surf.fill_rounded_rect(rect, radius, bg);
        surf.draw_rounded_outline(rect, radius, CARD_EDGE);

        // Subtle gold inner border on court cards (J/Q/K) & Aces
        if exposed_full && (is_court || card.rank == 1) {
            let trim = Rect::new(rect.left + 4, rect.top + 19, rect.right - 4, rect.bottom - 5);
            if trim.width() > 16 && trim.height() > 24 {
                surf.draw_rounded_outline(trim, 3, Color::rgb(228, 198, 126));
            }
        }

        // Top-left bold rank index (always legible in overlapped cascades!)
        let rank_px: u16 = if compact { 12 } else { 13 };
        let rank_s = card.rank_label();
        let rank_x = rect.left + if compact { 4 } else { 5 };
        let rank_y = rect.top + 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, rank_px, rank_x, rank_y, rank_s, ink, rect);

        // Top-right crisp vector suit icon (always visible even in tightly overlapped cascades!)
        let corner_s = if compact { 5 } else { 6 };
        let corner_cx = rect.right - corner_s - if compact { 4 } else { 5 };
        let corner_cy = rect.top + corner_s + 4;
        draw_suit_emblem(surf, corner_cx, corner_cy, corner_s, card.suit, rect);

        if exposed_full {
            let cx = rect.left + rect.width() / 2;
            let cy = rect.top + rect.height() / 2 + 5;
            let center_s = if rect.width() >= 80 {
                16
            } else if rect.width() >= 68 {
                14
            } else {
                11
            };

            if is_court {
                draw_royal_crown(surf, cx, cy - center_s - 9, center_s * 2, rect);
                draw_suit_emblem(surf, cx, cy + 3, (center_s * 85) / 100, card.suit, rect);
            } else if card.rank == 1 {
                // Ornate Ace centerpiece
                draw_suit_emblem(surf, cx, cy, center_s + 2, card.suit, rect);
            } else {
                draw_suit_emblem(surf, cx, cy, center_s, card.suit, rect);
            }

            // Bottom-right corner rank on larger exposed cards
            if !compact {
                let rw = fonts::text_width(Weight::Bold, 12, rank_s);
                let bx = rect.right - rw - 5;
                let by = rect.bottom - FONT_H - 1;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, bx, by, rank_s, ink, rect);
            }
        }
    }

    fn draw_card(&self, surf: &mut SurfaceMut<'_>, rect: Rect, card: Card, exposed_full: bool) {
        if card.face_up {
            self.draw_card_face(surf, rect, card, exposed_full);
        } else {
            self.draw_card_back(surf, rect, exposed_full);
        }
    }

    // ========================================================================
    // Event Handling
    // ========================================================================

    fn handle_ui_click(&mut self, target: UiTarget, secondary: bool) {
        let ts = now_ms();
        match target {
            UiTarget::GameTab(i) => {
                let g = GameKind::from_index(i);
                self.doc.switch_game(g);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TAB_BASE + i as u32,
                    "tab.select",
                    g.tab_label(),
                    "switch game",
                );
            }
            UiTarget::ModeBtn(i) => {
                self.doc.set_mode(i, &mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_MODE_BASE + i as u32,
                    "mode",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::AutoBtn => {
                self.doc.auto_foundation(&mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_AUTO,
                    "auto",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::HintBtn => {
                self.doc.compute_hint();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_HINT,
                    "hint",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::UndoBtn => {
                self.doc.undo();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_UNDO,
                    "undo",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::NewBtn => {
                self.doc.new_deal(&mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_NEW_DEAL,
                    "new_deal",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::TableAux1 => {
                self.doc.handle_table_aux(0, &mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TABLE_AUX1,
                    "aux1",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::TableAux2 => {
                self.doc.handle_table_aux(1, &mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TABLE_AUX2,
                    "aux2",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::QuickStrip(i) => {
                self.doc.handle_quick_strip(i, &mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_QUICK_BASE + i as u32,
                    "quick",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::PrimaryAct(i) => {
                self.doc.handle_primary_act(i, &mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_PRIMARY_BASE + i as u32,
                    "primary",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::SmartMove(i) => {
                self.doc.invoke_smart_move(i, &mut self.fs);
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SMART_BASE + i as u32,
                    "smart_move",
                    self.doc.active_game.tab_label(),
                    &detail,
                );
            }
            UiTarget::LogRow(i) => {
                let logs = self.doc.recent_logs();
                if let Some(entry) = logs.get(i) {
                    self.doc.status = format!("Log #{}: {}", entry.seq, entry.text);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_LOG_BASE + i as u32,
                        "log.select",
                        "Move Log",
                        &entry.text,
                    );
                }
            }
            UiTarget::CmdInput => {
                self.doc.focus = FocusField::CommandInput;
                self.doc.status = String::from("Command: draw / auto / hit / stand / double / bet 50 / c2 c5");
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CMD_INPUT,
                    "focus",
                    "Card Command",
                    "editing",
                );
            }
            UiTarget::CmdRun => {
                let cmd = self.doc.command_input.clone();
                if semantic::execute_command(&mut self.doc, &mut self.fs, &cmd)
                    == app_semantic::SemanticOutcome::Ok
                {
                    self.doc.command_input.clear();
                    self.doc.sem_log.log_cmd(
                        ts,
                        LogActor::Human,
                        0,
                        "run",
                        self.doc.active_game.tab_label(),
                        &cmd,
                    );
                }
                self.doc.focus = FocusField::None;
            }
            UiTarget::SaveGame => {
                if let Err(e) = self.doc.save_game(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::LoadGame => {
                if let Err(e) = self.doc.load_game(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::SaveStats => self.doc.save_stats(&mut self.fs),
            UiTarget::ResetStats => self.doc.reset_stats(&mut self.fs),
            UiTarget::FeltPile(pile) => {
                self.doc.focus = FocusField::None;
                if secondary {
                    if !self.doc.double_click_pile(pile, &mut self.fs) {
                        self.doc.click_pile(pile, &mut self.fs);
                    }
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TABLE_BANNER,
                        "pile.rclick",
                        self.doc.active_game.tab_label(),
                        &detail,
                    );
                    self.last_click = None;
                    return;
                }
                let now = syscall::clock_ns();
                let is_double = self
                    .last_click
                    .map_or(false, |(prev, t)| prev == pile && now.saturating_sub(t) <= DOUBLE_CLICK_NS);
                if is_double && self.doc.double_click_pile(pile, &mut self.fs) {
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TABLE_BANNER,
                        "pile.dblclick",
                        self.doc.active_game.tab_label(),
                        &detail,
                    );
                    self.last_click = None;
                } else {
                    self.doc.click_pile(pile, &mut self.fs);
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_TABLE_BANNER,
                        "pile.click",
                        self.doc.active_game.tab_label(),
                        &detail,
                    );
                    self.last_click = Some((pile, now));
                }
            }
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32) -> bool {
        let ts = now_ms();
        if self.doc.focus == FocusField::CommandInput {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    self.doc.status = String::from("Command input cancelled");
                    self.doc.sem_log.log_human(ts, semantic::NID_CMD_INPUT, "key.esc", "Card Command", "cancel");
                    return true;
                }
                VK_RETURN => {
                    let cmd = self.doc.command_input.clone();
                    if semantic::execute_command(&mut self.doc, &mut self.fs, &cmd)
                        == app_semantic::SemanticOutcome::Ok
                    {
                        self.doc.command_input.clear();
                        self.doc.sem_log.log_cmd(
                            ts,
                            LogActor::Human,
                            0,
                            "enter",
                            self.doc.active_game.tab_label(),
                            &cmd,
                        );
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    self.doc.command_input.pop();
                    return true;
                }
                _ => {
                    if let Some(ch) = vk_to_ascii(vk, modifiers) {
                        if (0x20..0x7F).contains(&ch) && self.doc.command_input.len() < 48 {
                            self.doc.command_input.push(ch as char);
                            return true;
                        }
                    }
                    return false;
                }
            }
        }

        if vk == VK_ESCAPE {
            self.doc.selected = None;
            self.doc.hint = None;
            self.doc.status = String::from("Selection cleared");
            self.doc.sem_log.log_human(ts, semantic::NID_TABLE_BANNER, "key.esc", "cardtable", "clear");
            return true;
        }
        if vk == VK_SPACE {
            match self.doc.active_game {
                GameKind::Klondike => { self.doc.handle_table_aux(0, &mut self.fs); }
                GameKind::Spider => { self.doc.handle_table_aux(0, &mut self.fs); }
                GameKind::Blackjack => { self.doc.handle_primary_act(0, &mut self.fs); }
                GameKind::FreeCell => { self.doc.auto_foundation(&mut self.fs); }
            }
            let detail = self.doc.status.clone();
            self.doc.sem_log.log_human(ts, semantic::NID_TABLE_BANNER, "key.space", self.doc.active_game.tab_label(), &detail);
            return true;
        }

        if (modifiers & MOD_CTRL) != 0 {
            if let Some(ch) = vk_to_ascii(vk, 0) {
                match ch.to_ascii_lowercase() {
                    b'z' => {
                        self.doc.undo();
                        let detail = self.doc.status.clone();
                        self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "key.ctrl_z", "cardtable", &detail);
                        return true;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_game(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if let Some(ch) = vk_to_ascii(vk, modifiers) {
            match ch.to_ascii_lowercase() {
                b'1' => {
                    self.doc.switch_game(GameKind::Klondike);
                    self.doc.sem_log.log_human(ts, semantic::NID_TAB_BASE, "key.1", "Klondike", "switch");
                    return true;
                }
                b'2' => {
                    self.doc.switch_game(GameKind::FreeCell);
                    self.doc.sem_log.log_human(ts, semantic::NID_TAB_BASE + 1, "key.2", "FreeCell", "switch");
                    return true;
                }
                b'3' => {
                    self.doc.switch_game(GameKind::Spider);
                    self.doc.sem_log.log_human(ts, semantic::NID_TAB_BASE + 2, "key.3", "Spider", "switch");
                    return true;
                }
                b'4' => {
                    self.doc.switch_game(GameKind::Blackjack);
                    self.doc.sem_log.log_human(ts, semantic::NID_TAB_BASE + 3, "key.4", "Blackjack", "switch");
                    return true;
                }
                b'n' => {
                    self.doc.new_deal(&mut self.fs);
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_NEW_DEAL, "key.n", self.doc.active_game.tab_label(), &detail);
                    return true;
                }
                b'h' => {
                    self.doc.compute_hint();
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_HINT, "key.h", self.doc.active_game.tab_label(), &detail);
                    return true;
                }
                b'u' => {
                    self.doc.undo();
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "key.u", self.doc.active_game.tab_label(), &detail);
                    return true;
                }
                b'a' => {
                    self.doc.auto_foundation(&mut self.fs);
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_AUTO, "key.a", self.doc.active_game.tab_label(), &detail);
                    return true;
                }
                b'd' => {
                    match self.doc.active_game {
                        GameKind::Blackjack => { self.doc.click_pile(PileRef::BjAction(0), &mut self.fs); }
                        GameKind::Klondike => { self.doc.click_pile(PileRef::Stock, &mut self.fs); }
                        GameKind::Spider => { self.doc.click_pile(PileRef::Stock, &mut self.fs); }
                        GameKind::FreeCell => { self.doc.auto_foundation(&mut self.fs); }
                    }
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_TABLE_BANNER, "key.d", self.doc.active_game.tab_label(), &detail);
                    return true;
                }
                b's' if self.doc.active_game == GameKind::Blackjack => {
                    self.doc.click_pile(PileRef::BjAction(2), &mut self.fs);
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_FELT_BASE + 5, "key.s", "Blackjack", &detail);
                    return true;
                }
                b'x' if self.doc.active_game == GameKind::Blackjack => {
                    self.doc.click_pile(PileRef::BjAction(3), &mut self.fs);
                    let detail = self.doc.status.clone();
                    self.doc.sem_log.log_human(ts, semantic::NID_FELT_BASE + 6, "key.x", "Blackjack", &detail);
                    return true;
                }
                b'/' => {
                    self.doc.focus = FocusField::CommandInput;
                    self.doc.status = String::from("Command mode active — type command + Enter");
                    self.doc.sem_log.log_human(ts, semantic::NID_CMD_INPUT, "key.slash", "Card Command", "focus");
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn hit_all(&self, x: i32, y: i32) -> Option<UiTarget> {
        let smart_n = self.doc.visible_smart_moves().len();
        let log_n = self.doc.recent_logs().len();
        if let Some(t) = layout::hit_chrome_ui(x, y, smart_n, log_n) {
            return Some(t);
        }
        layout::hit_felt(
            self.doc.active_game,
            &self.doc.klondike.tableau,
            &self.doc.freecell.cascades,
            &self.doc.spider.columns,
            x,
            y,
        )
        .map(UiTarget::FeltPile)
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match self.hit_all(x, y) {
            Some(UiTarget::CmdInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Full Frame Rendering
    // ========================================================================

    pub fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme = desktop_theme();
        let palette = theme.palette();
        let mut surf = client.surface_mut(win);
        let full = surf.bounds();
        surf.fill_rect(full, c(palette.inset));
        widgets::draw_window_frame(&mut surf, &self.font, "CardTable 4-in-1", win.active, true);

        self.draw_topbar(&mut surf, &palette);
        self.draw_table_stage(&mut surf, &palette);
        self.draw_sidebar(&mut surf, &palette);
        self.draw_status_bar(&mut surf, &palette);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_topbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOPBAR_RECT, c(p.surface));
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

        let (m0, m0_on, m1, m1_on) = match self.doc.active_game {
            GameKind::Klondike => (
                "Draw 1",
                self.doc.klondike.draw_mode == KlondikeDraw::One,
                "Draw 3",
                self.doc.klondike.draw_mode == KlondikeDraw::Three,
            ),
            GameKind::FreeCell => (
                "Safe Auto",
                self.doc.freecell.safe_auto,
                "Fast Auto",
                !self.doc.freecell.safe_auto,
            ),
            GameKind::Spider => (
                "1-Suit",
                self.doc.spider.mode == SpiderMode::OneSuit,
                "2-Suit",
                self.doc.spider.mode == SpiderMode::TwoSuit,
            ),
            GameKind::Blackjack => ("Bet -$25", false, "Bet +$25", false),
        };
        self.draw_pill(surf, layout::mode_btn_rect(0), m0, m0_on, true, self.hover == Some(UiTarget::ModeBtn(0)), false, p);
        self.draw_pill(surf, layout::mode_btn_rect(1), m1, m1_on, true, self.hover == Some(UiTarget::ModeBtn(1)), false, p);

        self.draw_pill(surf, AUTO_BTN_RECT, "Auto (A)", false, true, self.hover == Some(UiTarget::AutoBtn), false, p);
        self.draw_pill(surf, HINT_BTN_RECT, "Hint (H)", self.doc.hint.is_some(), true, self.hover == Some(UiTarget::HintBtn), true, p);
        self.draw_pill(surf, UNDO_BTN_RECT, "Undo (U)", false, self.doc.can_undo(), self.hover == Some(UiTarget::UndoBtn), false, p);
        self.draw_pill(surf, NEW_BTN_RECT, "New (N)", false, true, self.hover == Some(UiTarget::NewBtn), false, p);
    }

    fn draw_felt_surface(&self, surf: &mut SurfaceMut<'_>) {
        // Mahogany casino rail rim + gold trim + layered lush emerald baize
        surf.fill_rounded_rect(FELT_RECT, 10, WOOD_RIM);
        let felt_outer = Rect::new(
            FELT_RECT.left + 3,
            FELT_RECT.top + 3,
            FELT_RECT.right - 3,
            FELT_RECT.bottom - 3,
        );
        surf.fill_rounded_rect(felt_outer, 8, FELT_DARK);
        let felt_mid = Rect::new(
            felt_outer.left + 10,
            felt_outer.top + 10,
            felt_outer.right - 10,
            felt_outer.bottom - 10,
        );
        surf.fill_rounded_rect(felt_mid, 8, FELT_MID);
        let felt_hi = Rect::new(
            felt_mid.left + 36,
            felt_mid.top + 28,
            felt_mid.right - 36,
            felt_mid.bottom - 28,
        );
        surf.fill_rounded_rect(felt_hi, 12, FELT_CENTER);
        surf.draw_rounded_outline(felt_outer, 8, GOLD_TRIM);
    }

    fn draw_table_stage(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        self.draw_sidebar_card(surf, TABLE_PANEL_RECT, p);

        // Header strip
        let banner = self.doc.banner_text();
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            TABLE_BANNER_RECT.left + 4,
            TABLE_BANNER_RECT.top + 3,
            TABLE_BANNER_RECT.width() - 8,
            &banner,
            c(p.text),
            TABLE_BANNER_RECT,
        );

        let (aux1, aux2) = match self.doc.active_game {
            GameKind::Klondike => (
                format!("Draw ({})", self.doc.klondike.stock.len()),
                String::from("Auto-Win"),
            ),
            GameKind::FreeCell => (
                format!("Super x{}", self.doc.freecell.display_supermove_capacity()),
                String::from("Auto-Win"),
            ),
            GameKind::Spider => (
                format!("Deal 10 ({})", self.doc.spider.deals_remaining()),
                String::from("Best Move"),
            ),
            GameKind::Blackjack => (
                format!("Deal ${}", self.doc.blackjack.bet),
                String::from("Rebuy $1k"),
            ),
        };
        let aux2_hi = match self.doc.active_game {
            GameKind::Klondike => self.doc.klondike.can_auto_complete(),
            GameKind::FreeCell => self.doc.freecell.can_auto_complete(),
            _ => false,
        };
        self.draw_pill(surf, TABLE_AUX1_RECT, &aux1, false, true, self.hover == Some(UiTarget::TableAux1), false, p);
        self.draw_pill(surf, TABLE_AUX2_RECT, &aux2, aux2_hi, true, self.hover == Some(UiTarget::TableAux2), true, p);

        // Lush emerald casino felt
        self.draw_felt_surface(surf);

        match self.doc.active_game {
            GameKind::Klondike => self.draw_klondike_felt(surf),
            GameKind::FreeCell => self.draw_freecell_felt(surf),
            GameKind::Spider => self.draw_spider_felt(surf),
            GameKind::Blackjack => self.draw_blackjack_felt(surf, p),
        }

        // Below-felt 10-slot quick strip
        let quick = self.doc.quick_strip_labels();
        for (i, &lbl) in quick.iter().enumerate().take(QUICK_STRIP_COUNT) {
            let r = layout::quick_strip_rect(i);
            let active = self.doc.active_game == GameKind::Blackjack
                && ((i == 4 && self.doc.blackjack.bet == 25)
                    || (i == 5 && self.doc.blackjack.bet == 50)
                    || (i == 6 && self.doc.blackjack.bet == 100));
            let hovered = self.hover == Some(UiTarget::QuickStrip(i));
            self.draw_pill(surf, r, lbl, active, true, hovered, active, p);
        }
    }

    fn is_hint_src(&self, pile: PileRef) -> bool {
        self.doc.hint.as_ref().map_or(false, |h| match (h.src, pile) {
            (a, b) if a == b => true,
            (PileRef::ColumnCard(sc, _), PileRef::Column(c)) => sc == c,
            _ => false,
        })
    }

    fn is_hint_dst(&self, pile: PileRef) -> bool {
        self.doc
            .hint
            .as_ref()
            .and_then(|h| h.dst)
            .map_or(false, |d| match (d, pile) {
                (a, b) if a == b => true,
                (PileRef::Column(dc), PileRef::ColumnCard(c, _)) => dc == c,
                _ => false,
            })
    }

    fn draw_klondike_felt(&self, surf: &mut SurfaceMut<'_>) {
        let kl = &self.doc.klondike;

        // 1. Stock
        let sr = layout::kl_stock_rect();
        if !kl.stock.is_empty() {
            self.draw_card_back(surf, sr, true);
            // Remaining count pill at bottom of stock
            let badge = Rect::from_xywh(sr.left + 16, sr.bottom - 20, sr.width() - 32, 16);
            surf.fill_rounded_rect(badge, 4, Color::rgb(12, 34, 24));
            self.draw_centered_text_fit(surf, Weight::Bold, 11, badge, &format!("{}", kl.stock.len()), GOLD_BRIGHT);
        } else {
            self.draw_empty_slot(surf, sr, "RECYCLE", None);
        }
        if self.is_hint_src(PileRef::Stock) {
            draw_glow_box(surf, sr, HINT_SRC_COL, 6);
        }

        // 2. Waste (shows up to 3 fanned cards in Draw-3 or top card in Draw-1)
        let wr = layout::kl_waste_rect();
        let base_w = Rect::from_xywh(wr.left, wr.top, KL_CARD_W, KL_CARD_H);
        if kl.waste.is_empty() {
            self.draw_empty_slot(surf, base_w, "WASTE", None);
        } else {
            let show_n = if kl.draw_mode == KlondikeDraw::Three {
                kl.waste.len().min(3)
            } else {
                1
            };
            let start = kl.waste.len() - show_n;
            let mut top_rect = base_w;
            for (k, &card) in kl.waste[start..].iter().enumerate() {
                let cr = Rect::from_xywh(wr.left + (k as i32) * 24, wr.top, KL_CARD_W, KL_CARD_H);
                self.draw_card_face(surf, cr, card, k + 1 == show_n);
                top_rect = cr;
            }
            if self.doc.selected == Some(PileRef::Waste) {
                draw_glow_box(surf, top_rect, GOLD_BRIGHT, 6);
            } else if self.is_hint_src(PileRef::Waste) {
                draw_glow_box(surf, top_rect, HINT_SRC_COL, 6);
            }
        }

        // 3. 4 Foundations
        for f in 0..KL_FOUNDATIONS {
            let fr = layout::kl_foundation_rect(f);
            if let Some(&top) = kl.foundations[f].last() {
                self.draw_card_face(surf, fr, top, true);
            } else {
                self.draw_empty_slot(surf, fr, "A", Some(Suit::from_index(f)));
            }
            if self.doc.selected == Some(PileRef::Foundation(f)) {
                draw_glow_box(surf, fr, GOLD_BRIGHT, 6);
            } else if self.is_hint_dst(PileRef::Foundation(f)) {
                draw_glow_box(surf, fr, HINT_DST_COL, 6);
            }
        }

        // 4. 7 Tableau Columns
        for c in 0..KL_COLS {
            let col_r = layout::kl_col_rect(c);
            let cards = &kl.tableau[c];
            if cards.is_empty() {
                let slot = Rect::from_xywh(col_r.left, col_r.top, KL_CARD_W, KL_CARD_H);
                self.draw_empty_slot(surf, slot, "K", None);
                if self.is_hint_dst(PileRef::Column(c)) {
                    draw_glow_box(surf, slot, HINT_DST_COL, 6);
                }
                continue;
            }
            let sel_start = match self.doc.selected {
                Some(PileRef::ColumnCard(sc, idx)) if sc == c => Some(idx),
                Some(PileRef::Column(sc)) if sc == c => cards.iter().position(|cd| cd.face_up),
                _ => None,
            };
            let hint_src_start = self.doc.hint.as_ref().and_then(|h| match h.src {
                PileRef::ColumnCard(sc, idx) if sc == c => Some(idx),
                PileRef::Column(sc) if sc == c => cards.iter().position(|cd| cd.face_up),
                _ => None,
            });
            let mut top_rect = layout::stack_card_rect(col_r, KL_CARD_H, cards, 0);
            for (idx, &card) in cards.iter().enumerate() {
                let cr = layout::stack_card_rect(col_r, KL_CARD_H, cards, idx);
                self.draw_card(surf, cr, card, idx + 1 == cards.len());
                top_rect = cr;
            }
            if let Some(st) = sel_start {
                let first_r = layout::stack_card_rect(col_r, KL_CARD_H, cards, st);
                let bbox = Rect::new(first_r.left, first_r.top, top_rect.right, top_rect.bottom);
                draw_glow_box(surf, bbox, GOLD_BRIGHT, 6);
            } else if let Some(st) = hint_src_start {
                let first_r = layout::stack_card_rect(col_r, KL_CARD_H, cards, st);
                let bbox = Rect::new(first_r.left, first_r.top, top_rect.right, top_rect.bottom);
                draw_glow_box(surf, bbox, HINT_SRC_COL, 6);
            } else if self.is_hint_dst(PileRef::Column(c)) {
                draw_glow_box(surf, top_rect, HINT_DST_COL, 6);
            }
        }

        if kl.won {
            self.draw_win_banner(surf, "KLONDIKE VICTORY!", &format!("Final Score: {}  |  Moves: {}", kl.score, kl.moves));
        }
    }

    fn draw_freecell_felt(&self, surf: &mut SurfaceMut<'_>) {
        let fc = &self.doc.freecell;

        // 1. 4 Free Cells
        for cell in 0..FC_CELLS {
            let r = layout::fc_cell_rect(cell);
            if let Some(card) = fc.freecells[cell] {
                self.draw_card_face(surf, r, card, true);
            } else {
                self.draw_empty_slot(surf, r, "FREE", None);
            }
            if self.doc.selected == Some(PileRef::FreeCell(cell)) {
                draw_glow_box(surf, r, GOLD_BRIGHT, 5);
            } else if self.is_hint_src(PileRef::FreeCell(cell)) {
                draw_glow_box(surf, r, HINT_SRC_COL, 5);
            } else if self.is_hint_dst(PileRef::FreeCell(cell)) {
                draw_glow_box(surf, r, HINT_DST_COL, 5);
            }
        }

        // 2. 4 Foundations
        for f in 0..FC_FOUNDATIONS {
            let r = layout::fc_foundation_rect(f);
            if let Some(&top) = fc.foundations[f].last() {
                self.draw_card_face(surf, r, top, true);
            } else {
                self.draw_empty_slot(surf, r, "A", Some(Suit::from_index(f)));
            }
            if self.is_hint_dst(PileRef::Foundation(f)) {
                draw_glow_box(surf, r, HINT_DST_COL, 5);
            }
        }

        // 3. 8 Cascades
        for c in 0..FC_CASCADES {
            let col_r = layout::fc_col_rect(c);
            let cards = &fc.cascades[c];
            if cards.is_empty() {
                let slot = Rect::from_xywh(col_r.left, col_r.top, col_r.width(), FC_CARD_H);
                self.draw_empty_slot(surf, slot, "OPEN", None);
                if self.is_hint_dst(PileRef::Column(c)) {
                    draw_glow_box(surf, slot, HINT_DST_COL, 5);
                }
                continue;
            }
            let sel_start = match self.doc.selected {
                Some(PileRef::ColumnCard(sc, idx)) if sc == c => Some(idx),
                Some(PileRef::Column(sc)) if sc == c => fc.movable_tail_start(c),
                _ => None,
            };
            let hint_src_start = self.doc.hint.as_ref().and_then(|h| match h.src {
                PileRef::ColumnCard(sc, idx) if sc == c => Some(idx),
                _ => None,
            });
            let mut top_rect = layout::stack_card_rect(col_r, FC_CARD_H, cards, 0);
            for (idx, &card) in cards.iter().enumerate() {
                let cr = layout::stack_card_rect(col_r, FC_CARD_H, cards, idx);
                self.draw_card_face(surf, cr, card, idx + 1 == cards.len());
                top_rect = cr;
            }
            if let Some(st) = sel_start {
                let first_r = layout::stack_card_rect(col_r, FC_CARD_H, cards, st);
                let bbox = Rect::new(first_r.left, first_r.top, top_rect.right, top_rect.bottom);
                draw_glow_box(surf, bbox, GOLD_BRIGHT, 5);
            } else if let Some(st) = hint_src_start {
                let first_r = layout::stack_card_rect(col_r, FC_CARD_H, cards, st);
                let bbox = Rect::new(first_r.left, first_r.top, top_rect.right, top_rect.bottom);
                draw_glow_box(surf, bbox, HINT_SRC_COL, 5);
            } else if self.is_hint_dst(PileRef::Column(c)) {
                draw_glow_box(surf, top_rect, HINT_DST_COL, 5);
            }
        }

        if fc.won {
            self.draw_win_banner(surf, "FREECELL CLEARED!", &format!("Score: {}  |  Moves: {}", fc.score, fc.moves));
        }
    }

    fn draw_spider_felt(&self, surf: &mut SurfaceMut<'_>) {
        let sp = &self.doc.spider;

        // 1. Stock Deal-10 stack on top-left
        let stk_r = layout::sp_stock_rect();
        let deals = sp.deals_remaining();
        if deals > 0 {
            for k in 0..deals.min(5) {
                let cr = Rect::from_xywh(stk_r.left + (k as i32) * 14, stk_r.top, 54, SP_CARD_H);
                self.draw_card_back(surf, cr, k + 1 == deals.min(5));
            }
            let tag = Rect::from_xywh(stk_r.left + 6, stk_r.bottom - 18, 92, 16);
            surf.fill_rounded_rect(tag, 4, Color::rgb(12, 34, 24));
            self.draw_centered_text_fit(surf, Weight::Bold, 11, tag, &format!("DEAL 10 x{deals}"), GOLD_BRIGHT);
        } else {
            self.draw_empty_slot(surf, Rect::from_xywh(stk_r.left, stk_r.top, 64, SP_CARD_H), "EMPTY", None);
        }
        if self.is_hint_src(PileRef::Stock) {
            draw_glow_box(surf, stk_r, HINT_SRC_COL, 5);
        }

        // 2. 8 Completed K..A Run Slots on top-right
        let runs_r = layout::sp_runs_rect();
        for r_idx in 0..SP_TARGET_RUNS {
            let slot = Rect::from_xywh(runs_r.left + (r_idx as i32) * 56, runs_r.top, 52, SP_CARD_H);
            if let Some(&suit) = sp.completed_runs.get(r_idx) {
                self.draw_card_face(surf, slot, Card::new(suit, 13, true), true);
                surf.draw_rounded_outline(slot, 5, GOLD_TRIM);
            } else {
                self.draw_empty_slot(surf, slot, &format!("R{}", r_idx + 1), None);
            }
        }

        // 3. 10 Spider Columns
        for c in 0..SP_COLS {
            let col_r = layout::sp_col_rect(c);
            let cards = &sp.columns[c];
            if cards.is_empty() {
                let slot = Rect::from_xywh(col_r.left, col_r.top, col_r.width(), SP_CARD_H);
                self.draw_empty_slot(surf, slot, "", None);
                if self.is_hint_dst(PileRef::Column(c)) {
                    draw_glow_box(surf, slot, HINT_DST_COL, 5);
                }
                continue;
            }
            let sel_start = match self.doc.selected {
                Some(PileRef::ColumnCard(sc, idx)) if sc == c => Some(idx),
                Some(PileRef::Column(sc)) if sc == c => sp.movable_tail_start(c),
                _ => None,
            };
            let hint_src_start = self.doc.hint.as_ref().and_then(|h| match h.src {
                PileRef::ColumnCard(sc, idx) if sc == c => Some(idx),
                _ => None,
            });
            let mut top_rect = layout::stack_card_rect(col_r, SP_CARD_H, cards, 0);
            for (idx, &card) in cards.iter().enumerate() {
                let cr = layout::stack_card_rect(col_r, SP_CARD_H, cards, idx);
                self.draw_card(surf, cr, card, idx + 1 == cards.len());
                top_rect = cr;
            }
            if let Some(st) = sel_start {
                let first_r = layout::stack_card_rect(col_r, SP_CARD_H, cards, st);
                let bbox = Rect::new(first_r.left, first_r.top, top_rect.right, top_rect.bottom);
                draw_glow_box(surf, bbox, GOLD_BRIGHT, 5);
            } else if let Some(st) = hint_src_start {
                let first_r = layout::stack_card_rect(col_r, SP_CARD_H, cards, st);
                let bbox = Rect::new(first_r.left, first_r.top, top_rect.right, top_rect.bottom);
                draw_glow_box(surf, bbox, HINT_SRC_COL, 5);
            } else if self.is_hint_dst(PileRef::Column(c)) {
                draw_glow_box(surf, top_rect, HINT_DST_COL, 5);
            }
        }

        if sp.won {
            self.draw_win_banner(surf, "SPIDER COMPLETE!", &format!("8/8 Runs  |  Score: {}", sp.score));
        }
    }

    fn draw_blackjack_felt(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let bj = &self.doc.blackjack;

        // 1. Dealer zone
        surf.fill_rounded_rect(BJ_DEALER_RECT, 8, Color::rgb(10, 56, 36));
        surf.draw_rounded_outline(BJ_DEALER_RECT, 8, FELT_WELL_RIM);
        let d_pill = Rect::from_xywh(BJ_DEALER_RECT.left + 8, BJ_DEALER_RECT.top + 6, 152, 22);
        surf.fill_rounded_rect(d_pill, 5, Color::rgb(12, 34, 24));
        let d_lbl = if bj.dealer_hand.is_empty() {
            String::from("DEALER")
        } else if bj.dealer_hand.iter().all(|c| c.face_up) {
            format!("DEALER: {}", format_hand_val(bj.dealer_full_value()))
        } else {
            format!("DEALER: {} + ?", bj.dealer_visible_value().total)
        };
        self.draw_centered_text_fit(surf, Weight::Bold, 11, d_pill, &d_lbl, GOLD_BRIGHT);

        for (i, &card) in bj.dealer_hand.iter().enumerate() {
            let r = layout::bj_hand_card_rect(BJ_DEALER_RECT, bj.dealer_hand.len(), i);
            self.draw_card(surf, r, card, true);
        }

        // 2. Center casino pot & felt inscription
        surf.fill_rounded_rect(BJ_POT_RECT, 8, Color::rgb(12, 64, 41));
        surf.draw_rounded_outline(BJ_POT_RECT, 8, GOLD_TRIM);

        // Drawn casino chip stack on left of pot ribbon
        let chip_y = BJ_POT_RECT.top + BJ_POT_RECT.height() / 2;
        draw_casino_chip(surf, BJ_POT_RECT.left + 32, chip_y, 17, Color::rgb(186, 36, 48), Color::rgb(132, 20, 32), BJ_POT_RECT);
        draw_casino_chip(surf, BJ_POT_RECT.left + 58, chip_y, 17, Color::rgb(32, 96, 184), Color::rgb(20, 62, 130), BJ_POT_RECT);
        draw_casino_chip(surf, BJ_POT_RECT.left + 84, chip_y, 17, Color::rgb(28, 32, 42), GOLD_TRIM, BJ_POT_RECT);

        let rules_rect = Rect::from_xywh(BJ_POT_RECT.left + 112, BJ_POT_RECT.top + 6, 340, 20);
        self.draw_centered_text_fit(
            surf,
            Weight::Bold,
            11,
            rules_rect,
            "BLACKJACK PAYS 3 TO 2  |  DEALER HITS SOFT 17",
            GOLD_TRIM,
        );

        let banner_rect = Rect::from_xywh(BJ_POT_RECT.left + 112, BJ_POT_RECT.top + 28, 340, 24);
        let (banner_col, banner_txt) = match bj.outcome {
            BjOutcome::None => (
                Color::rgb(235, 246, 238),
                if bj.phase == BjPhase::PlayerTurn {
                    format!("ACTIVE WAGER: ${}{}", bj.active_wager, if bj.doubled { " (DOUBLED)" } else { "" })
                } else {
                    format!("PLACE YOUR BET (${}) & PRESS DEAL", bj.bet)
                },
            ),
            BjOutcome::PlayerBlackjack => (GOLD_BRIGHT, format!("BLACKJACK! 3:2 PAYOUT (+${})", bj.last_payout_delta)),
            BjOutcome::PlayerWin | BjOutcome::DealerBust => (Color::rgb(96, 245, 160), format!("{} (+${})", bj.outcome.label(), bj.last_payout_delta)),
            BjOutcome::Push => (Color::rgb(190, 215, 255), String::from("PUSH — WAGER RETURNED")),
            _ => (Color::rgb(255, 128, 128), format!("{} (-${})", bj.outcome.label(), (-bj.last_payout_delta).max(0))),
        };
        self.draw_centered_text_fit(surf, Weight::Bold, 13, banner_rect, &banner_txt, banner_col);

        let bank_badge = Rect::from_xywh(BJ_POT_RECT.right - 108, BJ_POT_RECT.top + 12, 98, 34);
        surf.fill_rounded_rect(bank_badge, 6, Color::rgb(12, 34, 24));
        surf.draw_rounded_outline(bank_badge, 6, GOLD_TRIM);
        self.draw_centered_text_fit(surf, Weight::Bold, 13, bank_badge, &format!("${}", bj.bankroll), GOLD_BRIGHT);

        // 3. Player zone
        surf.fill_rounded_rect(BJ_PLAYER_RECT, 8, Color::rgb(10, 56, 36));
        surf.draw_rounded_outline(BJ_PLAYER_RECT, 8, FELT_WELL_RIM);
        let p_pill = Rect::from_xywh(BJ_PLAYER_RECT.left + 8, BJ_PLAYER_RECT.top + 6, 152, 22);
        surf.fill_rounded_rect(p_pill, 5, Color::rgb(12, 34, 24));
        let p_lbl = if bj.player_hand.is_empty() {
            String::from("PLAYER")
        } else {
            format!("PLAYER: {}", format_hand_val(bj.player_value()))
        };
        self.draw_centered_text_fit(surf, Weight::Bold, 11, p_pill, &p_lbl, Color::rgb(148, 244, 186));

        for (i, &card) in bj.player_hand.iter().enumerate() {
            let r = layout::bj_hand_card_rect(BJ_PLAYER_RECT, bj.player_hand.len(), i);
            self.draw_card_face(surf, r, card, true);
        }

        // 4. Big Casino Action Buttons inside felt
        let actions: [(&str, bool, Color); 4] = [
            (&format!("DEAL (${})", bj.bet), bj.can_deal(), Color::rgb(26, 126, 74)),
            ("HIT", bj.can_hit(), Color::rgb(34, 108, 178)),
            ("STAND", bj.can_stand(), Color::rgb(184, 118, 28)),
            ("DOUBLE 2x", bj.can_double(), Color::rgb(164, 42, 62)),
        ];
        for (i, &(lbl, enabled, accent_bg)) in actions.iter().enumerate() {
            let r = layout::bj_action_rect(i);
            let hovered = self.hover == Some(UiTarget::FeltPile(PileRef::BjAction(i)));
            let bg = if !enabled {
                Color::rgb(18, 44, 32)
            } else if hovered {
                Color::rgb(
                    accent_bg.r.saturating_add(24),
                    accent_bg.g.saturating_add(24),
                    accent_bg.b.saturating_add(24),
                )
            } else {
                accent_bg
            };
            let border = if enabled { GOLD_TRIM } else { FELT_WELL_RIM };
            let ink = if enabled { Color::rgb(255, 252, 244) } else { c(p.muted) };
            surf.fill_rounded_rect(r, 7, bg);
            surf.draw_rounded_outline(r, 7, border);
            self.draw_centered_text_fit(surf, Weight::Bold, 13, r, lbl, ink);
            if self.is_hint_src(PileRef::BjAction(i)) {
                draw_glow_box(surf, r, HINT_SRC_COL, 7);
            }
        }
    }

    fn draw_win_banner(&self, surf: &mut SurfaceMut<'_>, title: &str, subtitle: &str) {
        let r = Rect::from_xywh(FELT_RECT.left + 112, FELT_RECT.top + 150, 370, 96);
        surf.fill_rounded_rect(r, 10, Color::rgb(12, 34, 24));
        surf.draw_rounded_outline(r, 10, GOLD_BRIGHT);
        let t_r = Rect::from_xywh(r.left + 10, r.top + 16, r.width() - 20, 30);
        let s_r = Rect::from_xywh(r.left + 10, r.top + 52, r.width() - 20, 26);
        self.draw_centered_text_fit(surf, Weight::Bold, 16, t_r, title, GOLD_BRIGHT);
        self.draw_centered_text_fit(surf, Weight::Regular, 12, s_r, subtitle, Color::rgb(230, 245, 236));
    }

    fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Card 1: Table HUD
        self.draw_sidebar_card(surf, CARD_HUD_RECT, p);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            CARD_HUD_RECT.left + 10,
            CARD_HUD_RECT.top + 6,
            220,
            "TABLE HUD & ACTIONS",
            c(p.muted),
            CARD_HUD_RECT,
        );

        let (m1_k, m1_v) = self.doc.metric_1();
        let (m2_k, m2_v) = self.doc.metric_2();
        for (rect, k, v) in [(METRIC_1_RECT, m1_k, &m1_v), (METRIC_2_RECT, m2_k, &m2_v)] {
            surf.fill_rounded_rect(rect, 5, c(p.inset));
            surf.draw_rounded_outline(rect, 5, c(p.line));
            self.draw_text_fit(surf, Weight::Regular, 10, rect.left + 6, rect.top + 2, rect.width() - 12, k, c(p.muted), rect);
            self.draw_text_fit(surf, Weight::Bold, 13, rect.left + 6, rect.top + 16, rect.width() - 12, v, GOLD_BRIGHT, rect);
        }

        let prim: [&str; 3] = match self.doc.active_game {
            GameKind::Klondike => ["Draw", "Auto-Fnd", "Auto-Win"],
            GameKind::FreeCell => ["To Free", "Auto-Fnd", "Auto-Win"],
            GameKind::Spider => ["Deal 10", "Best Move", "New Deal"],
            GameKind::Blackjack => [
                if self.doc.blackjack.phase == BjPhase::PlayerTurn { "Hit" } else { "Deal" },
                "Stand",
                "Double",
            ],
        };
        for (i, &lbl) in prim.iter().enumerate() {
            let r = layout::primary_act_rect(i);
            let hovered = self.hover == Some(UiTarget::PrimaryAct(i));
            self.draw_pill(surf, r, lbl, i == 0, true, hovered, i == 0, p);
        }

        // Card 2: Smart Legal Moves
        self.draw_sidebar_card(surf, CARD_MOVES_RECT, p);
        let all_moves_len = self.doc.smart_moves().len();
        let moves = self.doc.visible_smart_moves();
        let hdr = if self.doc.active_game == GameKind::Blackjack {
            format!("BET & ACTIONS ({})", all_moves_len)
        } else {
            format!("SMART LEGAL MOVES ({})", all_moves_len)
        };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            CARD_MOVES_RECT.left + 10,
            CARD_MOVES_RECT.top + 6,
            228,
            &hdr,
            c(p.muted),
            CARD_MOVES_RECT,
        );
        if moves.is_empty() {
            let empty_r = Rect::from_xywh(CARD_MOVES_RECT.left + 12, CARD_MOVES_RECT.top + 54, 224, 30);
            self.draw_centered_text_fit(surf, Weight::Regular, 12, empty_r, "No moves — Press New (N)", c(p.muted));
        } else {
            for (i, mv) in moves.iter().enumerate().take(MAX_SMART_MOVES) {
                let r = layout::smart_move_rect(i);
                let hovered = self.hover == Some(UiTarget::SmartMove(i));
                self.draw_pill(surf, r, &mv.label, i == 0, true, hovered, i == 0, p);
            }
        }

        // Card 3: Log, Command & Persistence
        self.draw_sidebar_card(surf, CARD_IO_RECT, p);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            CARD_IO_RECT.left + 10,
            CARD_IO_RECT.top + 5,
            228,
            "TABLE LOG & SAVE",
            c(p.muted),
            CARD_IO_RECT,
        );
        let logs = self.doc.recent_logs();
        for i in 0..VISIBLE_LOG_ROWS {
            let r = layout::log_row_rect(i);
            let txt = logs
                .get(i)
                .map(|e| format!("#{} {}", e.seq, e.text))
                .unwrap_or_else(|| String::from("—"));
            let col = if i == 0 { c(p.text) } else { c(p.muted) };
            self.draw_text_fit(surf, Weight::Regular, 11, r.left + 2, r.top, r.width() - 4, &txt, col, r);
        }

        // Command input box
        let cmd_focused = self.doc.focus == FocusField::CommandInput;
        surf.fill_rounded_rect(CMD_INPUT_RECT, 4, c(p.inset));
        surf.draw_rounded_outline(CMD_INPUT_RECT, 4, if cmd_focused { GOLD_TRIM } else { c(p.line) });
        let cmd_txt = if self.doc.command_input.is_empty() && !cmd_focused {
            "draw / hit / bet 50 / c2 c5"
        } else {
            &self.doc.command_input
        };
        let cmd_col = if self.doc.command_input.is_empty() && !cmd_focused {
            c(p.muted)
        } else {
            c(p.text)
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            CMD_INPUT_RECT.left + 6,
            CMD_INPUT_RECT.top + 4,
            CMD_INPUT_RECT.width() - 12,
            cmd_txt,
            cmd_col,
            CMD_INPUT_RECT,
        );
        self.draw_pill(surf, CMD_RUN_RECT, "Run", false, true, self.hover == Some(UiTarget::CmdRun), false, p);
        self.draw_pill(surf, SAVE_BTN_RECT, "Save Game", false, true, self.hover == Some(UiTarget::SaveGame), false, p);
        self.draw_pill(surf, LOAD_BTN_RECT, "Load Game", false, true, self.hover == Some(UiTarget::LoadGame), false, p);

        // Card 4: Career Stats
        self.draw_sidebar_card(surf, CARD_STATS_RECT, p);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            CARD_STATS_RECT.left + 10,
            CARD_STATS_RECT.top + 9,
            104,
            "CAREER STATS",
            c(p.muted),
            CARD_STATS_RECT,
        );
        self.draw_pill(surf, SAVE_STATS_RECT, "Save", false, true, self.hover == Some(UiTarget::SaveStats), false, p);
        self.draw_pill(surf, RESET_STATS_RECT, "Reset", false, true, self.hover == Some(UiTarget::ResetStats), false, p);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            STATS_LINE1_RECT.left + 2,
            STATS_LINE1_RECT.top + 2,
            STATS_LINE1_RECT.width() - 4,
            &self.doc.stats_line_1(),
            c(p.text),
            STATS_LINE1_RECT,
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            STATS_LINE2_RECT.left + 2,
            STATS_LINE2_RECT.top + 2,
            STATS_LINE2_RECT.width() - 4,
            &self.doc.stats_line_2(),
            GOLD_TRIM,
            STATS_LINE2_RECT,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let right_keys = "1-4:Games  A:Auto  H:Hint  U:Undo  N:New  /:Cmd";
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
        let max_w = (keys_x - 22).max(120);
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 4,
            max_w,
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
        "CardTable 4-in-1",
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
                    if app.handle_key(k.vk, k.modifiers) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let act_id = act.act_id;
                    let ts = now_ms();
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("cardtable"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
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
                    let inner_logs = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app.doc.sem_log.record(
                            e.ts_ms,
                            e.node_id,
                            if e.act_id != 0 { e.act_id } else { act_id },
                            e.kind,
                            e.level,
                            e.actor,
                            e.sensitive,
                            e.no_coalesce,
                            &e.verb,
                            &e.target,
                            &e.detail,
                        );
                    }
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN if (p.buttons & (MK_LBUTTON | MK_RBUTTON)) != 0 => {
                        let secondary = (p.buttons & MK_RBUTTON) != 0 && (p.buttons & MK_LBUTTON) == 0;
                        if !secondary && win.close_btn_rect().contains_point(p.x, p.y) {
                            app.log_exit(&mut client, win.wid, "close_button");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if !secondary && win.is_in_titlebar(p.x, p.y) {
                            app.win_drag = Some((p.x, p.y));
                            continue;
                        }
                        if let Some(target) = app.hit_all(p.x, p.y) {
                            app.handle_ui_click(target, secondary);
                            redraw = true;
                            publish_sem = true;
                        } else if app.doc.selected.is_some() || app.doc.focus != FocusField::None {
                            app.doc.selected = None;
                            app.doc.focus = FocusField::None;
                            redraw = true;
                            publish_sem = true;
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
                            let nh = app.hit_all(p.x, p.y);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        let ts = now_ms();
                        if CARD_IO_RECT.contains_point(p.x, p.y) {
                            let dir = if p.wheel > 0 { "up" } else { "down" };
                            if app.doc.scroll_log(dir) {
                                app.doc.sem_log.log_human(
                                    ts,
                                    semantic::NID_LOG_SCROLL,
                                    "wheel.scroll",
                                    "Move Log",
                                    dir,
                                );
                                redraw = true;
                                publish_sem = true;
                            }
                        } else if CARD_MOVES_RECT.contains_point(p.x, p.y) {
                            let dir = if p.wheel > 0 { "up" } else { "down" };
                            if app.doc.scroll_smart(dir) {
                                app.doc.sem_log.log_human(
                                    ts,
                                    semantic::NID_SMART_SCROLL,
                                    "wheel.scroll",
                                    "Smart Legal Moves",
                                    dir,
                                );
                                redraw = true;
                                publish_sem = true;
                            }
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
