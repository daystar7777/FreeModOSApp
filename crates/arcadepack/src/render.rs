//! Crisp native `uitk` / `gui_core` zero-float renderer for ArcadePack 3-in-1.

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{fonts, fonts::Weight, widgets};

use crate::engine::{
    AiDifficulty, ArcadeState, Dir2048, GameTab, GomokuGame, GomokuOutcome, HitTarget, Layout,
    PieceKind, Stone, GOMOKU_N, TETRIS_H, TETRIS_W,
};
use crate::semantic::{
    NODE_2048_BOARD, NODE_BTN_2048_DOWN, NODE_BTN_2048_LEFT, NODE_BTN_2048_RIGHT,
    NODE_BTN_2048_UP, NODE_BTN_G_2P, NODE_BTN_G_AI, NODE_BTN_G_EASY, NODE_BTN_G_HARD,
    NODE_BTN_G_HINT, NODE_BTN_G_NORM, NODE_BTN_G_UNDO, NODE_BTN_HEADER_ACT1, NODE_BTN_NEW_GAME,
    NODE_BTN_T_HARD, NODE_BTN_T_HOLD, NODE_BTN_T_LEFT, NODE_BTN_T_RIGHT, NODE_BTN_T_ROTATE,
    NODE_BTN_T_SOFT, NODE_GOMOKU_BOARD, NODE_TAB_2048, NODE_TAB_GOMOKU, NODE_TAB_TETRIS,
    NODE_TETRIS_BOARD,
};

// Cohesive high-contrast dark-arcade palette
const BG_WINDOW: Color = Color::rgb(13, 18, 30);
const HEADER_TOP: Color = Color::rgb(23, 33, 52);
const HEADER_BOT: Color = Color::rgb(16, 23, 38);
const CARD_BG: Color = Color::rgb(20, 28, 44);
const CARD_BORDER: Color = Color::rgb(46, 64, 96);
const CARD_INNER_TOP: Color = Color::rgb(32, 45, 70);
const INSET_BG: Color = Color::rgb(10, 15, 25);
const INSET_BORDER: Color = Color::rgb(38, 54, 82);

const TEXT_MAIN: Color = Color::rgb(241, 246, 252);
const TEXT_MUTED: Color = Color::rgb(148, 168, 196);
const TEXT_DIM: Color = Color::rgb(106, 126, 156);

const ACCENT_CYAN: Color = Color::rgb(56, 189, 248);
const ACCENT_CYAN_DARK: Color = Color::rgb(14, 68, 110);
const ACCENT_ORANGE: Color = Color::rgb(251, 146, 60);
const ACCENT_ORANGE_DARK: Color = Color::rgb(124, 45, 18);
const ACCENT_GREEN: Color = Color::rgb(52, 211, 153);
const ACCENT_GREEN_DARK: Color = Color::rgb(16, 84, 62);
const ACCENT_GOLD: Color = Color::rgb(250, 204, 21);
const ACCENT_SILVER: Color = Color::rgb(203, 213, 225);
const ACCENT_BRONZE: Color = Color::rgb(217, 119, 6);
const ACCENT_ROSE: Color = Color::rgb(251, 113, 133);

const BTN_TOP: Color = Color::rgb(34, 46, 70);
const BTN_BOT: Color = Color::rgb(25, 35, 54);
const BTN_HOVER_TOP: Color = Color::rgb(44, 60, 92);
const BTN_HOVER_BOT: Color = Color::rgb(32, 45, 70);
const BTN_PRESS_TOP: Color = Color::rgb(20, 28, 44);
const BTN_PRESS_BOT: Color = Color::rgb(26, 36, 56);

#[derive(Clone, Copy, Default)]
pub struct PointerState {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &ArcadeState,
    ptr: PointerState,
) {
    widgets::draw_window_frame(surf, font, "ArcadePack 3-in-1", active_win, true);

    // Paint client area below titlebar
    let bounds = surf.bounds();
    let client = Rect::new(1, uitk::TITLEBAR_H, bounds.right - 1, bounds.bottom - 1);
    surf.fill_rect(client, BG_WINDOW);

    draw_header(surf, font, active_win, state, ptr);
    draw_card(surf, Layout::STAGE_CARD);

    match state.tab {
        GameTab::Tetris => draw_tetris_stage(surf, font, active_win, state, ptr),
        GameTab::Game2048 => draw_2048_stage(surf, font, active_win, state),
        GameTab::Gomoku => draw_gomoku_stage(surf, font, active_win, state, ptr),
    }

    draw_sidebar(surf, font, active_win, state, ptr);
    draw_status_bar(surf, font, state);
}

fn tab_accent(tab: GameTab) -> (Color, Color) {
    match tab {
        GameTab::Tetris => (ACCENT_CYAN, ACCENT_CYAN_DARK),
        GameTab::Game2048 => (ACCENT_ORANGE, ACCENT_ORANGE_DARK),
        GameTab::Gomoku => (ACCENT_GREEN, ACCENT_GREEN_DARK),
    }
}

fn draw_text_centered(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    ink: Color,
) {
    let w = fonts::text_width(weight, px, text);
    let x = rect.left + ((rect.width() - w) / 2).max(2);
    let y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, px, x, y, text, ink, rect);
}

fn draw_card(surf: &mut SurfaceMut<'_>, rect: Rect) {
    surf.fill_rounded_rect(rect, 8, CARD_BG);
    // Subtle top sheen
    let sheen = Rect::new(rect.left + 8, rect.top + 1, rect.right - 8, rect.top + 2);
    surf.fill_rect(sheen, CARD_INNER_TOP);
    surf.draw_rounded_outline(rect, 8, CARD_BORDER);
}

fn draw_inset(surf: &mut SurfaceMut<'_>, rect: Rect) {
    surf.fill_rounded_rect(rect, 6, INSET_BG);
    surf.draw_rounded_outline(rect, 6, INSET_BORDER);
}

