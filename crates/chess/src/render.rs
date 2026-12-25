//! Native FreeModOS `uitk` renderer for FreeModOS Chess (zero-float, integer-only).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{desktop_theme, fonts, fonts::Weight, widgets};

use crate::engine::{
    board_theme_name, format_eval_cp, ChessGame, ChessMove, GameOutcome, OpponentMode, Piece,
    PieceKind, PresetKind, Side, Square, MATE_SCORE,
};
use crate::layout::{self, Hit, InspectorTab};
use crate::sprites;
use crate::ui_state::FocusArea;

pub struct ViewState<'a> {
    pub game: &'a ChessGame,
    pub selected: Option<Square>,
    pub legal_targets: &'a [ChessMove],
    pub hint: Option<ChessMove>,
    pub cursor: Option<Square>,
    pub pending_promo: Option<(Square, Square)>,
    pub tab: InspectorTab,
    pub move_scroll: usize,
    pub preset_cursor: usize,
    pub focus: FocusArea,
    pub move_input: &'a str,
    pub hover: Option<Hit>,
    pub status_msg: &'a str,
    pub window_active: bool,
}

#[derive(Clone, Copy)]
struct BoardColors {
    light: Color,
    dark: Color,
    frame: Color,
    frame_hi: Color,
}

fn board_colors(idx: u8) -> BoardColors {
    match idx % 3 {
        0 => BoardColors {
            light: Color::rgb(236, 217, 185),
            dark: Color::rgb(174, 130, 92),
            frame: Color::rgb(68, 46, 32),
            frame_hi: Color::rgb(112, 80, 56),
        },
        1 => BoardColors {
            light: Color::rgb(234, 237, 209),
            dark: Color::rgb(116, 150, 86),
            frame: Color::rgb(42, 62, 44),
            frame_hi: Color::rgb(78, 108, 76),
        },
        _ => BoardColors {
            light: Color::rgb(218, 226, 236),
            dark: Color::rgb(104, 128, 156),
            frame: Color::rgb(42, 54, 72),
            frame_hi: Color::rgb(82, 104, 134),
        },
    }
}

pub fn paint(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, vs: &ViewState<'_>) {
    let appearance = desktop_theme();
    let p = appearance.palette();
    let c = Color::from_xrgb_u32;

    widgets::draw_window_frame(surf, font, "FreeModOS Chess", vs.window_active, true);

    // Subtle rich client background using active theme surface
    let client_bg = Rect::new(1, layout::TITLEBAR_H, (layout::WIDTH as i32) - 1, (layout::HEIGHT as i32) - 1);
    surf.fill_rect(client_bg, c(p.surface));

    draw_eval_bar(surf, font, vs, p);
    draw_player_strips(surf, font, vs, p);
    draw_board(surf, font, vs);
    draw_status_card(surf, font, vs, p);
    draw_settings_card(surf, font, vs, p);
    draw_inspector_card(surf, font, vs, p);
    draw_move_input_bar(surf, font, vs, p);
    draw_actions_card(surf, font, vs, p);
    draw_footer(surf, font, vs, p);

    if let Some((_from, _to)) = vs.pending_promo {
        draw_promo_modal(surf, font, vs, p);
    }
}

