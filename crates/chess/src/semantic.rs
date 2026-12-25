//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for FreeModOS Chess.
//! Compiled on both host (`cargo test`) and bare-metal `target_os = "none"`.

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree, MAX_NODES};

use crate::engine::{
    board_theme_name, format_eval_cp, GameOutcome, OpponentMode, PresetKind, Side, Square,
};
use crate::layout::{self, Hit, InspectorTab, PROMO_CHOICES};
use crate::ui_state::{FocusArea, UiState};

// ============================================================================
// Stable Semantic Node IDs
// ============================================================================

// Tabs / Navigation (10..29)
pub const NODE_TAB_MOVES: u32 = 10;
pub const NODE_TAB_OPENINGS: u32 = 11;
pub const NODE_TAB_PGN: u32 = 12;

// Settings & Action Controls (30..59)
pub const NODE_BTN_MODE_AI_W: u32 = 30;
pub const NODE_BTN_MODE_AI_B: u32 = 31;
pub const NODE_BTN_MODE_2P: u32 = 32;
pub const NODE_BTN_DEPTH_1: u32 = 33;
pub const NODE_BTN_DEPTH_2: u32 = 34;
pub const NODE_BTN_DEPTH_3: u32 = 35;

pub const NODE_BTN_NEW: u32 = 40;
pub const NODE_BTN_UNDO: u32 = 41;
pub const NODE_BTN_HINT: u32 = 42;
pub const NODE_BTN_FLIP: u32 = 43;
pub const NODE_BTN_AI_MOVE: u32 = 44;
pub const NODE_BTN_PGN: u32 = 45;
pub const NODE_BTN_SAVE: u32 = 46;
pub const NODE_BTN_THEME: u32 = 47;
pub const NODE_BTN_PLAY_MOVE: u32 = 48;

pub const NODE_BTN_SCROLL_UP: u32 = 50;
pub const NODE_BTN_SCROLL_DOWN: u32 = 51;

// Textbox Input (60..79)
pub const NODE_INPUT_MOVE: u32 = 60;

// Inspector List / Document Nodes (80..119)
pub const NODE_MOVE_ROW_BASE: u32 = 80; // 80..=86 (up to 7 visible move rows)
pub const NODE_PRESET_BASE: u32 = 90; // 90..=94 (5 opening/puzzle presets)
pub const NODE_PGN_DOC: u32 = 100;
pub const NODE_FEN_READOUT: u32 = 101;
pub const NODE_SEARCH_STATS: u32 = 102;

// Always-Visible Status & Readouts (120..139)
pub const NODE_GAME_STATE: u32 = 120;
pub const NODE_OPENING: u32 = 121;
pub const NODE_EVAL: u32 = 122;
pub const NODE_TOP_PLAYER: u32 = 123;
pub const NODE_BOT_PLAYER: u32 = 124;
pub const NODE_BOARD_FEN: u32 = 125;
pub const NODE_LEGAL_MOVES: u32 = 126;
pub const NODE_LAST_MOVE: u32 = 127;
pub const NODE_STATUS_BAR: u32 = 128;

// Promotion Modal (140..144)
pub const NODE_PROMO_BASE: u32 = 140; // 140..=143 (Q, R, B, N)
pub const NODE_PROMO_DIALOG: u32 = 144;

// Interactive Chessboard Squares (200..263 = NODE_SQUARE_BASE + sq.0)
pub const NODE_SQUARE_BASE: u32 = 200;

fn format_player_summary(ui: &UiState, side: Side) -> String {
    let is_turn = ui.game.position.side_to_move == side && !ui.game.outcome().is_over();
    let role = if ui.game.mode.is_ai_side(side) {
        format!("{} AI (D{})", side.name(), ui.game.ai_depth)
    } else if ui.game.mode == OpponentMode::TwoPlayer {
        format!("{} Player", side.name())
    } else {
        format!("{} You", side.name())
    };
    let (mw, mb) = ui.game.position.material_score();
    let delta = if side == Side::White { mw - mb } else { mb - mw };
    let mut s = role;
    if is_turn {
        s.push_str(" [TURN]");
    }
    if delta > 0 {
        s.push_str(&format!(" +{delta}"));
    }
    s
}