fn draw_focus_ring(surf: &mut SurfaceMut<'_>, rect: Rect, radius: i32) {
    surf.draw_rounded_outline(rect, radius, ACCENT_GOLD);
    let inner = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
    if inner.width() > 4 && inner.height() > 4 {
        surf.draw_rounded_outline(inner, (radius - 1).max(1), ACCENT_GOLD);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    target: HitTarget,
    ptr: PointerState,
    accent: Option<(Color, Color)>,
    px: u16,
    enabled: bool,
    focused: bool,
) {
    let is_hover = enabled && ptr.hover == Some(target);
    let is_press = enabled && ptr.pressed == Some(target);

    let (top, bot, border, ink) = if !enabled {
        (
            Color::rgb(20, 27, 42),
            Color::rgb(15, 21, 34),
            Color::rgb(34, 46, 68),
            TEXT_DIM,
        )
    } else if let Some((hi, lo)) = accent {
        if is_press {
            (lo, lo, hi, TEXT_MAIN)
        } else if is_hover {
            (blend_rgb(hi, lo, 150), lo, hi, TEXT_MAIN)
        } else {
            (blend_rgb(hi, lo, 95), lo, hi, TEXT_MAIN)
        }
    } else if is_press {
        (BTN_PRESS_TOP, BTN_PRESS_BOT, ACCENT_CYAN, TEXT_MAIN)
    } else if is_hover {
        (BTN_HOVER_TOP, BTN_HOVER_BOT, Color::rgb(88, 120, 168), TEXT_MAIN)
    } else {
        (BTN_TOP, BTN_BOT, CARD_BORDER, TEXT_MAIN)
    };

    surf.fill_rounded_vgrad(rect, 6, top, bot);
    surf.draw_rounded_outline(rect, 6, border);
    if focused && enabled {
        draw_focus_ring(surf, rect, 6);
    }
    draw_text_centered(surf, font, Weight::Bold, px, rect, label, ink);
}

fn blend_rgb(a: Color, b: Color, t: u32) -> Color {
    let inv = 255 - t;
    Color::rgb(
        ((a.r as u32 * t + b.r as u32 * inv) / 255) as u8,
        ((a.g as u32 * t + b.g as u32 * inv) / 255) as u8,
        ((a.b as u32 * t + b.b as u32 * inv) / 255) as u8,
    )
}

// ============================================================================
// Header Bar & Game Tabs
// ============================================================================

fn draw_header(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &ArcadeState,
    ptr: PointerState,
) {
    let hdr = Layout::HEADER_BAR;
    surf.fill_vgrad_rect(hdr, HEADER_TOP, HEADER_BOT);
    surf.fill_rect(
        Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom),
        CARD_BORDER,
    );

    // Brand badge ("3IN1")
    surf.fill_rounded_vgrad(
        Layout::BRAND_PILL,
        6,
        Color::rgb(234, 88, 12),
        Color::rgb(154, 52, 18),
    );
    surf.draw_rounded_outline(Layout::BRAND_PILL, 6, ACCENT_ORANGE);
    draw_text_centered(
        surf,
        font,
        Weight::Bold,
        14,
        Layout::BRAND_PILL,
        "3-IN-1",
        TEXT_MAIN,
    );

    // Game tabs
    let tabs = [
        (GameTab::Tetris, Layout::TAB_TETRIS, HitTarget::TabTetris, NODE_TAB_TETRIS, "1  Tetris"),
        (GameTab::Game2048, Layout::TAB_2048, HitTarget::Tab2048, NODE_TAB_2048, "2  2048"),
        (
            GameTab::Gomoku,
            Layout::TAB_GOMOKU,
            HitTarget::TabGomoku,
            NODE_TAB_GOMOKU,
            "3  Gomoku 오목",
        ),
    ];
    for (tab, rect, hit, node_id, label) in tabs {
        let selected = state.tab == tab;
        let hovered = ptr.hover == Some(hit);
        let focused = active_win && state.focused_node == node_id;
        let (acc, acc_dark) = tab_accent(tab);
        if selected {
            surf.fill_rounded_vgrad(rect, 6, blend_rgb(acc, acc_dark, 80), acc_dark);
            surf.draw_rounded_outline(rect, 6, acc);
            // Bright bottom indicator strip
            surf.fill_rect(
                Rect::new(rect.left + 10, rect.bottom - 3, rect.right - 10, rect.bottom - 1),
                acc,
            );
            if focused {
                draw_focus_ring(surf, rect, 6);
            }
            draw_text_centered(surf, font, Weight::Bold, 14, rect, label, TEXT_MAIN);
        } else {
            let bg = if hovered {
                Color::rgb(32, 44, 68)
            } else {
                Color::rgb(20, 28, 44)
            };
            surf.fill_rounded_rect(rect, 6, bg);
            surf.draw_rounded_outline(
                rect,
                6,
                if hovered { acc } else { Color::rgb(42, 58, 86) },
            );
            if focused {
                draw_focus_ring(surf, rect, 6);
            }
            draw_text_centered(
                surf,
                font,
                Weight::Regular,
                14,
                rect,
                label,
                if hovered { TEXT_MAIN } else { TEXT_MUTED },
            );
        }
    }

    // Header Action 1 (Pause/Resume or Undo)
    let (act1_label, act1_enabled) = match state.tab {
        GameTab::Tetris => (
            if state.tetris.paused { "Resume" } else { "Pause" },
            !state.tetris.game_over,
        ),
        GameTab::Game2048 => ("Undo", state.g2048.can_undo()),
        GameTab::Gomoku => ("Undo", !state.gomoku.history.is_empty()),
    };
    let act1_accent = if state.tab == GameTab::Tetris && state.tetris.paused {
        Some((ACCENT_GOLD, Color::rgb(113, 63, 18)))
    } else {
        None
    };
    draw_btn(
        surf,
        font,
        Layout::HEADER_ACT1,
        act1_label,
        HitTarget::HeaderAction1,
        ptr,
        act1_accent,
        14,
        act1_enabled,
        active_win && state.focused_node == NODE_BTN_HEADER_ACT1,
    );

    // Header Action 2 (New Game)
    let (acc, acc_dark) = tab_accent(state.tab);
    draw_btn(
        surf,
        font,
        Layout::HEADER_NEW,
        "New Game",
        HitTarget::HeaderNewGame,
        ptr,
        Some((acc, acc_dark)),
        14,
        true,
        active_win && state.focused_node == NODE_BTN_NEW_GAME,
    );
}

// ============================================================================
// Game 1: Tetris Renderer
// ============================================================================

fn tetris_color(id: u8) -> (Color, Color, Color) {
    // Returns (base, light_bevel, dark_bevel)
    match id {
        1 => (
            Color::rgb(34, 211, 238),
            Color::rgb(165, 243, 252),
            Color::rgb(8, 145, 178),
        ), // I - Cyan
        2 => (
            Color::rgb(250, 204, 21),
            Color::rgb(254, 240, 138),
            Color::rgb(180, 128, 8),
        ), // O - Gold
        3 => (
            Color::rgb(168, 85, 247),
            Color::rgb(216, 180, 254),
            Color::rgb(107, 33, 168),
        ), // T - Violet
        4 => (
            Color::rgb(52, 211, 153),
            Color::rgb(167, 243, 208),
            Color::rgb(5, 150, 105),
        ), // S - Emerald
        5 => (
            Color::rgb(244, 63, 94),
            Color::rgb(253, 164, 175),
            Color::rgb(159, 18, 57),
        ), // Z - Rose
        6 => (
            Color::rgb(59, 130, 246),
            Color::rgb(147, 197, 253),
            Color::rgb(29, 78, 216),
        ), // J - Blue
        _ => (
            Color::rgb(249, 115, 22),
            Color::rgb(253, 186, 116),
            Color::rgb(174, 65, 12),
        ), // L - Orange
    }
}