fn draw_card(surf: &mut SurfaceMut<'_>, rect: Rect, p: &gui_core::appearance::Palette) {
    let c = Color::from_xrgb_u32;
    surf.fill_rounded_rect(rect, 7, c(p.inset));
    surf.draw_rounded_outline(rect, 7, c(p.line));
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_btn_ex(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    primary: bool,
    enabled: bool,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let (bg, border, fg) = if !enabled {
        (c(p.inset), c(p.line), c(p.muted))
    } else if primary {
        (
            if hovered { Color::rgb(56, 172, 232) } else { Color::rgb(37, 130, 205) },
            Color::rgb(125, 211, 252),
            Color::rgb(248, 252, 255),
        )
    } else if active {
        (c(p.selection), c(p.accent), c(p.on_selection))
    } else if hovered {
        (c(p.raised), c(p.accent), c(p.text))
    } else {
        (c(p.raised), c(p.line), c(p.text))
    };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);
    let weight = if enabled && (active || primary) {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let w = fonts::text_width(weight, 12, label);
    let tx = rect.left + ((rect.width() - w) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, 12, tx, ty, label, fg, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hovered: bool,
    primary: bool,
    p: &gui_core::appearance::Palette,
) {
    draw_pill_btn_ex(surf, font, rect, label, active, hovered, primary, true, p);
}

fn draw_eval_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let bar = layout::EVAL_BAR_RECT;
    let cp = vs.game.last_eval_cp;

    // Eval numeric label above bar
    let label = format_eval_cp(cp);
    let lw = fonts::text_width(Weight::Bold, 12, &label);
    let lx = layout::EVAL_LABEL_RECT.left + ((layout::EVAL_LABEL_RECT.width() - lw) / 2).max(0);
    let eval_ink = if cp > 40 {
        Color::rgb(242, 238, 224)
    } else if cp < -40 {
        Color::rgb(156, 184, 214)
    } else {
        c(p.muted)
    };
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lx,
        layout::EVAL_LABEL_RECT.top,
        &label,
        eval_ink,
        layout::EVAL_LABEL_RECT,
    );

    // Map [-600, +600] cp smoothly into [6%, 94%] white share (or 100%/0% on forced mate)
    let h = bar.height();
    let white_px = if cp >= MATE_SCORE - 100 {
        h
    } else if cp <= -(MATE_SCORE - 100) {
        0
    } else {
        let clamped = cp.clamp(-600, 600);
        // (clamped + 600) in 0..=1200 -> 6%..94%
        let pct = 6 + ((clamped + 600) * 88) / 1200;
        (h * pct) / 100
    };

    let dark_fill = Color::rgb(32, 38, 50);
    let light_fill = Color::rgb(240, 235, 222);

    surf.fill_rounded_rect(bar, 4, dark_fill);
    let white_rect = if vs.game.flipped {
        // White is at the top when flipped
        Rect::new(bar.left + 1, bar.top + 1, bar.right - 1, (bar.top + white_px).min(bar.bottom - 1))
    } else {
        // White is at the bottom normally
        Rect::new(bar.left + 1, (bar.bottom - white_px).max(bar.top + 1), bar.right - 1, bar.bottom - 1)
    };
    if !white_rect.is_empty() {
        surf.fill_rect(white_rect, light_fill);
    }
    // Center equilibrium tick
    let mid_y = (bar.top + bar.bottom) / 2;
    surf.fill_rect(Rect::new(bar.left, mid_y, bar.right, mid_y + 1), Color::rgb(245, 158, 11));
    surf.draw_rounded_outline(bar, 4, c(p.line));
}

fn draw_player_strips(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let top_side = if vs.game.flipped { Side::White } else { Side::Black };
    let bot_side = top_side.opposite();
    let (cap_by_w, cap_by_b) = vs.game.captured_pieces();
    let (mat_w, mat_b) = vs.game.position.material_score();

    draw_one_player_strip(
        surf,
        font,
        layout::TOP_PLAYER_RECT,
        top_side,
        vs.game,
        if top_side == Side::White { &cap_by_w } else { &cap_by_b },
        if top_side == Side::White { mat_w - mat_b } else { mat_b - mat_w },
        p,
    );
    draw_one_player_strip(
        surf,
        font,
        layout::BOT_PLAYER_RECT,
        bot_side,
        vs.game,
        if bot_side == Side::White { &cap_by_w } else { &cap_by_b },
        if bot_side == Side::White { mat_w - mat_b } else { mat_b - mat_w },
        p,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_one_player_strip(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    side: Side,
    game: &ChessGame,
    captured: &[PieceKind],
    mat_delta: i32,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let is_turn = game.position.side_to_move == side && !game.outcome().is_over();
    let bg = if is_turn { c(p.raised) } else { c(p.inset) };
    let border = if is_turn { c(p.accent) } else { c(p.line) };
    surf.fill_rounded_rect(rect, 5, bg);
    surf.draw_rounded_outline(rect, 5, border);

    // Side color badge circle
    let cy = (rect.top + rect.bottom) / 2;
    let badge_fill = if side == Side::White {
        Color::rgb(245, 240, 228)
    } else {
        Color::rgb(26, 32, 44)
    };
    surf.fill_circle(rect.left + 12, cy, 6, c(p.line), rect);
    surf.fill_circle(rect.left + 12, cy, 5, badge_fill, rect);

    let role = if game.mode.is_ai_side(side) {
        format!("{} • AI (D{})", side.name(), game.ai_depth)
    } else if game.mode == OpponentMode::TwoPlayer {
        format!("{} • Player", side.name())
    } else {
        format!("{} • You", side.name())
    };
    let text_y = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        if is_turn { Weight::Bold } else { Weight::Regular },
        12,
        rect.left + 24,
        text_y,
        &role,
        if is_turn { c(p.text) } else { c(p.muted) },
        Rect::new(rect.left + 22, rect.top, rect.left + 174, rect.bottom),
    );

    // Turn pulse indicator pill
    if is_turn {
        let turn_r = Rect::from_xywh(rect.left + 176, rect.top + 4, 46, rect.height() - 8);
        surf.fill_rounded_rect(turn_r, 4, Color::rgb(30, 128, 96));
        let tw = fonts::text_width(Weight::Bold, 12, "TURN");
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            turn_r.left + (turn_r.width() - tw) / 2,
            turn_r.top + (turn_r.height() - FONT_H) / 2,
            "TURN",
            Color::rgb(236, 253, 245),
            turn_r,
        );
    }

    // Captured pieces tray on the right side
    let mut cx = rect.right - 8;
    if mat_delta > 0 {
        let adv = format!("+{mat_delta}");
        let aw = fonts::text_width(Weight::Bold, 12, &adv);
        cx -= aw + 2;
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            cx,
            text_y,
            &adv,
            Color::rgb(74, 222, 128),
            rect,
        );
        cx -= 6;
    }
    let captured_side = side.opposite();
    let max_icons = ((cx - (rect.left + 228)) / 13).max(0) as usize;
    let shown = captured.len().min(max_icons);
    for &kind in captured.iter().take(shown).rev() {
        cx -= 13;
        sprites::draw_piece_mini(surf, cx, rect.top + 6, Piece::new(captured_side, kind), rect);
    }
}