fn format_legal_moves_summary(ui: &UiState) -> String {
    if ui.game.outcome().is_over() {
        return String::from("None (game over)");
    }
    let legal = ui.game.position.legal_moves();
    if legal.is_empty() {
        return String::from("None");
    }
    let mut out = String::new();
    let subset = if let Some(sel) = ui.selected {
        out.push_str(&format!("{}: ", sel.to_string_alg()));
        &ui.legal_targets[..]
    } else {
        &legal[..]
    };
    let mut shown = 0usize;
    for &mv in subset {
        let san = ui.game.position.move_to_san(mv, &legal);
        let sep = if shown == 0 { "" } else { ", " };
        if out.len() + sep.len() + san.len() > 86 {
            let rem = subset.len().saturating_sub(shown);
            if rem > 0 {
                out.push_str(&format!(" (+{rem})"));
            }
            break;
        }
        out.push_str(sep);
        out.push_str(&san);
        shown += 1;
    }
    out
}

/// Builds a deterministic, bounded (`<= 96` nodes) OS-native Semantic UI tree from `UiState`
/// using the exact window-local coordinates painted by `render.rs`.
pub fn build_semantic_tree(ui: &UiState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let game_over = ui.game.outcome().is_over();
    let legal_cnt = ui.game.legal_moves().len();

    // 1. Always-visible Readouts & Status (so LLMs read complete game state on ANY tab)
    let outcome_text = match ui.game.outcome() {
        GameOutcome::Checkmate(w) => format!("Checkmate! {} wins", w.name()),
        GameOutcome::DrawStalemate => String::from("Stalemate - Draw"),
        GameOutcome::DrawFiftyMove => String::from("Draw - 50-Move Rule"),
        GameOutcome::DrawRepetition => String::from("Draw - 3x Repetition"),
        GameOutcome::DrawInsufficientMaterial => String::from("Draw - Insufficient Material"),
        GameOutcome::Ongoing => {
            let chk = if ui.game.position.in_check(ui.game.position.side_to_move) {
                "CHECK! "
            } else {
                ""
            };
            format!(
                "{}{} to move (Move {}, {} legal)",
                chk,
                ui.game.position.side_to_move.name(),
                ui.game.position.fullmove_number,
                legal_cnt
            )
        }
    };
    tree.label_val(NODE_GAME_STATE, layout::STATUS_HEADLINE_RECT, "Game State", &outcome_text);
    tree.label_val(NODE_OPENING, layout::STATUS_OPENING_RECT, "Opening", ui.game.opening_name());

    let eval_s = format_eval_cp(ui.game.last_eval_cp);
    let eval_val = if ui.game.last_search_nodes > 0 {
        format!(
            "{} (D{}, {} nodes)",
            eval_s, ui.game.last_search_depth, ui.game.last_search_nodes
        )
    } else {
        eval_s
    };
    tree.label_val(NODE_EVAL, layout::EVAL_LABEL_RECT, "Evaluation", &eval_val);

    let top_side = if ui.game.flipped { Side::White } else { Side::Black };
    let bot_side = top_side.opposite();
    tree.label_val(
        NODE_TOP_PLAYER,
        layout::TOP_PLAYER_RECT,
        "Top Player",
        &format_player_summary(ui, top_side),
    );
    tree.label_val(
        NODE_BOT_PLAYER,
        layout::BOT_PLAYER_RECT,
        "Bottom Player",
        &format_player_summary(ui, bot_side),
    );
    tree.panel(
        NODE_BOARD_FEN,
        layout::BOARD_FRAME_RECT,
        "Chessboard FEN",
        &ui.game.position.to_fen(),
    );
    tree.label_val(
        NODE_LEGAL_MOVES,
        layout::STATUS_META_RECT,
        "Legal Moves",
        &format_legal_moves_summary(ui),
    );

    let last_mv_val = if let Some(h) = ui.hint {
        let legal = ui.game.position.legal_moves();
        let hsan = ui.game.position.move_to_san(h, &legal);
        format!("Hint: {} ({})", hsan, h.to_uci())
    } else if let Some(last) = ui.game.history.last() {
        format!(
            "{} ({}, Eval {})",
            last.san,
            last.uci,
            format_eval_cp(last.eval_after_cp)
        )
    } else {
        String::from("None")
    };
    tree.label_val(NODE_LAST_MOVE, layout::EVAL_BAR_RECT, "Last Move", &last_mv_val);
    tree.label_val(NODE_STATUS_BAR, layout::FOOTER_RECT, "Status", &ui.status_msg);

    // 2. Settings Card Controls
    tree.button(
        NODE_BTN_MODE_AI_W,
        layout::BTN_MODE_AI_W,
        "Play White vs AI",
        true,
        ui.game.mode == OpponentMode::AiPlaysBlack,
    );
    tree.button(
        NODE_BTN_MODE_AI_B,
        layout::BTN_MODE_AI_B,
        "Play Black vs AI",
        true,
        ui.game.mode == OpponentMode::AiPlaysWhite,
    );
    tree.button(
        NODE_BTN_MODE_2P,
        layout::BTN_MODE_2P,
        "2 Players",
        true,
        ui.game.mode == OpponentMode::TwoPlayer,
    );
    tree.button(
        NODE_BTN_DEPTH_1,
        layout::BTN_DEPTH_1,
        "AI Depth 1 Fast",
        true,
        ui.game.ai_depth == 1,
    );
    tree.button(
        NODE_BTN_DEPTH_2,
        layout::BTN_DEPTH_2,
        "AI Depth 2 Club",
        true,
        ui.game.ai_depth == 2,
    );
    tree.button(
        NODE_BTN_DEPTH_3,
        layout::BTN_DEPTH_3,
        "AI Depth 3 Deep",
        true,
        ui.game.ai_depth == 3,
    );

    // 3. Inspector Tabs
    let insp_focused = ui.focus == FocusArea::Inspector;
    tree.tab(
        NODE_TAB_MOVES,
        layout::TAB_MOVES,
        "Moves",
        ui.tab == InspectorTab::Moves,
        insp_focused && ui.tab == InspectorTab::Moves,
    );
    tree.tab(
        NODE_TAB_OPENINGS,
        layout::TAB_OPENINGS,
        "Openings",
        ui.tab == InspectorTab::Openings,
        insp_focused && ui.tab == InspectorTab::Openings,
    );
    tree.tab(
        NODE_TAB_PGN,
        layout::TAB_PGN,
        "PGN / FEN",
        ui.tab == InspectorTab::Pgn,
        insp_focused && ui.tab == InspectorTab::Pgn,
    );

    // 4. Move Input Textbox & Play Button
    tree.textbox(
        NODE_INPUT_MOVE,
        layout::INPUT_MOVE_RECT,
        "Move Input",
        &ui.move_input,
        ui.focus == FocusArea::MoveInput,
    );
    tree.button(
        NODE_BTN_PLAY_MOVE,
        layout::BTN_PLAY_MOVE,
        "Play Move",
        !game_over || ui.move_input.contains('/'),
        false,
    );

    // 5. Action Card Buttons
    tree.button(NODE_BTN_NEW, layout::BTN_NEW, "New Game", true, false);
    tree.button(
        NODE_BTN_UNDO,
        layout::BTN_UNDO,
        "Undo Move",
        !ui.game.history.is_empty(),
        false,
    );
    tree.button(
        NODE_BTN_HINT,
        layout::BTN_HINT,
        "Hint",
        !game_over,
        ui.hint.is_some(),
    );
    tree.button(
        NODE_BTN_FLIP,
        layout::BTN_FLIP,
        "Flip Board",
        true,
        ui.game.flipped,
    );
    tree.button(
        NODE_BTN_AI_MOVE,
        layout::BTN_AI_MOVE,
        "AI Move",
        !game_over,
        false,
    );
    tree.button(NODE_BTN_PGN, layout::BTN_PGN, "Export PGN", true, false);
    tree.button(NODE_BTN_SAVE, layout::BTN_SAVE, "Save Game", true, false);
    let theme_label = format!("Board Theme ({})", board_theme_name(ui.game.board_theme));
    tree.button(NODE_BTN_THEME, layout::BTN_THEME, &theme_label, true, false);

    // 6. Active Inspector Tab Content
    match ui.tab {
        InspectorTab::Moves => {
            let rows = ui.game.move_rows();
            let max_scroll = rows.len().saturating_sub(layout::MOVE_ROWS_VISIBLE);
            let scroll = ui.move_scroll.min(max_scroll);
            tree.button(
                NODE_BTN_SCROLL_UP,
                layout::BTN_SCROLL_UP,
                "Scroll Moves Up",
                scroll > 0,
                false,
            );
            tree.button(
                NODE_BTN_SCROLL_DOWN,
                layout::BTN_SCROLL_DOWN,
                "Scroll Moves Down",
                scroll < max_scroll,
                false,
            );
            for (vis_idx, pair) in rows
                .iter()
                .skip(scroll)
                .take(layout::MOVE_ROWS_VISIBLE)
                .enumerate()
            {
                let rr = layout::move_row_rect(vis_idx);
                let label = format!("Move {}", pair.num);
                let w = pair.white.map(|(_, s)| s).unwrap_or("...");
                let val = if let Some((_, b)) = pair.black {
                    format!("{w} {b} ({})", format_eval_cp(pair.eval_cp))
                } else {
                    format!("{w} ({})", format_eval_cp(pair.eval_cp))
                };
                tree.label_val(NODE_MOVE_ROW_BASE + vis_idx as u32, rr, &label, &val);
            }
        }
        InspectorTab::Openings => {
            for (i, &preset) in PresetKind::ALL.iter().enumerate() {
                let r = layout::preset_row_rect(i);
                let selected = ui.game.preset == preset
                    || (insp_focused && ui.preset_cursor == i);
                tree.list_item(
                    NODE_PRESET_BASE + i as u32,
                    r,
                    preset.title(),
                    preset.subtitle(),
                    selected,
                );
            }
        }
        InspectorTab::Pgn => {
            let movetext = ui.game.pgn_movetext();
            tree.document(
                NODE_PGN_DOC,
                layout::PGN_BOX_RECT,
                "PGN Movetext",
                &movetext,
                insp_focused,
            );
            tree.label_val(
                NODE_FEN_READOUT,
                layout::FEN_BOX_RECT,
                "Position FEN",
                &ui.game.position.to_fen(),
            );
            let stats = if ui.game.last_search_nodes > 0 {
                format!(
                    "D{} | {} nodes | Eval {}",
                    ui.game.last_search_depth,
                    ui.game.last_search_nodes,
                    format_eval_cp(ui.game.last_eval_cp)
                )
            } else {
                format!("Static Eval {}", format_eval_cp(ui.game.last_eval_cp))
            };
            tree.label_val(
                NODE_SEARCH_STATS,
                layout::SEARCH_STATS_RECT,
                "AI Search Stats",
                &stats,
            );
        }
    }

    // 7. Promotion Modal OR Interactive Chessboard Squares (strictly <= MAX_NODES)
    if ui.pending_promo.is_some() {
        tree.panel(
            NODE_PROMO_DIALOG,
            layout::PROMO_MODAL_RECT,
            "Promote Pawn",
            "Choose Queen, Rook, Bishop, or Knight",
        );
        let names = [
            "Promote to Queen",
            "Promote to Rook",
            "Promote to Bishop",
            "Promote to Knight",
        ];
        for (i, &name) in names.iter().enumerate() {
            tree.button(
                NODE_PROMO_BASE + i as u32,
                layout::promo_choice_rect(i),
                name,
                true,
                i == 0,
            );
        }
    } else {
        let mut emitted = [false; 64];
        let flipped = ui.game.flipped;
        let stm = ui.game.position.side_to_move;

        // Priority 1: Legal destination squares of currently selected piece
        if let Some(from) = ui.selected {
            let from_alg = from.to_string_alg();
            for &mv in &ui.legal_targets {
                let idx = mv.to.idx();
                if emitted[idx] || tree.len() >= MAX_NODES {
                    continue;
                }
                emitted[idx] = true;
                let to_alg = mv.to.to_string_alg();
                let label = if let Some(victim) = ui.game.position.piece_at(mv.to) {
                    format!(
                        "{to_alg} Capture {} {}",
                        victim.side.name(),
                        victim.kind.name()
                    )
                } else if mv.is_en_passant {
                    format!("{to_alg} En Passant")
                } else {
                    format!("{to_alg} Move from {from_alg}")
                };
                tree.button(
                    NODE_SQUARE_BASE + mv.to.0 as u32,
                    layout::square_rect(mv.to, flipped),
                    &label,
                    true,
                    ui.cursor == Some(mv.to),
                );
            }
        }

        // Priority 2: Side-to-move pieces
        for idx in 0..64u8 {
            if emitted[idx as usize] || tree.len() >= MAX_NODES {
                continue;
            }
            let sq = Square(idx);
            let Some(piece) = ui.game.position.piece_at(sq) else {
                continue;
            };
            if piece.side != stm {
                continue;
            }
            emitted[idx as usize] = true;
            let alg = sq.to_string_alg();
            let label = format!("{alg} {} {}", piece.side.name(), piece.kind.name());
            let selected = ui.selected == Some(sq);
            let enabled = !game_over && !ui.game.legal_moves_from(sq).is_empty();
            tree.button(
                NODE_SQUARE_BASE + idx as u32,
                layout::square_rect(sq, flipped),
                &label,
                enabled,
                selected,
            );
        }

        // Priority 3: Opponent pieces (if room remains within MAX_NODES)
        for idx in 0..64u8 {
            if emitted[idx as usize] || tree.len() >= MAX_NODES {
                continue;
            }
            let sq = Square(idx);
            let Some(piece) = ui.game.position.piece_at(sq) else {
                continue;
            };
            if piece.side == stm {
                continue;
            }
            emitted[idx as usize] = true;
            let alg = sq.to_string_alg();
            let label = format!("{alg} {} {}", piece.side.name(), piece.kind.name());
            tree.button(
                NODE_SQUARE_BASE + idx as u32,
                layout::square_rect(sq, flipped),
                &label,
                !game_over,
                false,
            );
        }
    }

    tree
}