fn draw_tetris_block(surf: &mut SurfaceMut<'_>, x: i32, y: i32, size: i32, id: u8, dimmed: bool) {
    let (mut base, mut hi, mut lo) = tetris_color(id);
    if dimmed {
        base = blend_rgb(base, INSET_BG, 110);
        hi = blend_rgb(hi, INSET_BG, 110);
        lo = blend_rgb(lo, INSET_BG, 110);
    }
    let r = Rect::from_xywh(x + 1, y + 1, size - 2, size - 2);
    surf.fill_rect(r, base);
    // Top & Left bevel
    surf.fill_rect(Rect::from_xywh(r.left, r.top, r.width(), 2), hi);
    surf.fill_rect(Rect::from_xywh(r.left, r.top, 2, r.height()), hi);
    // Bottom & Right bevel
    surf.fill_rect(Rect::from_xywh(r.left, r.bottom - 2, r.width(), 2), lo);
    surf.fill_rect(Rect::from_xywh(r.right - 2, r.top, 2, r.height()), lo);
    // Crisp inner specular pixel
    if size >= 14 {
        surf.fill_rect(Rect::from_xywh(r.left + 3, r.top + 3, 3, 2), hi);
    }
}

fn draw_mini_piece(
    surf: &mut SurfaceMut<'_>,
    area: Rect,
    kind: PieceKind,
    cell: i32,
    dimmed: bool,
) {
    let cells = kind.cells(0);
    let mut min_x = 4;
    let mut max_x = 0;
    let mut min_y = 4;
    let mut max_y = 0;
    for (dx, dy) in cells {
        if dx < min_x {
            min_x = dx;
        }
        if dx > max_x {
            max_x = dx;
        }
        if dy < min_y {
            min_y = dy;
        }
        if dy > max_y {
            max_y = dy;
        }
    }
    let pw = (max_x - min_x + 1) * cell;
    let ph = (max_y - min_y + 1) * cell;
    let ox = area.left + (area.width() - pw) / 2;
    let oy = area.top + (area.height() - ph) / 2;
    for (dx, dy) in cells {
        draw_tetris_block(
            surf,
            ox + (dx - min_x) * cell,
            oy + (dy - min_y) * cell,
            cell,
            kind.id(),
            dimmed,
        );
    }
}

fn draw_tetris_stage(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &ArcadeState,
    ptr: PointerState,
) {
    let g = &state.tetris;

    // 1. HOLD Box (left — directly clickable!)
    draw_inset(surf, Layout::TETRIS_HOLD_BOX);
    if !g.paused && !g.game_over && !g.hold_used && ptr.hover == Some(HitTarget::TetrisHold) {
        surf.draw_rounded_outline(Layout::TETRIS_HOLD_BOX, 6, ACCENT_CYAN);
    }
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        Layout::TETRIS_HOLD_BOX.left + 10,
        Layout::TETRIS_HOLD_BOX.top + 6,
        "HOLD  [C]",
        ACCENT_CYAN,
        Layout::TETRIS_HOLD_BOX,
    );
    if let Some(hk) = g.hold {
        let preview = Rect::new(
            Layout::TETRIS_HOLD_BOX.left + 8,
            Layout::TETRIS_HOLD_BOX.top + 26,
            Layout::TETRIS_HOLD_BOX.right - 8,
            Layout::TETRIS_HOLD_BOX.bottom - 8,
        );
        draw_mini_piece(surf, preview, hk, 16, g.hold_used);
    } else {
        draw_text_centered(
            surf,
            font,
            Weight::Regular,
            12,
            Rect::new(
                Layout::TETRIS_HOLD_BOX.left,
                Layout::TETRIS_HOLD_BOX.top + 30,
                Layout::TETRIS_HOLD_BOX.right,
                Layout::TETRIS_HOLD_BOX.bottom,
            ),
            "Empty",
            TEXT_DIM,
        );
    }

    // 2. Speed / Level Progress Box (left middle)
    draw_inset(surf, Layout::TETRIS_INFO_BOX);
    let ib = Layout::TETRIS_INFO_BOX;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        ib.left + 10,
        ib.top + 8,
        "LEVEL PACE",
        TEXT_MUTED,
        ib,
    );
    let lvl_txt = format!("Lv. {}", g.level);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        20,
        ib.left + 10,
        ib.top + 28,
        &lvl_txt,
        ACCENT_CYAN,
        ib,
    );
    let spd_txt = format!("Drop: {} ms", g.drop_interval_ms());
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        ib.left + 10,
        ib.top + 56,
        &spd_txt,
        TEXT_MUTED,
        ib,
    );
    // Progress bar to next level (lines % 10 of 10)
    let prog = (g.lines % 10) as i32;
    let prog_txt = format!("Next Lv: {}/10", prog);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        ib.left + 10,
        ib.top + 78,
        &prog_txt,
        TEXT_MAIN,
        ib,
    );
    let bar_bg = Rect::from_xywh(ib.left + 10, ib.top + 98, ib.width() - 20, 8);
    surf.fill_rounded_rect(bar_bg, 4, Color::rgb(24, 34, 54));
    let fill_w = (bar_bg.width() * prog) / 10;
    if fill_w > 0 {
        surf.fill_rounded_rect(
            Rect::from_xywh(bar_bg.left, bar_bg.top, fill_w.max(6), 8),
            4,
            ACCENT_CYAN,
        );
    }
    let combo_txt = if g.combo > 0 {
        format!("Combo: x{}", g.combo)
    } else {
        String::from("Combo: --")
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        ib.left + 10,
        ib.top + 118,
        &combo_txt,
        if g.combo > 0 { ACCENT_GOLD } else { TEXT_DIM },
        ib,
    );

    // 3. Scoring Legend Box (left bottom)
    draw_inset(surf, Layout::TETRIS_TIP_BOX);
    let tb = Layout::TETRIS_TIP_BOX;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        tb.left + 10,
        tb.top + 8,
        "LINE BONUS",
        TEXT_MUTED,
        tb,
    );
    for (idx, (name, pts, col)) in [
        ("Single", "100", TEXT_MAIN),
        ("Double", "300", ACCENT_GREEN),
        ("Triple", "500", ACCENT_ORANGE),
        ("TETRIS", "800", ACCENT_GOLD),
    ]
    .iter()
    .enumerate()
    {
        let ry = tb.top + 30 + (idx as i32) * 22;
        fonts::draw_text(surf, font, Weight::Regular, 12, tb.left + 10, ry, name, *col, tb);
        let pw = fonts::text_width(Weight::Bold, 12, pts);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            tb.right - 10 - pw,
            ry,
            pts,
            *col,
            tb,
        );
    }

    // 4. Center 10x20 Well
    let outer = Layout::TETRIS_WELL_OUTER;
    surf.fill_rounded_rect(outer, 6, Color::rgb(8, 12, 22));
    if active_win && state.focused_node == NODE_TETRIS_BOARD {
        surf.draw_rounded_outline(outer, 6, ACCENT_CYAN);
        let inner_ring = Rect::new(outer.left + 1, outer.top + 1, outer.right - 1, outer.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 5, blend_rgb(ACCENT_CYAN, ACCENT_CYAN_DARK, 150));
    } else {
        surf.draw_rounded_outline(outer, 6, CARD_BORDER);
    }

    // Subtle well grid lines
    let gx0 = Layout::TETRIS_GRID_X;
    let gy0 = Layout::TETRIS_GRID_Y;
    let cs = Layout::TETRIS_CELL;
    let grid_col = Color::rgb(20, 29, 46);
    for c in 1..TETRIS_W {
        let x = gx0 + (c as i32) * cs;
        surf.fill_rect(Rect::from_xywh(x, gy0, 1, (TETRIS_H as i32) * cs), grid_col);
    }
    for r in 1..TETRIS_H {
        let y = gy0 + (r as i32) * cs;
        surf.fill_rect(Rect::from_xywh(gx0, y, (TETRIS_W as i32) * cs, 1), grid_col);
    }

    // Locked blocks
    for r in 0..TETRIS_H {
        for c in 0..TETRIS_W {
            let id = g.board[r][c];
            if id != 0 {
                draw_tetris_block(surf, gx0 + (c as i32) * cs, gy0 + (r as i32) * cs, cs, id, false);
            }
        }
    }

    // Ghost drop preview
    if !g.game_over {
        let gy = g.ghost_y();
        let (gcol, _, _) = tetris_color(g.active.kind.id());
        for (dx, dy) in g.active.kind.cells(g.active.rot) {
            let bx = g.active.x + dx;
            let by = gy + dy;
            if bx >= 0 && bx < TETRIS_W as i32 && by >= 0 && by < TETRIS_H as i32 {
                let r = Rect::from_xywh(gx0 + bx * cs + 2, gy0 + by * cs + 2, cs - 4, cs - 4);
                surf.fill_rect_alpha(r, gcol, 44);
                surf.draw_rect_outline(r, gcol, 1);
            }
        }
        // Active falling piece
        for (dx, dy) in g.active.kind.cells(g.active.rot) {
            let bx = g.active.x + dx;
            let by = g.active.y + dy;
            if bx >= 0 && bx < TETRIS_W as i32 && by >= 0 && by < TETRIS_H as i32 {
                draw_tetris_block(
                    surf,
                    gx0 + bx * cs,
                    gy0 + by * cs,
                    cs,
                    g.active.kind.id(),
                    false,
                );
            }
        }
    }

    // Overlay if Paused or Game Over
    if g.paused || g.game_over {
        let well_inner = Rect::from_xywh(gx0, gy0, (TETRIS_W as i32) * cs, (TETRIS_H as i32) * cs);
        surf.fill_rect_alpha(well_inner, Color::rgb(6, 10, 18), 175);
        let banner = Rect::from_xywh(gx0 + 12, gy0 + 150, (TETRIS_W as i32) * cs - 24, 90);
        surf.fill_rounded_rect(banner, 8, CARD_BG);
        surf.draw_rounded_outline(
            banner,
            8,
            if g.game_over { ACCENT_ROSE } else { ACCENT_GOLD },
        );
        draw_text_centered(
            surf,
            font,
            Weight::Bold,
            20,
            Rect::from_xywh(banner.left, banner.top + 14, banner.width(), 28),
            if g.game_over { "GAME OVER" } else { "PAUSED" },
            if g.game_over { ACCENT_ROSE } else { ACCENT_GOLD },
        );
        draw_text_centered(
            surf,
            font,
            Weight::Regular,
            12,
            Rect::from_xywh(banner.left, banner.top + 50, banner.width(), 24),
            if g.game_over {
                "Press N or New Game"
            } else {
                "Press P to Resume"
            },
            TEXT_MUTED,
        );
    }

    // 5. NEXT Queue Box (right top: 3 upcoming pieces)
    draw_inset(surf, Layout::TETRIS_NEXT_BOX);
    let nb = Layout::TETRIS_NEXT_BOX;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        nb.left + 12,
        nb.top + 8,
        "NEXT QUEUE",
        ACCENT_CYAN,
        nb,
    );
    let preview = g.next_preview();
    for (i, kind) in preview.iter().enumerate() {
        let slot = Rect::from_xywh(nb.left + 12, nb.top + 30 + (i as i32) * 78, nb.width() - 24, 68);
        surf.fill_rounded_rect(slot, 6, Color::rgb(15, 22, 36));
        surf.draw_rounded_outline(
            slot,
            6,
            if i == 0 {
                Color::rgb(56, 98, 144)
            } else {
                Color::rgb(30, 42, 66)
            },
        );
        draw_mini_piece(surf, slot, *kind, if i == 0 { 16 } else { 14 }, false);
    }

    // 6. Quick Keys Box (right bottom)
    draw_inset(surf, Layout::TETRIS_KEYS_BOX);
    let kb = Layout::TETRIS_KEYS_BOX;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        kb.left + 10,
        kb.top + 8,
        "CONTROLS",
        TEXT_MUTED,
        kb,
    );
    for (idx, (key, act)) in [
        ("A/D  Arrows", "Move"),
        ("W/Up / Z", "Rotate"),
        ("Space", "Hard Drop"),
        ("C / P", "Hold / Pause"),
    ]
    .iter()
    .enumerate()
    {
        let ry = kb.top + 28 + (idx as i32) * 20;
        fonts::draw_text(surf, font, Weight::Bold, 12, kb.left + 10, ry, key, ACCENT_CYAN, kb);
        let aw = fonts::text_width(Weight::Regular, 12, act);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            kb.right - 8 - aw,
            ry,
            act,
            TEXT_MUTED,
            kb,
        );
    }
}