fn draw_board(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, vs: &ViewState<'_>) {
    let bc = board_colors(vs.game.board_theme);
    let flipped = vs.game.flipped;

    // Outer frame bevel + inner playing-field border
    surf.fill_rounded_rect(layout::BOARD_FRAME_RECT, 6, bc.frame);
    surf.draw_rounded_outline(layout::BOARD_FRAME_RECT, 6, bc.frame_hi);
    let inner_border = Rect::new(
        layout::BOARD_RECT.left - 1,
        layout::BOARD_RECT.top - 1,
        layout::BOARD_RECT.right + 1,
        layout::BOARD_RECT.bottom + 1,
    );
    surf.draw_rect_outline(inner_border, bc.frame_hi, 1);

    // Dedicated bezel coordinate rails (100% unobstructed by piece sprites)
    let rail_ink = Color::rgb(226, 216, 198);
    for disp_row in 0..8i32 {
        let rank_idx = if flipped { disp_row as u8 } else { (7 - disp_row) as u8 };
        let ch = [b'1' + rank_idx];
        if let Ok(s) = core::str::from_utf8(&ch) {
            let cy = layout::BOARD_Y + disp_row * layout::SQ_SIZE + (layout::SQ_SIZE - FONT_H) / 2;
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                layout::BOARD_FRAME_RECT.left + 7,
                cy,
                s,
                rail_ink,
                layout::BOARD_FRAME_RECT,
            );
        }
    }
    for disp_col in 0..8i32 {
        let file_idx = if flipped { (7 - disp_col) as u8 } else { disp_col as u8 };
        let ch = [b'a' + file_idx];
        if let Ok(s) = core::str::from_utf8(&ch) {
            let lw = fonts::text_width(Weight::Bold, 12, s);
            let cx = layout::BOARD_X + disp_col * layout::SQ_SIZE + (layout::SQ_SIZE - lw) / 2;
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                cx,
                layout::BOARD_RECT.bottom + 4,
                s,
                rail_ink,
                layout::BOARD_FRAME_RECT,
            );
        }
    }

    let last_mv = vs.game.last_move();
    let checked_king = if vs.game.position.in_check(vs.game.position.side_to_move) {
        vs.game.position.king_square(vs.game.position.side_to_move)
    } else {
        None
    };

    for idx in 0..64u8 {
        let sq = Square(idx);
        let r = layout::square_rect(sq, flipped);
        let is_light = sq.is_light();
        let base_color = if is_light { bc.light } else { bc.dark };
        surf.fill_rect(r, base_color);

        // Last move highlight (warm golden amber)
        if let Some(lm) = last_mv {
            if lm.from == sq || lm.to == sq {
                surf.fill_rect_alpha(r, Color::rgb(245, 198, 56), 108);
            }
        }

        // AI Hint highlight (vibrant emerald-cyan)
        if let Some(hm) = vs.hint {
            if hm.from == sq || hm.to == sq {
                surf.fill_rect_alpha(r, Color::rgb(16, 185, 129), 92);
                surf.draw_rect_outline(r, Color::rgb(52, 211, 153), 2);
            }
        }

        // Selected square highlight
        if vs.selected == Some(sq) {
            surf.fill_rect_alpha(r, Color::rgb(56, 189, 248), 115);
            surf.draw_rect_outline(r, Color::rgb(14, 165, 233), 2);
        }

        // Hover highlight on board square
        if vs.hover == Some(Hit::Square(sq)) && vs.selected != Some(sq) {
            surf.fill_rect_alpha(r, Color::rgb(255, 255, 255), 32);
        }

        // Checked King crimson alert glow
        if checked_king == Some(sq) {
            surf.fill_rect_alpha(r, Color::rgb(225, 29, 72), 145);
            surf.draw_rect_outline(r, Color::rgb(251, 113, 133), 2);
        }

        // Draw piece sprite
        if let Some(piece) = vs.game.position.piece_at(sq) {
            sprites::draw_piece_large(surf, r, piece);
        }

        // Draw legal move destination marker
        if let Some(target_mv) = vs.legal_targets.iter().find(|m| m.to == sq) {
            let is_capture = vs.game.position.piece_at(sq).is_some() || target_mv.is_en_passant;
            if is_capture {
                // Crisp corner brackets around capturable piece
                let mk = Color::rgb(244, 63, 94);
                let l = 11;
                let t = 3;
                surf.fill_rect(Rect::from_xywh(r.left + 2, r.top + 2, l, t), mk);
                surf.fill_rect(Rect::from_xywh(r.left + 2, r.top + 2, t, l), mk);
                surf.fill_rect(Rect::from_xywh(r.right - 2 - l, r.top + 2, l, t), mk);
                surf.fill_rect(Rect::from_xywh(r.right - 2 - t, r.top + 2, t, l), mk);
                surf.fill_rect(Rect::from_xywh(r.left + 2, r.bottom - 2 - t, l, t), mk);
                surf.fill_rect(Rect::from_xywh(r.left + 2, r.bottom - 2 - l, t, l), mk);
                surf.fill_rect(Rect::from_xywh(r.right - 2 - l, r.bottom - 2 - t, l, t), mk);
                surf.fill_rect(Rect::from_xywh(r.right - 2 - t, r.bottom - 2 - l, t, l), mk);
            } else {
                // Translucent center dot for quiet legal destination
                let cx = (r.left + r.right) / 2;
                let cy = (r.top + r.bottom) / 2;
                surf.fill_circle(cx, cy, 8, Color::rgb(22, 32, 46), r);
                surf.fill_circle(cx, cy, 6, Color::rgb(56, 189, 248), r);
            }
        }

        // Keyboard focus ring
        if vs.cursor == Some(sq) {
            let inner = Rect::new(r.left + 2, r.top + 2, r.right - 2, r.bottom - 2);
            surf.draw_rect_outline(inner, Color::rgb(251, 191, 36), 2);
        }
    }
}