/// Dispatches an incoming `OP_SEMANTIC_ACT` (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`)
/// against `UiState`. Returns `SemanticOutcome::Ok` when handled.
pub fn handle_semantic_act(
    ui: &mut UiState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Promotion modal nodes (140..=143)
    if (NODE_PROMO_BASE..NODE_PROMO_BASE + 4).contains(&node_id) {
        if ui.pending_promo.is_none() {
            return SemanticOutcome::NotFound;
        }
        let idx = (node_id - NODE_PROMO_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::PromoteChoice(PROMO_CHOICES[idx]));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // Chessboard square nodes (200..=263)
    if (NODE_SQUARE_BASE..NODE_SQUARE_BASE + 64).contains(&node_id) {
        if ui.pending_promo.is_some() {
            return SemanticOutcome::NotFound;
        }
        let sq = Square((node_id - NODE_SQUARE_BASE) as u8);
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::Square(sq));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.focus_square(sq);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // Preset list items (90..=94) — active on Openings tab
    if (NODE_PRESET_BASE..NODE_PRESET_BASE + PresetKind::ALL.len() as u32).contains(&node_id) {
        if ui.tab != InspectorTab::Openings {
            return SemanticOutcome::NotFound;
        }
        let idx = (node_id - NODE_PRESET_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::Preset(PresetKind::ALL[idx]));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.focus = FocusArea::Inspector;
                ui.preset_cursor = idx;
                ui.status_msg = format!("Focused preset: {}", PresetKind::ALL[idx].title());
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        // Tabs
        NODE_TAB_MOVES => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                ui.apply_hit(Hit::Tab(InspectorTab::Moves));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_OPENINGS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                ui.apply_hit(Hit::Tab(InspectorTab::Openings));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_PGN => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                ui.apply_hit(Hit::Tab(InspectorTab::Pgn));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Mode & AI depth selectors
        NODE_BTN_MODE_AI_W => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::ModeAiBlack);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_MODE_AI_B => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::ModeAiWhite);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_MODE_2P => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::ModeTwoPlayer);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_DEPTH_1 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::Depth(1));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_DEPTH_2 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::Depth(2));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_DEPTH_3 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::Depth(3));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Move Input textbox
        NODE_INPUT_MOVE => match action {
            SemanticAction::SetValue(text) => {
                ui.set_move_input_and_eval(text);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                ui.apply_hit(Hit::MoveInput);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnPlayMove);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_PLAY_MOVE => match action {
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnPlayMove);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Action buttons
        NODE_BTN_NEW => match action {
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnNew);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_UNDO => match action {
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnUndo);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_HINT => match action {
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnHint);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                ui.toggle_hint();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_FLIP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                ui.apply_hit(Hit::BtnFlip);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_AI_MOVE => match action {
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnAiMove);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_PGN => match action {
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnPgn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_SAVE => match action {
            SemanticAction::Invoke => {
                ui.apply_hit(Hit::BtnSave);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_THEME => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                ui.apply_hit(Hit::BtnTheme);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Moves tab scroll buttons
        NODE_BTN_SCROLL_UP => {
            if ui.tab != InspectorTab::Moves {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    ui.apply_hit(Hit::ScrollUp);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_SCROLL_DOWN => {
            if ui.tab != InspectorTab::Moves {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    ui.apply_hit(Hit::ScrollDown);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // PGN document node
        NODE_PGN_DOC => {
            if ui.tab != InspectorTab::Pgn {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Focus => {
                    ui.focus = FocusArea::Inspector;
                    ui.status_msg = String::from("Focused PGN Movetext");
                    SemanticOutcome::Ok
                }
                SemanticAction::Invoke => {
                    ui.apply_hit(Hit::BtnPgn);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Non-interactive readouts return Unsupported if targeted
        NODE_GAME_STATE | NODE_OPENING | NODE_EVAL | NODE_TOP_PLAYER | NODE_BOT_PLAYER
        | NODE_BOARD_FEN | NODE_LEGAL_MOVES | NODE_LAST_MOVE | NODE_STATUS_BAR
        | NODE_FEN_READOUT | NODE_SEARCH_STATS | NODE_PROMO_DIALOG => SemanticOutcome::Unsupported,

        id if (NODE_MOVE_ROW_BASE..NODE_MOVE_ROW_BASE + layout::MOVE_ROWS_VISIBLE as u32)
            .contains(&id)
            && ui.tab == InspectorTab::Moves =>
        {
            SemanticOutcome::Unsupported
        }

        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ChessGame, Position};
    use crate::layout::{HEIGHT, WIDTH};
    use alloc::vec::Vec;
    use app_semantic::{ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive semantic label: '{}'",
                    n.label
                );
                labels.push(n.label.as_str());
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_views_and_states() {
        let mut ui = UiState::new_default();

        // 1. Default state (Moves tab, Italian Game)
        let t_default = build_semantic_tree(&ui);
        t_default.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_default);
        assert!(t_default.find(NODE_BOARD_FEN).unwrap().value.contains("r1bqk1nr"));
        assert_eq!(
            t_default.find(NODE_OPENING).unwrap().value,
            "Italian Game - Giuoco Piano"
        );
        assert!(t_default.find(NODE_LEGAL_MOVES).unwrap().value.contains("O-O"));

        // 2. Openings tab
        ui.apply_hit(Hit::Tab(InspectorTab::Openings));
        let t_openings = build_semantic_tree(&ui);
        t_openings.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_openings);
        assert!(t_openings.find(NODE_PRESET_BASE).is_some());
        assert!(t_openings.find(NODE_PRESET_BASE + 4).is_some());

        // 3. PGN / FEN tab
        ui.apply_hit(Hit::Tab(InspectorTab::Pgn));
        let t_pgn = build_semantic_tree(&ui);
        t_pgn.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_pgn);
        assert!(t_pgn.find(NODE_PGN_DOC).unwrap().value.contains("1. e4 e5"));
        assert!(t_pgn.find(NODE_FEN_READOUT).unwrap().value.contains(" w KQkq "));

        // 4. Piece selected (shows legal target squares) + Flipped board
        ui.apply_hit(Hit::Tab(InspectorTab::Moves));
        ui.apply_hit(Hit::BtnFlip);
        let c4 = Square::from_algebraic("c4").unwrap();
        ui.select_square(c4);
        let t_sel = build_semantic_tree(&ui);
        t_sel.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_sel);
        assert_ne!(t_sel.find(NODE_SQUARE_BASE + c4.0 as u32).unwrap().states & ST_SELECTED, 0);

        // 5. Promotion modal open
        let mut promo_game = ChessGame::from_preset(PresetKind::Standard);
        promo_game.position = Position::from_fen("4k3/1P6/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let mut promo_ui = UiState::from_game(promo_game, String::from("Promo test"));
        promo_ui.click_square(Square::from_algebraic("b7").unwrap());
        promo_ui.click_square(Square::from_algebraic("b8").unwrap());
        assert!(promo_ui.pending_promo.is_some());
        let t_promo = build_semantic_tree(&promo_ui);
        t_promo.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_promo);
        assert!(t_promo.find(NODE_PROMO_BASE).is_some());
        assert!(t_promo.find(NODE_PROMO_BASE + 3).is_some());
    }

    #[test]
    fn semantic_actions_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut ui = UiState::new_default();

        // Invoke: Hint button
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_BTN_HINT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(ui.hint.is_some());
        assert!(ui.status_msg.starts_with("Hint:"));

        // Toggle: Hint button clears hint, Flip Board toggles orientation
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_BTN_HINT, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(ui.hint.is_none());
        assert!(!ui.game.flipped);
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_BTN_FLIP, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(ui.game.flipped);

        // Select: Switch to Openings tab and select Morphy's Opera Mate in 2
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_TAB_OPENINGS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.tab, InspectorTab::Openings);
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_PRESET_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.preset, PresetKind::MorphyMate2);
        assert_eq!(ui.tab, InspectorTab::Moves);

        // Focus: Focus Move Input textbox
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_INPUT_MOVE, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.focus, FocusArea::MoveInput);
        let t_focus = build_semantic_tree(&ui);
        assert_ne!(t_focus.find(NODE_INPUT_MOVE).unwrap().states & ST_FOCUSED, 0);

        // SetValue: Partial input stays in textbox and updates status
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_INPUT_MOVE, SemanticAction::SetValue("Qb")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.move_input, "Qb");

        // SetValue: Valid SAN move plays immediately (Morphy's 16. Qb8+!!)
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_INPUT_MOVE, SemanticAction::SetValue("Qb8+")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.move_input, "");
        assert_eq!(ui.game.history.last().unwrap().san, "Qb8+");

        // Square Invoke & Focus on chessboard
        let d7 = Square::from_algebraic("d7").unwrap();
        let b8 = Square::from_algebraic("b8").unwrap();
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_SQUARE_BASE + d7.0 as u32, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.cursor, Some(d7));
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_SQUARE_BASE + d7.0 as u32, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.selected, Some(d7));
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_SQUARE_BASE + b8.0 as u32, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.history.last().unwrap().san, "Nxb8");

        // Invoke: AI Move delivers Rd8# checkmate!
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_BTN_AI_MOVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.outcome(), GameOutcome::Checkmate(Side::White));

        // Unknown node ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut ui, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Unsupported action on button returns Unsupported
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_BTN_NEW, SemanticAction::SetValue("foo")),
            SemanticOutcome::Unsupported
        );
    }

    #[test]
    fn semantic_promotion_modal_completes_promotion() {
        let mut game = ChessGame::from_preset(PresetKind::Standard);
        game.position = Position::from_fen("4k3/1P6/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let mut ui = UiState::from_game(game, String::from("Promo"));
        let b7 = Square::from_algebraic("b7").unwrap();
        let b8 = Square::from_algebraic("b8").unwrap();
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_SQUARE_BASE + b7.0 as u32, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_SQUARE_BASE + b8.0 as u32, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(ui.pending_promo.is_some());
        // Promote to Queen (NODE_PROMO_BASE + 0)
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_PROMO_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(ui.pending_promo.is_none());
        assert_eq!(ui.game.history.last().unwrap().san, "b8=Q+");
    }

    #[test]
    fn semantic_custom_fen_focus_cycle_and_move_scroll() {
        let mut ui = UiState::new_default();
        // Focus cycling roundtrips Board -> MoveInput -> Inspector -> Board
        assert_eq!(ui.focus, FocusArea::Board);
        ui.cycle_focus(false);
        assert_eq!(ui.focus, FocusArea::MoveInput);
        ui.cycle_focus(false);
        assert_eq!(ui.focus, FocusArea::Inspector);
        ui.cycle_focus(false);
        assert_eq!(ui.focus, FocusArea::Board);
        assert!(ui.cursor.is_some());

        // SetValue loads custom FEN and clears input
        assert_eq!(
            handle_semantic_act(
                &mut ui,
                NODE_INPUT_MOVE,
                SemanticAction::SetValue("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.opening_name(), "Custom Position");
        assert!(ui.move_input.is_empty());

        // Play enough moves to exercise scroll buttons on Moves tab
        let mut long_ui = UiState::new_default();
        long_ui.apply_hit(Hit::ModeTwoPlayer);
        for mv_str in [
            "d3", "d6", "c3", "c6", "h3", "h6", "a3", "a6", "b3", "b6", "g3", "g6",
        ] {
            assert_eq!(
                handle_semantic_act(&mut long_ui, NODE_INPUT_MOVE, SemanticAction::SetValue(mv_str)),
                SemanticOutcome::Ok
            );
        }
        assert!(long_ui.max_move_scroll() > 0);
        let before_scroll = long_ui.move_scroll;
        assert_eq!(
            handle_semantic_act(&mut long_ui, NODE_BTN_SCROLL_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(long_ui.move_scroll < before_scroll);
        assert_eq!(
            handle_semantic_act(&mut long_ui, NODE_BTN_SCROLL_DOWN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(long_ui.move_scroll, before_scroll);

        let tree = build_semantic_tree(&long_ui);
        tree.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&tree);
    }
}