// ============================================================================
// Game 2: 2048 Renderer
// ============================================================================

fn tile_2048_style(val: u32) -> (Color, Color, Color, u16) {
    // (top_grad, bot_grad, text_ink, font_px)
    match val {
        0 => (
            Color::rgb(22, 30, 48),
            Color::rgb(18, 25, 40),
            TEXT_DIM,
            20,
        ),
        2 => (
            Color::rgb(242, 234, 224),
            Color::rgb(228, 216, 202),
            Color::rgb(46, 38, 30),
            24,
        ),
        4 => (
            Color::rgb(242, 226, 198),
            Color::rgb(228, 206, 172),
            Color::rgb(46, 38, 30),
            24,
        ),
        8 => (
            Color::rgb(246, 184, 126),
            Color::rgb(232, 152, 92),
            TEXT_MAIN,
            24,
        ),
        16 => (
            Color::rgb(248, 152, 98),
            Color::rgb(230, 118, 66),
            TEXT_MAIN,
            24,
        ),
        32 => (
            Color::rgb(248, 124, 96),
            Color::rgb(224, 86, 62),
            TEXT_MAIN,
            24,
        ),
        64 => (
            Color::rgb(246, 92, 62),
            Color::rgb(212, 54, 34),
            TEXT_MAIN,
            24,
        ),
        128 => (
            Color::rgb(246, 214, 112),
            Color::rgb(224, 184, 72),
            Color::rgb(46, 34, 10),
            20,
        ),
        256 => (
            Color::rgb(248, 204, 84),
            Color::rgb(226, 168, 42),
            Color::rgb(46, 34, 10),
            20,
        ),
        512 => (
            Color::rgb(250, 192, 56),
            Color::rgb(228, 148, 22),
            Color::rgb(42, 26, 6),
            20,
        ),
        1024 => (
            Color::rgb(251, 146, 60),
            Color::rgb(217, 94, 16),
            TEXT_MAIN,
            16,
        ),
        2048 => (
            Color::rgb(56, 189, 248),
            Color::rgb(14, 116, 184),
            TEXT_MAIN,
            16,
        ),
        _ => (
            Color::rgb(168, 85, 247),
            Color::rgb(107, 33, 168),
            TEXT_MAIN,
            16,
        ),
    }
}