fn draw_status_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let card = layout::STATUS_CARD;
    draw_card(surf, card, p);

    let outcome = vs.game.outcome();
    let in_chk = vs.game.position.in_check(vs.game.position.side_to_move);
    let (headline, headline_color) = match outcome {
        GameOutcome::Checkmate(winner) => (
            format!("Checkmate! {} wins", winner.name()),
            Color::rgb(74, 222, 128),
        ),
        GameOutcome::DrawStalemate => ("Stalemate — Draw".into(), Color::rgb(251, 191, 36)),
        GameOutcome::DrawFiftyMove => ("Draw — 50-Move Rule".into(), Color::rgb(251, 191, 36)),
        GameOutcome::DrawRepetition => ("Draw — 3x Repetition".into(), Color::rgb(251, 191, 36)),
        GameOutcome::DrawInsufficientMaterial => {
            ("Draw — Insufficient Material".into(), Color::rgb(251, 191, 36))
        }
        GameOutcome::Ongoing if in_chk => (
            format!("CHECK! {} to move", vs.game.position.side_to_move.name()),
            c(p.danger),
        ),
        GameOutcome::Ongoing => (
            format!("{} to move", vs.game.position.side_to_move.name()),
            c(p.text),
        ),
    };

    let inner = Rect::new(card.left + 10, card.top + 4, card.right - 10, card.bottom - 4);
    fonts::draw_text(surf, font, Weight::Bold, 16, inner.left, card.top + 6, &headline, headline_color, inner);

    let opening = vs.game.opening_name();
    fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, card.top + 26, opening, c(p.accent), inner);

    let legal_cnt = vs.game.legal_moves().len();
    let eval_s = format_eval_cp(vs.game.last_eval_cp);
    let meta = format!(
        "Move {}  •  Eval {}  •  {} legal",
        vs.game.position.fullmove_number, eval_s, legal_cnt
    );
    fonts::draw_text(surf, font, Weight::Regular, 12, inner.left, card.top + 43, &meta, c(p.muted), inner);
}