fn draw_2048_stage(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &ArcadeState,
) {
    let g = &state.g2048;
    let stage = Layout::STAGE_CARD;

    // Header caption above board
    draw_text_centered(
        surf,
        font,
        Weight::Bold,
        14,
        Rect::from_xywh(stage.left, stage.top + 6, stage.width(), 22),
        if g.won {
            "2048 ACHIEVED! Keep Sliding for 4096+"
        } else {
            "Join matching tiles to reach 2048!"
        },
        if g.won { ACCENT_GOLD } else { ACCENT_ORANGE },
    );

    // Board frame
    let br = Layout::BOARD_2048;
    surf.fill_rounded_rect(br, 10, Color::rgb(13, 19, 32));
    if active_win && state.focused_node == NODE_2048_BOARD {
        surf.draw_rounded_outline(br, 10, ACCENT_ORANGE);
    } else {
        surf.draw_rounded_outline(br, 10, Color::rgb(74, 58, 46));
    }

    for r in 0..4 {
        for c in 0..4 {
            let val = g.grid[r][c];
            let tr = Layout::tile_2048_rect(r, c);
            let (top, bot, ink, px) = tile_2048_style(val);
            if val == 0 {
                surf.fill_rounded_rect(tr, 8, top);
                surf.draw_rounded_outline(tr, 8, Color::rgb(32, 44, 68));
            } else {
                surf.fill_rounded_vgrad(tr, 8, top, bot);
                let border = if g.last_merged[r][c] {
                    ACCENT_GOLD
                } else if g.last_spawn == Some((r, c)) {
                    ACCENT_CYAN
                } else if val >= 2048 {
                    ACCENT_GOLD
                } else {
                    blend_rgb(top, Color::rgb(255, 255, 255), 80)
                };
                surf.draw_rounded_outline(tr, 8, border);
                let num = format!("{}", val);
                draw_text_centered(surf, font, Weight::Bold, px, tr, &num, ink);
            }
        }
    }

    // Footer status below board
    let footer = format!(
        "{}   |   Undo Stack: {}/16   |   Arrows / WASD",
        g.last_event,
        g.undo_depth()
    );
    draw_text_centered(
        surf,
        font,
        Weight::Regular,
        12,
        Rect::from_xywh(stage.left, br.bottom + 6, stage.width(), 20),
        &footer,
        TEXT_MUTED,
    );

    if g.game_over {
        surf.fill_rounded_rect_alpha(br, 10, Color::rgb(8, 12, 22), 185);
        let box_r = Rect::from_xywh(br.left + 72, br.top + 132, br.width() - 144, 112);
        surf.fill_rounded_rect(box_r, 8, CARD_BG);
        surf.draw_rounded_outline(box_r, 8, ACCENT_ROSE);
        draw_text_centered(
            surf,
            font,
            Weight::Bold,
            20,
            Rect::from_xywh(box_r.left, box_r.top + 18, box_r.width(), 28),
            "NO MOVES LEFT",
            ACCENT_ROSE,
        );
        let sc = format!("Final Score: {}  (Max {})", g.score, g.max_tile());
        draw_text_centered(
            surf,
            font,
            Weight::Bold,
            14,
            Rect::from_xywh(box_r.left, box_r.top + 52, box_r.width(), 22),
            &sc,
            TEXT_MAIN,
        );
        draw_text_centered(
            surf,
            font,
            Weight::Regular,
            12,
            Rect::from_xywh(box_r.left, box_r.top + 78, box_r.width(), 20),
            "Click Undo or New Game",
            TEXT_MUTED,
        );
    }
}

// ============================================================================
// Game 3: Gomoku (오목) Renderer
// ============================================================================

fn draw_gomoku_stone(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    stone: Stone,
    clip: Rect,
) {
    // Subtle drop shadow on wood
    surf.fill_circle(cx + 1, cy + 2, 11, Color::rgb(96, 64, 28), clip);
    match stone {
        Stone::Black => {
            surf.fill_circle(cx, cy, 11, Color::rgb(18, 22, 30), clip);
            surf.fill_circle(cx - 1, cy - 1, 9, Color::rgb(30, 36, 48), clip);
            surf.fill_circle(cx - 3, cy - 3, 4, Color::rgb(78, 92, 114), clip);
            surf.fill_circle(cx - 4, cy - 4, 2, Color::rgb(156, 174, 198), clip);
        }
        Stone::White => {
            surf.fill_circle(cx, cy, 11, Color::rgb(188, 184, 176), clip);
            surf.fill_circle(cx - 1, cy - 1, 10, Color::rgb(236, 234, 228), clip);
            surf.fill_circle(cx - 2, cy - 2, 7, Color::rgb(248, 248, 244), clip);
            surf.fill_circle(cx - 4, cy - 4, 3, Color::rgb(255, 255, 255), clip);
        }
        Stone::Empty => {}
    }
}

fn draw_gomoku_stage(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &ArcadeState,
    ptr: PointerState,
) {
    let g = &state.gomoku;
    let br = Layout::BOARD_GOMOKU;

    // Warm Kayawood board with subtle wood-grain stripes
    let frame = Rect::new(br.left - 3, br.top - 3, br.right + 3, br.bottom + 3);
    surf.fill_rounded_rect(frame, 8, Color::rgb(92, 58, 24));
    if active_win && state.focused_node == NODE_GOMOKU_BOARD {
        surf.draw_rounded_outline(frame, 8, ACCENT_GREEN);
    }
    surf.fill_rounded_vgrad(
        br,
        6,
        Color::rgb(226, 178, 106),
        Color::rgb(196, 142, 72),
    );
    // Subtle wood grain lines
    for y in (br.top + 6..br.bottom - 4).step_by(9) {
        surf.fill_rect_alpha(
            Rect::new(br.left + 4, y, br.right - 4, y + 1),
            Color::rgb(138, 88, 34),
            24,
        );
    }
    surf.draw_rounded_outline(br, 6, Color::rgb(112, 72, 30));

    // Grid lines
    let gx0 = Layout::GOMOKU_ORIGIN_X;
    let gy0 = Layout::GOMOKU_ORIGIN_Y;
    let step = Layout::GOMOKU_STEP;
    let span = ((GOMOKU_N - 1) as i32) * step;
    let line_ink = Color::rgb(68, 44, 18);

    for i in 0..GOMOKU_N {
        let d = (i as i32) * step;
        let thick = if i == 0 || i == GOMOKU_N - 1 { 2 } else { 1 };
        surf.fill_rect(Rect::from_xywh(gx0, gy0 + d, span + 1, thick), line_ink);
        surf.fill_rect(Rect::from_xywh(gx0 + d, gy0, thick, span + 1), line_ink);
    }

    // Star points (Hoshi / 화점)
    for (r, c) in [(3, 3), (3, 11), (7, 7), (11, 3), (11, 11)] {
        let (hx, hy) = Layout::gomoku_point(r, c);
        surf.fill_circle(hx, hy, 3, line_ink, br);
    }

    // Coordinate labels (A..O top, 1..15 left)
    let coord_ink = Color::rgb(78, 48, 18);
    for c in 0..GOMOKU_N {
        let ch = (b'A' + c as u8) as char;
        let lbl = format!("{}", ch);
        let (cx, _) = Layout::gomoku_point(0, c);
        let lw = fonts::text_width(Weight::Regular, 12, &lbl);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            cx - lw / 2,
            br.top + 1,
            &lbl,
            coord_ink,
            br,
        );
    }
    for r in 0..GOMOKU_N {
        let lbl = format!("{}", r + 1);
        let (_, cy) = Layout::gomoku_point(r, 0);
        let lw = fonts::text_width(Weight::Regular, 12, &lbl);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            (gx0 - 12 - lw).max(br.left + 2),
            cy - FONT_H / 2,
            &lbl,
            coord_ink,
            br,
        );
    }

    // Draw all placed stones
    for r in 0..GOMOKU_N {
        for c in 0..GOMOKU_N {
            let st = g.board[r][c];
            if st != Stone::Empty {
                let (cx, cy) = Layout::gomoku_point(r, c);
                draw_gomoku_stone(surf, cx, cy, st, br);
            }
        }
    }

    // Highlight last move with a crisp center indicator dot
    if let Some((lr, lc)) = g.last_move() {
        let (cx, cy) = Layout::gomoku_point(lr, lc);
        let dot_col = if g.board[lr][lc] == Stone::Black {
            ACCENT_CYAN
        } else {
            Color::rgb(225, 29, 72)
        };
        surf.fill_circle(cx, cy, 3, dot_col, br);
    }

    // Highlight winning 5-in-a-row stones with bright gold rings
    if let Some(line) = g.win_line {
        for (wr, wc) in line {
            let (cx, cy) = Layout::gomoku_point(wr, wc);
            let ring = Rect::from_xywh(cx - 12, cy - 12, 25, 25);
            surf.draw_rounded_outline(ring, 12, ACCENT_GOLD);
            surf.fill_circle(cx, cy, 4, ACCENT_GOLD, br);
        }
    }

    // Highlight Hint cell in glowing gold
    if let Some((hr, hc)) = g.hint {
        if g.board[hr][hc] == Stone::Empty {
            let (cx, cy) = Layout::gomoku_point(hr, hc);
            let box_r = Rect::from_xywh(cx - 10, cy - 10, 21, 21);
            surf.fill_rounded_rect_alpha(box_r, 10, ACCENT_GOLD, 95);
            surf.draw_rounded_outline(box_r, 10, ACCENT_GOLD);
            surf.fill_circle(cx, cy, 3, Color::rgb(255, 255, 255), br);
        }
    }

    // Hover ghost on empty hovered cell + always-visible keyboard cursor reticle
    if g.outcome == GomokuOutcome::Ongoing {
        if let Some(HitTarget::GomokuCell(hr, hc)) = ptr.hover {
            if g.board[hr][hc] == Stone::Empty {
                let (cx, cy) = Layout::gomoku_point(hr, hc);
                let ghost_col = if g.turn == Stone::Black {
                    Color::rgb(20, 26, 36)
                } else {
                    Color::rgb(245, 245, 240)
                };
                surf.fill_rounded_rect_alpha(
                    Rect::from_xywh(cx - 10, cy - 10, 21, 21),
                    10,
                    ghost_col,
                    130,
                );
            }
        }
        let (r, c) = match ptr.hover {
            Some(HitTarget::GomokuCell(hr, hc)) => (hr, hc),
            _ => g.cursor,
        };
        let (cx, cy) = Layout::gomoku_point(r, c);
        // Cyan reticle on empty intersection; warm gold reticle on occupied cell so cursor never vanishes
        let col = if g.board[r][c] == Stone::Empty {
            ACCENT_CYAN
        } else {
            ACCENT_GOLD
        };
        surf.fill_rect(Rect::from_xywh(cx - 11, cy - 11, 6, 2), col);
        surf.fill_rect(Rect::from_xywh(cx - 11, cy - 11, 2, 6), col);
        surf.fill_rect(Rect::from_xywh(cx + 6, cy - 11, 6, 2), col);
        surf.fill_rect(Rect::from_xywh(cx + 10, cy - 11, 2, 6), col);
        surf.fill_rect(Rect::from_xywh(cx - 11, cy + 10, 6, 2), col);
        surf.fill_rect(Rect::from_xywh(cx - 11, cy + 6, 2, 6), col);
        surf.fill_rect(Rect::from_xywh(cx + 6, cy + 10, 6, 2), col);
        surf.fill_rect(Rect::from_xywh(cx + 10, cy + 6, 2, 6), col);
    }
}

// ============================================================================
// Right Sidebar (Score Card, Controls Card, Hall of Fame Card)
// ============================================================================