fn draw_settings_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let card = layout::SETTINGS_CARD;
    draw_card(surf, card, p);

    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        card.left + 10,
        card.top + 6,
        "OPPONENT & AI DEPTH",
        c(p.muted),
        card,
    );

    draw_pill_btn(
        surf,
        font,
        layout::BTN_MODE_AI_W,
        "vs AI (W)",
        vs.game.mode == OpponentMode::AiPlaysBlack,
        vs.hover == Some(Hit::ModeAiBlack),
        false,
        p,
    );
    draw_pill_btn(
        surf,
        font,
        layout::BTN_MODE_AI_B,
        "vs AI (B)",
        vs.game.mode == OpponentMode::AiPlaysWhite,
        vs.hover == Some(Hit::ModeAiWhite),
        false,
        p,
    );
    draw_pill_btn(
        surf,
        font,
        layout::BTN_MODE_2P,
        "2 Players",
        vs.game.mode == OpponentMode::TwoPlayer,
        vs.hover == Some(Hit::ModeTwoPlayer),
        false,
        p,
    );

    draw_pill_btn(
        surf,
        font,
        layout::BTN_DEPTH_1,
        "D1 Fast",
        vs.game.ai_depth == 1,
        vs.hover == Some(Hit::Depth(1)),
        false,
        p,
    );
    draw_pill_btn(
        surf,
        font,
        layout::BTN_DEPTH_2,
        "D2 Club",
        vs.game.ai_depth == 2,
        vs.hover == Some(Hit::Depth(2)),
        false,
        p,
    );
    draw_pill_btn(
        surf,
        font,
        layout::BTN_DEPTH_3,
        "D3 Deep",
        vs.game.ai_depth == 3,
        vs.hover == Some(Hit::Depth(3)),
        false,
        p,
    );
}

fn draw_inspector_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let card = layout::INSPECTOR_CARD;
    draw_card(surf, card, p);
    if vs.focus == FocusArea::Inspector {
        surf.draw_rounded_outline(card, 7, c(p.accent));
    }

    draw_pill_btn(
        surf,
        font,
        layout::TAB_MOVES,
        "Moves",
        vs.tab == InspectorTab::Moves,
        vs.hover == Some(Hit::Tab(InspectorTab::Moves)),
        false,
        p,
    );
    draw_pill_btn(
        surf,
        font,
        layout::TAB_OPENINGS,
        "Openings",
        vs.tab == InspectorTab::Openings,
        vs.hover == Some(Hit::Tab(InspectorTab::Openings)),
        false,
        p,
    );
    draw_pill_btn(
        surf,
        font,
        layout::TAB_PGN,
        "PGN / FEN",
        vs.tab == InspectorTab::Pgn,
        vs.hover == Some(Hit::Tab(InspectorTab::Pgn)),
        false,
        p,
    );

    match vs.tab {
        InspectorTab::Moves => draw_moves_tab(surf, font, vs, p),
        InspectorTab::Openings => draw_openings_tab(surf, font, vs, p),
        InspectorTab::Pgn => draw_pgn_tab(surf, font, vs, p),
    }
}

fn draw_moves_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let body = layout::INSPECTOR_BODY;

    // Header bar
    let hdr = Rect::new(body.left, body.top, body.right, body.top + 20);
    surf.fill_rect(Rect::new(body.left, body.top + 20, body.right, body.top + 21), c(p.line));
    fonts::draw_text(surf, font, Weight::Bold, 12, body.left + 8, body.top + 2, "#", c(p.muted), hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, body.left + 44, body.top + 2, "White", c(p.muted), hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, body.left + 136, body.top + 2, "Black", c(p.muted), hdr);
    fonts::draw_text(surf, font, Weight::Bold, 12, body.left + 224, body.top + 2, "Eval", c(p.muted), hdr);

    let rows = vs.game.move_rows();
    let max_scroll = rows.len().saturating_sub(layout::MOVE_ROWS_VISIBLE);
    let scroll = vs.move_scroll.min(max_scroll);

    draw_pill_btn_ex(
        surf,
        font,
        layout::BTN_SCROLL_UP,
        "^",
        false,
        vs.hover == Some(Hit::ScrollUp),
        false,
        scroll > 0,
        p,
    );
    draw_pill_btn_ex(
        surf,
        font,
        layout::BTN_SCROLL_DOWN,
        "v",
        false,
        vs.hover == Some(Hit::ScrollDown),
        false,
        scroll < max_scroll,
        p,
    );

    if rows.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            body.left + 12,
            body.top + 38,
            "No moves played yet.",
            c(p.muted),
            body,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            body.left + 12,
            body.top + 58,
            "Click a piece, type a move, or press AI.",
            c(p.muted),
            body,
        );
        return;
    }

    let last_ply = vs.game.history.len().saturating_sub(1);

    for (vis_idx, pair) in rows.iter().skip(scroll).take(layout::MOVE_ROWS_VISIBLE).enumerate() {
        let rr = layout::move_row_rect(vis_idx);
        if vis_idx % 2 == 1 {
            surf.fill_rounded_rect(rr, 3, c(p.surface));
        }
        let ty = rr.top + (rr.height() - FONT_H) / 2;
        let num_s = format!("{}.", pair.num);
        fonts::draw_text(surf, font, Weight::Regular, 12, rr.left + 6, ty, &num_s, c(p.muted), rr);

        if let Some((ply, san)) = pair.white {
            let cell = Rect::from_xywh(rr.left + 38, rr.top + 1, 86, rr.height() - 2);
            let is_last = ply == last_ply;
            if is_last {
                surf.fill_rounded_rect(cell, 3, c(p.selection));
            }
            fonts::draw_text(
                surf,
                font,
                if is_last { Weight::Bold } else { Weight::Regular },
                12,
                cell.left + 5,
                ty,
                san,
                if is_last { c(p.on_selection) } else { c(p.text) },
                cell,
            );
        } else {
            fonts::draw_text(surf, font, Weight::Regular, 12, rr.left + 43, ty, "...", c(p.muted), rr);
        }

        if let Some((ply, san)) = pair.black {
            let cell = Rect::from_xywh(rr.left + 130, rr.top + 1, 86, rr.height() - 2);
            let is_last = ply == last_ply;
            if is_last {
                surf.fill_rounded_rect(cell, 3, c(p.selection));
            }
            fonts::draw_text(
                surf,
                font,
                if is_last { Weight::Bold } else { Weight::Regular },
                12,
                cell.left + 5,
                ty,
                san,
                if is_last { c(p.on_selection) } else { c(p.text) },
                cell,
            );
        }

        let ev_s = format_eval_cp(pair.eval_cp);
        let ev_ink = if pair.eval_cp > 40 {
            Color::rgb(134, 239, 172)
        } else if pair.eval_cp < -40 {
            Color::rgb(252, 165, 165)
        } else {
            c(p.muted)
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, rr.left + 224, ty, &ev_s, ev_ink, rr);
    }
}

fn draw_openings_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    for (i, &preset) in PresetKind::ALL.iter().enumerate() {
        let r = layout::preset_row_rect(i);
        let active = vs.game.preset == preset;
        let hovered = vs.hover == Some(Hit::Preset(preset));
        let kb_focused = vs.focus == FocusArea::Inspector && vs.preset_cursor == i;
        let bg = if active {
            c(p.selection)
        } else if hovered || kb_focused {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if kb_focused {
            Color::rgb(251, 191, 36)
        } else if active || hovered {
            c(p.accent)
        } else {
            c(p.line)
        };
        let title_ink = if active { c(p.on_selection) } else { c(p.text) };
        let sub_ink = if active { c(p.on_selection) } else { c(p.muted) };

        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, border);
        fonts::draw_text(surf, font, Weight::Bold, 12, r.left + 8, r.top, preset.title(), title_ink, r);
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 8, r.top + 15, preset.subtitle(), sub_ink, r);
    }
}