fn draw_metric_tile(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    value: &str,
    val_col: Color,
    val_px: u16,
) {
    draw_inset(surf, rect);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        rect.left + 8,
        rect.top + 5,
        label,
        TEXT_MUTED,
        rect,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        val_px,
        rect.left + 8,
        rect.top + 23,
        value,
        val_col,
        rect,
    );
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &ArcadeState,
    ptr: PointerState,
) {
    // ---------------- Card 1: Live Score & Metrics ----------------
    let c1 = Layout::CARD_SCORE;
    draw_card(surf, c1);
    let m1 = Layout::METRIC_1;
    let m2 = Layout::METRIC_2;
    let m3 = Layout::METRIC_3;
    let m4 = Layout::METRIC_4;

    match state.tab {
        GameTab::Tetris => {
            let best = state.scores.tetris_top[0].max(state.tetris.score);
            draw_metric_tile(
                surf,
                font,
                m1,
                "SCORE",
                &format!("{}", state.tetris.score),
                ACCENT_CYAN,
                20,
            );
            draw_metric_tile(
                surf,
                font,
                m2,
                "BEST",
                &format!("{}", best),
                ACCENT_GOLD,
                20,
            );
            draw_metric_tile(
                surf,
                font,
                m3,
                "LINES",
                &format!("{}", state.tetris.lines),
                TEXT_MAIN,
                16,
            );
            draw_metric_tile(
                surf,
                font,
                m4,
                "LEVEL",
                &format!("{}", state.tetris.level),
                ACCENT_GREEN,
                16,
            );
        }
        GameTab::Game2048 => {
            let best = state.scores.g2048_top[0].max(state.g2048.score);
            draw_metric_tile(
                surf,
                font,
                m1,
                "SCORE",
                &format!("{}", state.g2048.score),
                ACCENT_ORANGE,
                20,
            );
            draw_metric_tile(
                surf,
                font,
                m2,
                "BEST",
                &format!("{}", best),
                ACCENT_GOLD,
                20,
            );
            draw_metric_tile(
                surf,
                font,
                m3,
                "MAX TILE",
                &format!("{}", state.g2048.max_tile()),
                ACCENT_CYAN,
                16,
            );
            draw_metric_tile(
                surf,
                font,
                m4,
                "MOVES",
                &format!("{}", state.g2048.moves),
                TEXT_MAIN,
                16,
            );
        }
        GameTab::Gomoku => {
            let (b_cnt, w_cnt) = state.gomoku.stone_counts();
            let turn_lbl = match state.gomoku.outcome {
                GomokuOutcome::BlackWin => "BLACK WON",
                GomokuOutcome::WhiteWin => "WHITE WON",
                GomokuOutcome::Draw => "DRAW",
                GomokuOutcome::Ongoing => {
                    if state.gomoku.turn == Stone::Black {
                        "BLACK"
                    } else {
                        "WHITE"
                    }
                }
            };
            draw_metric_tile(
                surf,
                font,
                m1,
                "TURN / STATE",
                turn_lbl,
                if state.gomoku.outcome != GomokuOutcome::Ongoing {
                    ACCENT_GOLD
                } else {
                    ACCENT_GREEN
                },
                14,
            );
            draw_metric_tile(
                surf,
                font,
                m2,
                "AI RECORD",
                &format!("{}-{}", state.scores.gomoku_wins, state.scores.gomoku_losses),
                ACCENT_GOLD,
                16,
            );
            draw_metric_tile(
                surf,
                font,
                m3,
                "STONES",
                &format!("B:{}  W:{}", b_cnt, w_cnt),
                TEXT_MAIN,
                14,
            );
            draw_metric_tile(
                surf,
                font,
                m4,
                "WIN STREAK",
                &format!("{} (Max {})", state.scores.gomoku_streak, state.scores.gomoku_best_streak),
                ACCENT_CYAN,
                14,
            );
        }
    }

    // ---------------- Card 2: Interactive Controls ----------------
    let c2 = Layout::CARD_CONTROLS;
    draw_card(surf, c2);
    let c2_title = match state.tab {
        GameTab::Tetris => "TETRIS CONTROLS",
        GameTab::Game2048 => "2048 D-PAD & GOAL",
        GameTab::Gomoku => "GOMOKU 오목 OPTIONS",
    };
    let (acc, acc_dark) = tab_accent(state.tab);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        c2.left + 12,
        c2.top + 10,
        c2_title,
        acc,
        c2,
    );

    match state.tab {
        GameTab::Tetris => {
            let live = !state.tetris.paused && !state.tetris.game_over;
            draw_btn(
                surf,
                font,
                Layout::BTN_T_LEFT,
                "< Left",
                HitTarget::TetrisLeft,
                ptr,
                None,
                12,
                live,
                active_win && state.focused_node == NODE_BTN_T_LEFT,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_T_ROT,
                "Rotate",
                HitTarget::TetrisRotate,
                ptr,
                Some((ACCENT_CYAN, ACCENT_CYAN_DARK)),
                12,
                live,
                active_win && state.focused_node == NODE_BTN_T_ROTATE,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_T_RIGHT,
                "Right >",
                HitTarget::TetrisRight,
                ptr,
                None,
                12,
                live,
                active_win && state.focused_node == NODE_BTN_T_RIGHT,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_T_DOWN,
                "Soft v",
                HitTarget::TetrisSoftDrop,
                ptr,
                None,
                12,
                live,
                active_win && state.focused_node == NODE_BTN_T_SOFT,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_T_DROP,
                "Drop !",
                HitTarget::TetrisHardDrop,
                ptr,
                Some((ACCENT_ORANGE, ACCENT_ORANGE_DARK)),
                12,
                live,
                active_win && state.focused_node == NODE_BTN_T_HARD,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_T_HOLD,
                "Hold",
                HitTarget::TetrisHold,
                ptr,
                None,
                12,
                live && !state.tetris.hold_used,
                active_win && state.focused_node == NODE_BTN_T_HOLD,
            );

            // Live event callout bar
            let ev_bar = Layout::TETRIS_EVENT_BAR;
            draw_inset(surf, ev_bar);
            draw_text_centered(
                surf,
                font,
                Weight::Bold,
                12,
                ev_bar,
                state.status_text(),
                ACCENT_GOLD,
            );
        }
        GameTab::Game2048 => {
            let live = !state.g2048.game_over;
            draw_btn(
                surf,
                font,
                Layout::BTN_2048_UP,
                "Up (W)",
                HitTarget::Move2048(Dir2048::Up),
                ptr,
                Some((ACCENT_ORANGE, ACCENT_ORANGE_DARK)),
                12,
                live,
                active_win && state.focused_node == NODE_BTN_2048_UP,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_2048_LEFT,
                "< (A)",
                HitTarget::Move2048(Dir2048::Left),
                ptr,
                None,
                12,
                live,
                active_win && state.focused_node == NODE_BTN_2048_LEFT,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_2048_DOWN,
                "Down (S)",
                HitTarget::Move2048(Dir2048::Down),
                ptr,
                None,
                12,
                live,
                active_win && state.focused_node == NODE_BTN_2048_DOWN,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_2048_RIGHT,
                "(D) >",
                HitTarget::Move2048(Dir2048::Right),
                ptr,
                None,
                12,
                live,
                active_win && state.focused_node == NODE_BTN_2048_RIGHT,
            );

            // Goal progress toward 2048 (log2 steps: 2=1 .. 2048=11)
            let mt = state.g2048.max_tile();
            let step = if mt >= 2048 {
                11
            } else if mt <= 1 {
                0
            } else {
                (31 - mt.leading_zeros()) as i32
            };
            let goal_txt = format!("Goal 2048: {} / 2048", mt);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                c2.left + 12,
                c2.top + 108,
                &goal_txt,
                TEXT_MUTED,
                c2,
            );
            let bar = Rect::from_xywh(c2.left + 12, c2.top + 128, c2.width() - 24, 12);
            surf.fill_rounded_rect(bar, 5, INSET_BG);
            surf.draw_rounded_outline(bar, 5, INSET_BORDER);
            let fw = ((bar.width() - 2) * step) / 11;
            if fw > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar.left + 1, bar.top + 1, fw.max(6), bar.height() - 2),
                    4,
                    if mt >= 2048 { ACCENT_CYAN } else { ACCENT_ORANGE },
                );
            }
        }
        GameTab::Gomoku => {
            let ongoing = state.gomoku.outcome == GomokuOutcome::Ongoing;
            draw_btn(
                surf,
                font,
                Layout::BTN_G_AI,
                "vs AI",
                HitTarget::GomokuModeAi,
                ptr,
                state.gomoku.vs_ai.then_some((acc, acc_dark)),
                12,
                true,
                active_win && state.focused_node == NODE_BTN_G_AI,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_G_2P,
                "2-Player",
                HitTarget::GomokuMode2P,
                ptr,
                (!state.gomoku.vs_ai).then_some((acc, acc_dark)),
                12,
                true,
                active_win && state.focused_node == NODE_BTN_G_2P,
            );
            for (d, rect, nid) in [
                (AiDifficulty::Easy, Layout::BTN_G_EASY, NODE_BTN_G_EASY),
                (AiDifficulty::Normal, Layout::BTN_G_NORM, NODE_BTN_G_NORM),
                (AiDifficulty::Hard, Layout::BTN_G_HARD, NODE_BTN_G_HARD),
            ] {
                let sel = state.gomoku.vs_ai && state.gomoku.difficulty == d;
                draw_btn(
                    surf,
                    font,
                    rect,
                    d.label(),
                    HitTarget::GomokuDiff(d),
                    ptr,
                    sel.then_some((ACCENT_CYAN, ACCENT_CYAN_DARK)),
                    12,
                    state.gomoku.vs_ai,
                    active_win && state.focused_node == nid,
                );
            }
            draw_btn(
                surf,
                font,
                Layout::BTN_G_HINT,
                "Hint (H)",
                HitTarget::GomokuHint,
                ptr,
                Some((ACCENT_GOLD, Color::rgb(113, 63, 18))),
                12,
                ongoing,
                active_win && state.focused_node == NODE_BTN_G_HINT,
            );
            draw_btn(
                surf,
                font,
                Layout::BTN_G_UNDO,
                "Undo (U)",
                HitTarget::GomokuUndo,
                ptr,
                None,
                12,
                !state.gomoku.history.is_empty(),
                active_win && state.focused_node == NODE_BTN_G_UNDO,
            );

            // Live cursor / last-move / hint coordinate strip
            let gbar = Layout::GOMOKU_STATUS_BAR;
            draw_inset(surf, gbar);
            let cur_lbl = GomokuGame::coord_label(state.gomoku.cursor.0, state.gomoku.cursor.1);
            let last_lbl = state
                .gomoku
                .last_move()
                .map(|(r, c)| GomokuGame::coord_label(r, c))
                .unwrap_or_else(|| String::from("--"));
            let hint_lbl = state
                .gomoku
                .hint
                .map(|(r, c)| GomokuGame::coord_label(r, c))
                .unwrap_or_else(|| String::from("--"));
            let info_txt = format!("Cur:{} | Last:{} | Hint:{}", cur_lbl, last_lbl, hint_lbl);
            draw_text_centered(
                surf,
                font,
                Weight::Bold,
                12,
                gbar,
                &info_txt,
                if state.gomoku.hint.is_some() {
                    ACCENT_GOLD
                } else {
                    ACCENT_GREEN
                },
            );
        }
    }

    // ---------------- Card 3: Persistent Hall of Fame ----------------
    let c3 = Layout::CARD_SCORES;
    draw_card(surf, c3);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        c3.left + 12,
        c3.top + 10,
        "HALL OF FAME",
        ACCENT_GOLD,
        c3,
    );
    let badge_r = Rect::from_xywh(c3.right - 64, c3.top + 8, 52, 18);
    surf.fill_rounded_rect(badge_r, 4, Color::rgb(18, 54, 44));
    surf.draw_rounded_outline(badge_r, 4, ACCENT_GREEN);
    draw_text_centered(
        surf,
        font,
        Weight::Bold,
        12,
        badge_r,
        if state.saved_ok { "LOCAL" } else { "MEM" },
        ACCENT_GREEN,
    );

    let medals = [
        ("#1", ACCENT_GOLD),
        ("#2", ACCENT_SILVER),
        ("#3", ACCENT_BRONZE),
    ];

    match state.tab {
        GameTab::Tetris => {
            for (i, (rank, col)) in medals.iter().enumerate() {
                let row = Rect::from_xywh(c3.left + 10, c3.top + 32 + (i as i32) * 28, c3.width() - 20, 24);
                draw_inset(surf, row);
                fonts::draw_text(surf, font, Weight::Bold, 12, row.left + 8, row.top + 4, rank, *col, row);
                let val = format!("{} pts", state.scores.tetris_top[i]);
                let vw = fonts::text_width(Weight::Bold, 14, &val);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    14,
                    row.right - 10 - vw,
                    row.top + 4,
                    &val,
                    TEXT_MAIN,
                    row,
                );
            }
        }
        GameTab::Game2048 => {
            for (i, (rank, col)) in medals.iter().enumerate() {
                let row = Rect::from_xywh(c3.left + 10, c3.top + 32 + (i as i32) * 28, c3.width() - 20, 24);
                draw_inset(surf, row);
                fonts::draw_text(surf, font, Weight::Bold, 12, row.left + 8, row.top + 4, rank, *col, row);
                let val = format!("{} pts", state.scores.g2048_top[i]);
                let vw = fonts::text_width(Weight::Bold, 14, &val);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    14,
                    row.right - 10 - vw,
                    row.top + 4,
                    &val,
                    TEXT_MAIN,
                    row,
                );
            }
        }
        GameTab::Gomoku => {
            let rows = [
                ("AI Wins", format!("{}", state.scores.gomoku_wins), ACCENT_GREEN),
                ("AI Losses", format!("{}", state.scores.gomoku_losses), ACCENT_ROSE),
                (
                    "Best Streak",
                    format!("{} wins", state.scores.gomoku_best_streak),
                    ACCENT_GOLD,
                ),
            ];
            for (i, (k, v, col)) in rows.iter().enumerate() {
                let row = Rect::from_xywh(c3.left + 10, c3.top + 32 + (i as i32) * 28, c3.width() - 20, 24);
                draw_inset(surf, row);
                fonts::draw_text(surf, font, Weight::Regular, 12, row.left + 8, row.top + 4, k, TEXT_MUTED, row);
                let vw = fonts::text_width(Weight::Bold, 14, v);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    14,
                    row.right - 10 - vw,
                    row.top + 4,
                    v,
                    *col,
                    row,
                );
            }
        }
    }

    // Cross-game quick summary strip at bottom of Hall of Fame
    let summary = format!(
        "T:{}  |  2048:{}  |  G:{}W",
        state.scores.tetris_top[0], state.scores.g2048_top[0], state.scores.gomoku_wins
    );
    draw_text_centered(
        surf,
        font,
        Weight::Regular,
        12,
        Rect::from_xywh(c3.left + 6, c3.bottom - 24, c3.width() - 12, 20),
        &summary,
        TEXT_DIM,
    );
}