fn draw_pgn_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let body = layout::INSPECTOR_BODY;

    let pgn_box = layout::PGN_BOX_RECT;
    surf.fill_rounded_rect(pgn_box, 4, c(p.surface));
    surf.draw_rounded_outline(pgn_box, 4, c(p.line));

    let hdr_line = format!(
        "[FreeModOS Chess]  Result: {}",
        vs.game.outcome().pgn_result()
    );
    surf.draw_text_8x16(font, pgn_box.left + 6, pgn_box.top + 4, &hdr_line, c(p.accent), None, pgn_box);
    let movetext = vs.game.pgn_movetext();
    let lines = wrap_ascii_words(&movetext, 35, 4);
    for (i, line) in lines.iter().enumerate() {
        let y = pgn_box.top + 22 + (i as i32) * 16;
        surf.draw_text_8x16(font, pgn_box.left + 6, y, line, c(p.text), None, pgn_box);
    }

    // FEN readout
    let fen_box = layout::FEN_BOX_RECT;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        fen_box.left + 2,
        fen_box.top,
        "FEN:",
        c(p.muted),
        fen_box,
    );
    let fen = vs.game.position.to_fen();
    let fen_lines = wrap_ascii_chars(&fen, 36, 2);
    for (i, fl) in fen_lines.iter().enumerate() {
        let y = fen_box.top + 16 + (i as i32) * 16;
        surf.draw_text_8x16(font, fen_box.left + 2, y, fl, c(p.accent), None, fen_box);
    }

    // Search telemetry
    let stats = if vs.game.last_search_nodes > 0 {
        format!(
            "AI Search: D{} • {} nodes • Eval {}",
            vs.game.last_search_depth,
            vs.game.last_search_nodes,
            format_eval_cp(vs.game.last_eval_cp)
        )
    } else {
        format!(
            "Static Eval: {} • Click PGN to save/copy",
            format_eval_cp(vs.game.last_eval_cp)
        )
    };
    let stats_r = layout::SEARCH_STATS_RECT;
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        stats_r.left + 2,
        stats_r.top + 1,
        &stats,
        c(p.muted),
        body,
    );
}

fn draw_move_input_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let r = layout::INPUT_MOVE_RECT;
    let focused = vs.focus == FocusArea::MoveInput;
    let hovered = vs.hover == Some(Hit::MoveInput);

    let bg = if focused { c(p.raised) } else { c(p.inset) };
    let border = if focused || hovered {
        c(p.accent)
    } else {
        c(p.line)
    };
    surf.fill_rounded_rect(r, 5, bg);
    surf.draw_rounded_outline(r, 5, border);
    if focused {
        let inner_ring = Rect::new(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 4, c(p.accent));
    }

    let text_clip = Rect::new(r.left + 8, r.top + 2, r.right - 8, r.bottom - 2);
    let ty = r.top + (r.height() - FONT_H) / 2;

    if vs.move_input.is_empty() {
        let placeholder = if focused {
            "Type move (d4, Nf3, e2e4, O-O)..."
        } else {
            "Move (d4, Nf3, e2e4, O-O) or FEN"
        };
        let px = if focused { text_clip.left + 4 } else { text_clip.left };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            px,
            ty,
            placeholder,
            c(p.muted),
            text_clip,
        );
        if focused {
            surf.fill_rect(Rect::from_xywh(text_clip.left, r.top + 6, 2, r.height() - 12), c(p.accent));
        }
    } else {
        // Show trailing slice if longer than input box width
        let max_w = (text_clip.width() - 6).max(16);
        let mut shown = vs.move_input;
        while fonts::text_width(Weight::Regular, 12, shown) > max_w && shown.len() > 1 {
            if let Some((idx, _)) = shown.char_indices().nth(1) {
                shown = &shown[idx..];
            } else {
                break;
            }
        }
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            text_clip.left,
            ty,
            shown,
            c(p.text),
            text_clip,
        );
        if focused {
            let tw = fonts::text_width(Weight::Regular, 12, shown);
            let cx = (text_clip.left + tw + 2).min(text_clip.right - 2);
            surf.fill_rect(Rect::from_xywh(cx, r.top + 6, 2, r.height() - 12), c(p.accent));
        }
    }

    let can_play = !vs.game.outcome().is_over() || vs.move_input.contains('/');
    draw_pill_btn_ex(
        surf,
        font,
        layout::BTN_PLAY_MOVE,
        "Play",
        false,
        vs.hover == Some(Hit::BtnPlayMove),
        !vs.move_input.is_empty() && can_play,
        can_play,
        p,
    );
}

fn wrap_ascii_words(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if line.is_empty() {
            for ch in word.chars().take(max_chars) {
                line.push(if ch.is_ascii() { ch } else { '-' });
            }
        } else if line.len() + 1 + word.len() <= max_chars {
            line.push(' ');
            for ch in word.chars() {
                line.push(if ch.is_ascii() { ch } else { '-' });
            }
        } else {
            out.push(line);
            if out.len() >= max_lines {
                return out;
            }
            line = String::new();
            for ch in word.chars().take(max_chars) {
                line.push(if ch.is_ascii() { ch } else { '-' });
            }
        }
    }
    if !line.is_empty() && out.len() < max_lines {
        out.push(line);
    }
    out
}

fn wrap_ascii_chars(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        cur.push(if ch.is_ascii() { ch } else { '-' });
        if cur.len() >= max_chars {
            out.push(cur);
            if out.len() >= max_lines {
                return out;
            }
            cur = String::new();
        }
    }
    if !cur.is_empty() && out.len() < max_lines {
        out.push(cur);
    }
    out
}