// ============================================================================
// Bottom Status Bar
// ============================================================================

fn draw_status_bar(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, state: &ArcadeState) {
    let sb = Layout::STATUS_BAR;
    surf.fill_rect(sb, Color::rgb(16, 22, 36));
    surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), CARD_BORDER);

    let left_hint = match state.tab {
        GameTab::Tetris => "1-3/Tab Game  |  Arrows/WASD Move  |  Space Drop  |  C Hold  |  P Pause  |  N New",
        GameTab::Game2048 => "1-3/Tab Game  |  Arrows/WASD Slide  |  U/Ctrl+Z Undo  |  Ctrl+S Save  |  N New",
        GameTab::Gomoku => "1-3/Tab Game  |  Click or Arrows+Space  |  H Hint  |  U Undo  |  N New",
    };
    let right_msg = state.status_text();
    let rw = fonts::text_width(Weight::Bold, 12, right_msg);
    let rx = (sb.right - 12 - rw).max(sb.right - 295);

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        sb.left + 12,
        sb.top + 4,
        left_hint,
        TEXT_MUTED,
        Rect::new(sb.left + 12, sb.top, (rx - 14).max(sb.left + 120), sb.bottom),
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        rx,
        sb.top + 4,
        right_msg,
        tab_accent(state.tab).0,
        sb,
    );
}