fn draw_actions_card(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    draw_card(surf, layout::ACTIONS_CARD, p);
    let game_over = vs.game.outcome().is_over();

    draw_pill_btn(surf, font, layout::BTN_NEW, "New", false, vs.hover == Some(Hit::BtnNew), false, p);
    draw_pill_btn_ex(
        surf,
        font,
        layout::BTN_UNDO,
        "Undo",
        false,
        vs.hover == Some(Hit::BtnUndo),
        false,
        !vs.game.history.is_empty(),
        p,
    );
    draw_pill_btn_ex(
        surf,
        font,
        layout::BTN_HINT,
        "Hint",
        vs.hint.is_some(),
        vs.hover == Some(Hit::BtnHint),
        false,
        !game_over,
        p,
    );
    draw_pill_btn(
        surf,
        font,
        layout::BTN_FLIP,
        "Flip",
        vs.game.flipped,
        vs.hover == Some(Hit::BtnFlip),
        false,
        p,
    );

    draw_pill_btn_ex(
        surf,
        font,
        layout::BTN_AI_MOVE,
        "AI Move",
        false,
        vs.hover == Some(Hit::BtnAiMove),
        true,
        !game_over,
        p,
    );
    draw_pill_btn(surf, font, layout::BTN_PGN, "PGN", false, vs.hover == Some(Hit::BtnPgn), false, p);
    draw_pill_btn(surf, font, layout::BTN_SAVE, "Save", false, vs.hover == Some(Hit::BtnSave), false, p);
    draw_pill_btn(
        surf,
        font,
        layout::BTN_THEME,
        board_theme_name(vs.game.board_theme),
        false,
        vs.hover == Some(Hit::BtnTheme),
        false,
        p,
    );
}

fn draw_footer(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    let bar = layout::FOOTER_RECT;
    surf.fill_rect(bar, c(p.bar));
    surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), c(p.line));

    let ty = bar.top + (bar.height() - FONT_H) / 2;
    let keys = "Tab:Focus  /:Move  N:New  U:Undo  H:Hint  A:AI  F:Flip";
    let kw = fonts::text_width(Weight::Regular, 12, keys);
    let left_clip_r = (bar.right - kw - 18).max(bar.left + 8);
    let left_clip = Rect::new(bar.left + 8, bar.top, left_clip_r, bar.bottom);
    fonts::draw_text(surf, font, Weight::Regular, 12, bar.left + 10, ty, vs.status_msg, c(p.text), left_clip);

    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        12,
        bar.right - kw - 10,
        ty,
        keys,
        c(p.muted),
        bar,
    );
}

fn draw_promo_modal(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    vs: &ViewState<'_>,
    p: &gui_core::appearance::Palette,
) {
    let c = Color::from_xrgb_u32;
    // Dim board behind modal
    surf.fill_rect_alpha(layout::BOARD_RECT, Color::rgb(8, 12, 20), 140);

    let modal = layout::PROMO_MODAL_RECT;
    surf.draw_drop_shadow(modal, 8, 8, layout::BOARD_FRAME_RECT);
    surf.fill_rounded_rect(modal, 8, c(p.inset));
    surf.draw_rounded_outline(modal, 8, c(p.accent));

    let title = "Promote Pawn (Q / R / B / N)";
    let tw = fonts::text_width(Weight::Bold, 14, title);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        14,
        modal.left + (modal.width() - tw) / 2,
        modal.top + 12,
        title,
        c(p.text),
        modal,
    );

    let side = vs.game.position.side_to_move;
    let labels = ["Queen", "Rook", "Bishop", "Knight"];
    for (i, &kind) in layout::PROMO_CHOICES.iter().enumerate() {
        let r = layout::promo_choice_rect(i);
        let hovered = vs.hover == Some(Hit::PromoteChoice(kind));
        surf.fill_rounded_rect(r, 6, if hovered { c(p.selection) } else { c(p.raised) });
        surf.draw_rounded_outline(r, 6, if hovered { c(p.accent) } else { c(p.line) });
        let sprite_box = Rect::from_xywh(r.left + 3, r.top + 4, 54, 54);
        sprites::draw_piece_large(surf, sprite_box, Piece::new(side, kind));
        let lw = fonts::text_width(Weight::Bold, 12, labels[i]);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            r.left + (r.width() - lw) / 2,
            r.bottom - 18,
            labels[i],
            if hovered { c(p.on_selection) } else { c(p.text) },
            r,
        );
    }
}
