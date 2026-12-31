//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT`
//! dispatcher for FreeModOS Chess.
//! Compiled on both host (`cargo test`) and bare-metal `target_os = "none"`.

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_INVOKE, CAP_SELECT, CAP_TOGGLE, MAX_NODES, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    board_theme_name, format_eval_cp, GameOutcome, OpponentMode, PieceKind, PresetKind, Side,
    Square,
};
use crate::layout::{self, Hit, InspectorTab, PROMO_CHOICES};
use crate::ui_state::{FocusArea, UiState};

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved)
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
pub const NODE_DEPTH_SLIDER: u32 = 36;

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

// Textbox Input & Inspector Containers (60..79)
pub const NODE_INPUT_MOVE: u32 = 60;
pub const NODE_MOVES_SCROLL: u32 = 75;
pub const NODE_OPENINGS_LIST: u32 = 76;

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

/// Complete declarative Semantic Control v3 command surface for FreeModOS Chess.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "move",
        args: "<SAN|UCI>",
        summary: "Play a chess move in SAN (Nf3, O-O) or UCI (e2e4)",
    },
    CommandSpec {
        verb: "select",
        args: "<square>",
        summary: "Select or click a board square (e.g. e2, c4)",
    },
    CommandSpec {
        verb: "promote",
        args: "<q|r|b|n|cancel>",
        summary: "Choose promotion piece when promotion dialog is open",
    },
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Start a new standard chess game",
    },
    CommandSpec {
        verb: "undo",
        args: "[1|turn]",
        summary: "Undo last turn (or single ply with 1)",
    },
    CommandSpec {
        verb: "hint",
        args: "[on|off|toggle]",
        summary: "Compute or clear minimax AI best-move hint",
    },
    CommandSpec {
        verb: "ai_move",
        args: "",
        summary: "Have the minimax AI play a move immediately",
    },
    CommandSpec {
        verb: "flip",
        args: "[on|off|toggle]",
        summary: "Flip board orientation (White or Black at bottom)",
    },
    CommandSpec {
        verb: "mode",
        args: "<white|black|2p>",
        summary: "Set opponent mode (play White/Black vs AI or 2P)",
    },
    CommandSpec {
        verb: "depth",
        args: "<1..3|+N|-N|inc|dec>",
        summary: "Set or adjust AI search depth (difficulty 1-3)",
    },
    CommandSpec {
        verb: "preset",
        args: "<standard|italian|sicilian|morphy_mate2|endgame|0..4>",
        summary: "Load an opening or tactical puzzle preset",
    },
    CommandSpec {
        verb: "fen",
        args: "[FEN]",
        summary: "Load a custom FEN position or report current FEN",
    },
    CommandSpec {
        verb: "pgn",
        args: "",
        summary: "Open PGN inspector and export PGN",
    },
    CommandSpec {
        verb: "tab",
        args: "<moves|openings|pgn>",
        summary: "Switch right-hand inspector tab",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll move history list",
    },
    CommandSpec {
        verb: "theme",
        args: "<walnut|emerald|slate|next|0..2>",
        summary: "Switch chessboard color theme",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save current game state to appdata",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available Chess commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full game status, eval, and FEN summary",
    },
];

#[cfg(target_os = "none")]
#[inline]
fn now_ms() -> u64 {
    userlib::syscall::clock_ns() / 1_000_000
}

#[cfg(not(target_os = "none"))]
#[inline]
fn now_ms() -> u64 {
    0
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`
/// (used when bridging `dispatch_semantic_act_logged` with `UiState.sem_log`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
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
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for FreeModOS Chess.
pub fn schema_json(ui: &UiState) -> String {
    let tree = build_semantic_tree(ui);
    format_schema_json("chess", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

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

/// Builds a deterministic, bounded (`<= 120` nodes) OS-native Semantic Control v3 tree
/// from `UiState` using the exact window-local coordinates painted by `render.rs`.
pub fn build_semantic_tree(ui: &UiState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let game_over = ui.game.outcome().is_over();
    let legal_cnt = ui.game.legal_moves().len();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} to move | D{} | {} | {}",
        ui.game.opening_name(),
        ui.game.position.side_to_move.name(),
        ui.game.ai_depth,
        format_eval_cp(ui.game.last_eval_cp),
        ui.status_msg
    );
    tree.app_control(layout::APP_CONTROL_RECT, "Chess Control", &ctl_summary);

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
    tree.label_val(
        NODE_GAME_STATE,
        layout::STATUS_HEADLINE_RECT,
        "Game State",
        &outcome_text,
    );
    tree.label_val(
        NODE_OPENING,
        layout::STATUS_OPENING_RECT,
        "Opening",
        ui.game.opening_name(),
    );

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

    let top_side = if ui.game.flipped {
        Side::White
    } else {
        Side::Black
    };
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
    // Interactive Chessboard Canvas (parent for square nodes)
    tree.canvas(
        NODE_BOARD_FEN,
        layout::BOARD_FRAME_RECT,
        "Chessboard FEN",
        &ui.game.position.to_fen(),
        ui.focus == FocusArea::Board,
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

    // 2. Settings Card Controls (Mode buttons + AI Depth Slider & presets)
    let depth_val = format!("Depth {} (1-3)", ui.game.ai_depth);
    tree.slider(
        NODE_DEPTH_SLIDER,
        layout::DEPTH_SLIDER_RECT,
        "AI Depth",
        &depth_val,
        true,
        false,
    );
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
    {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
        if !game_over {
            st |= ST_ENABLED;
        }
        if ui.hint.is_some() {
            st |= ST_SELECTED;
        }
        tree.push(NODE_BTN_HINT, Role::Button, st, layout::BTN_HINT, "Hint", "");
    }
    {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
        if ui.game.flipped {
            st |= ST_SELECTED;
        }
        tree.push(
            NODE_BTN_FLIP,
            Role::Button,
            st,
            layout::BTN_FLIP,
            "Flip Board",
            "",
        );
    }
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
    tree.push(
        NODE_BTN_THEME,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE,
        layout::BTN_THEME,
        &theme_label,
        "",
    );

    // 6. Active Inspector Tab Content
    match ui.tab {
        InspectorTab::Moves => {
            let rows = ui.game.move_rows();
            let max_scroll = rows.len().saturating_sub(layout::MOVE_ROWS_VISIBLE);
            let scroll = ui.move_scroll.min(max_scroll);
            let visible = rows.len().saturating_sub(scroll).min(layout::MOVE_ROWS_VISIBLE);
            let moves_val = if rows.is_empty() {
                String::from("0 moves")
            } else {
                format!(
                    "{} moves (rows {}-{})",
                    rows.len(),
                    scroll + 1,
                    scroll + visible
                )
            };
            tree.scrollarea(
                NODE_MOVES_SCROLL,
                layout::INSPECTOR_BODY,
                "Move History",
                &moves_val,
            );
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
                tree.push_child(
                    NODE_MOVE_ROW_BASE + vis_idx as u32,
                    NODE_MOVES_SCROLL,
                    Role::Label,
                    ST_VISIBLE,
                    rr,
                    &label,
                    &val,
                );
            }
        }
        InspectorTab::Openings => {
            let list_val = format!("{} presets", PresetKind::ALL.len());
            tree.list(
                NODE_OPENINGS_LIST,
                layout::INSPECTOR_BODY,
                "Openings List",
                &list_val,
            );
            for (i, &preset) in PresetKind::ALL.iter().enumerate() {
                let r = layout::preset_row_rect(i);
                let selected = ui.game.preset == preset
                    || (insp_focused && ui.preset_cursor == i);
                tree.list_item_in(
                    NODE_PRESET_BASE + i as u32,
                    NODE_OPENINGS_LIST,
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
            let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
            if i == 0 {
                st |= ST_SELECTED;
            }
            tree.push_child(
                NODE_PROMO_BASE + i as u32,
                NODE_PROMO_DIALOG,
                Role::Button,
                st,
                layout::promo_choice_rect(i),
                name,
                "",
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
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
                if ui.cursor == Some(mv.to) {
                    st |= ST_SELECTED;
                }
                tree.push_child(
                    NODE_SQUARE_BASE + mv.to.0 as u32,
                    NODE_BOARD_FEN,
                    Role::Button,
                    st,
                    layout::square_rect(mv.to, flipped),
                    &label,
                    "",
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
            let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
            if enabled {
                st |= ST_ENABLED;
            }
            if selected {
                st |= ST_SELECTED;
            }
            tree.push_child(
                NODE_SQUARE_BASE + idx as u32,
                NODE_BOARD_FEN,
                Role::Button,
                st,
                layout::square_rect(sq, flipped),
                &label,
                "",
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
            let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
            if !game_over {
                st |= ST_ENABLED;
            }
            tree.push_child(
                NODE_SQUARE_BASE + idx as u32,
                NODE_BOARD_FEN,
                Role::Button,
                st,
                layout::square_rect(sq, flipped),
                &label,
                "",
            );
        }
    }

    tree
}

fn handle_depth_adjust(ui: &mut UiState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let next = if verb_eq(s, "fast") || verb_eq(s, "easy") {
        1
    } else if verb_eq(s, "club") || verb_eq(s, "medium") {
        2
    } else if verb_eq(s, "deep") || verb_eq(s, "hard") {
        3
    } else if let Some(d) = parse_adjust_delta(s, ui.game.ai_depth as i32, 1, 1, 3) {
        d as u8
    } else {
        return SemanticOutcome::Unsupported;
    };
    ui.apply_hit(Hit::Depth(next));
    SemanticOutcome::Ok
}

fn handle_moves_scroll(ui: &mut UiState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = ui.max_move_scroll();
    if verb_eq(s, "up") {
        ui.scroll_up(1);
    } else if verb_eq(s, "down") {
        ui.scroll_down(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        ui.scroll_up(layout::MOVE_ROWS_VISIBLE);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        ui.scroll_down(layout::MOVE_ROWS_VISIBLE);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        ui.move_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        ui.move_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, ui.move_scroll as i32, 1, 0, max_scroll as i32) {
        ui.move_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    ui.status_msg = format!("Move history scroll {}/{}", ui.move_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_openings_scroll(ui: &mut UiState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_idx = PresetKind::ALL.len().saturating_sub(1);
    if verb_eq(s, "up") {
        ui.preset_cursor = ui.preset_cursor.saturating_sub(1);
    } else if verb_eq(s, "down") {
        ui.preset_cursor = (ui.preset_cursor + 1).min(max_idx);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        ui.preset_cursor = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        ui.preset_cursor = max_idx;
    } else if let Some(v) = parse_adjust_delta(s, ui.preset_cursor as i32, 1, 0, max_idx as i32) {
        ui.preset_cursor = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    let p = PresetKind::ALL[ui.preset_cursor];
    ui.focus = FocusArea::Inspector;
    ui.status_msg = format!("Focused preset: {}", p.title());
    SemanticOutcome::Ok
}

fn handle_board_scroll(ui: &mut UiState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        ui.move_cursor(0, 1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        ui.move_cursor(0, -1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        ui.move_cursor(-1, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        ui.move_cursor(1, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "flip") {
        ui.apply_hit(Hit::BtnFlip);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") || verb_eq(s, "top") {
        if let Some(sq) = Square::from_algebraic("e4") {
            ui.focus_square(sq);
        }
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn parse_preset_arg(arg: &str) -> Option<PresetKind> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return PresetKind::ALL.get(idx).copied();
    }
    if let Some(p) = PresetKind::from_id(s) {
        return Some(p);
    }
    if verb_eq(s, "standard") || verb_eq(s, "std") {
        Some(PresetKind::Standard)
    } else if verb_eq(s, "italian") || verb_eq(s, "giuoco") {
        Some(PresetKind::Italian)
    } else if verb_eq(s, "sicilian") {
        Some(PresetKind::Sicilian)
    } else if verb_eq(s, "morphy") || verb_eq(s, "morphy_mate2") || verb_eq(s, "opera") {
        Some(PresetKind::MorphyMate2)
    } else if verb_eq(s, "endgame") || verb_eq(s, "lucena") {
        Some(PresetKind::Endgame)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against Chess `UiState`.
pub fn execute_command(ui: &mut UiState, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "move") || verb_eq(verb, "play") {
        let mv_str = parse_kv_arg(args, "move")
            .or_else(|| parse_kv_arg(args, "san"))
            .or_else(|| parse_kv_arg(args, "uci"))
            .unwrap_or(args)
            .trim();
        if mv_str.is_empty() || ui.game.outcome().is_over() {
            return SemanticOutcome::Unsupported;
        }
        if let Some(mv) = ui.game.position.find_move_from_input(mv_str) {
            ui.move_input.clear();
            if ui.commit_move(mv, "Played") {
                ui.pending_ai_reply = true;
                ui.sem_log.log_cmd(now_ms(), LogActor::Agent, 0, "move", mv_str, &ui.status_msg);
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "select") || verb_eq(verb, "square") {
        let sq_str = parse_kv_arg(args, "sq")
            .or_else(|| parse_kv_arg(args, "square"))
            .unwrap_or(args)
            .trim();
        let Some(sq) = Square::from_algebraic(sq_str) else {
            return SemanticOutcome::Unsupported;
        };
        if ui.pending_promo.is_some() {
            return SemanticOutcome::Unsupported;
        }
        ui.apply_hit(Hit::Square(sq));
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "select", sq_str, &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "promote") {
        if ui.pending_promo.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let a = args.trim();
        if verb_eq(a, "cancel") {
            ui.apply_hit(Hit::PromoteCancel);
            ui.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "promote", "cancel", "cancelled");
            return SemanticOutcome::Ok;
        }
        let kind = if verb_eq(a, "q") || verb_eq(a, "queen") {
            Some(PieceKind::Queen)
        } else if verb_eq(a, "r") || verb_eq(a, "rook") {
            Some(PieceKind::Rook)
        } else if verb_eq(a, "b") || verb_eq(a, "bishop") {
            Some(PieceKind::Bishop)
        } else if verb_eq(a, "n") || verb_eq(a, "knight") {
            Some(PieceKind::Knight)
        } else {
            None
        };
        let Some(k) = kind else {
            return SemanticOutcome::Unsupported;
        };
        ui.apply_hit(Hit::PromoteChoice(k));
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "promote", k.name(), &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") || verb_eq(verb, "new_game") {
        ui.apply_hit(Hit::BtnNew);
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "new", "standard", "new game");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "turn") {
            ui.apply_hit(Hit::BtnUndo);
        } else if a == "1" || verb_eq(a, "ply") || verb_eq(a, "one") {
            let ok = ui.game.undo_one();
            ui.clear_selection();
            ui.hint = None;
            ui.scroll_moves_to_end();
            if ok {
                ui.dirty = true;
                ui.status_msg = String::from("Undid 1 ply");
            } else {
                ui.status_msg = String::from("No moves to undo");
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "undo", "board", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hint") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "on") || a == "1" {
            ui.apply_hit(Hit::BtnHint);
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "clear") {
            ui.hint = None;
            ui.status_msg = String::from("Hint cleared");
        } else if verb_eq(a, "toggle") {
            ui.toggle_hint();
        } else {
            return SemanticOutcome::Unsupported;
        }
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "hint", "ai", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ai_move") || verb_eq(verb, "ai") {
        if ui.game.outcome().is_over() {
            return SemanticOutcome::Unsupported;
        }
        ui.apply_hit(Hit::BtnAiMove);
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "ai_move", "ai", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "flip") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            ui.apply_hit(Hit::BtnFlip);
        } else if verb_eq(a, "on") || verb_eq(a, "black") || a == "1" || verb_eq(a, "true") {
            ui.game.flipped = true;
            ui.dirty = true;
            ui.status_msg = String::from("Board flipped — Black at bottom");
        } else if verb_eq(a, "off") || verb_eq(a, "white") || a == "0" || verb_eq(a, "false") {
            ui.game.flipped = false;
            ui.dirty = true;
            ui.status_msg = String::from("Board flipped — White at bottom");
        } else {
            return SemanticOutcome::Unsupported;
        }
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "flip", "board", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mode") {
        let a = args.trim();
        if verb_eq(a, "white") || verb_eq(a, "ai_black") || verb_eq(a, "w") {
            ui.apply_hit(Hit::ModeAiBlack);
        } else if verb_eq(a, "black") || verb_eq(a, "ai_white") || verb_eq(a, "b") {
            ui.apply_hit(Hit::ModeAiWhite);
        } else if verb_eq(a, "2p") || verb_eq(a, "two_player") || verb_eq(a, "local") {
            ui.apply_hit(Hit::ModeTwoPlayer);
        } else {
            return SemanticOutcome::Unsupported;
        }
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "mode", ui.game.mode.as_str(), &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "depth") || verb_eq(verb, "difficulty") {
        let out = handle_depth_adjust(ui, args);
        if out == SemanticOutcome::Ok {
            let d = format!("D{}", ui.game.ai_depth);
            ui.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "depth", &d, &ui.status_msg);
        }
        return out;
    }

    if verb_eq(verb, "preset") {
        let Some(p) = parse_preset_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        ui.apply_hit(Hit::Preset(p));
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "preset", p.id(), p.title());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fen") || verb_eq(verb, "load_fen") {
        let fen_str = parse_kv_arg(args, "fen").unwrap_or(args).trim();
        if fen_str.is_empty() {
            let cur = ui.game.position.to_fen();
            ui.status_msg = format!("FEN: {cur}");
            ui.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "fen", "get", &cur);
            return SemanticOutcome::Ok;
        }
        if ui.game.load_custom_fen(fen_str) {
            ui.clear_selection();
            ui.hint = None;
            ui.move_input.clear();
            ui.scroll_moves_to_end();
            ui.dirty = true;
            ui.pending_ai_reply = true;
            ui.status_msg = format!(
                "Loaded custom FEN — {} to move",
                ui.game.position.side_to_move.name()
            );
            ui.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "fen", "load", &ui.status_msg);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "pgn") || verb_eq(verb, "export_pgn") {
        ui.apply_hit(Hit::BtnPgn);
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "pgn", "export", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        let tab = if verb_eq(a, "moves") {
            InspectorTab::Moves
        } else if verb_eq(a, "openings") || verb_eq(a, "presets") {
            InspectorTab::Openings
        } else if verb_eq(a, "pgn") || verb_eq(a, "fen") {
            InspectorTab::Pgn
        } else {
            return SemanticOutcome::Unsupported;
        };
        ui.apply_hit(Hit::Tab(tab));
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "tab", a, &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let out = handle_moves_scroll(ui, args);
        if out == SemanticOutcome::Ok {
            ui.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "scroll", "moves", &ui.status_msg);
        }
        return out;
    }

    if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            ui.apply_hit(Hit::BtnTheme);
        } else if verb_eq(a, "walnut") || a == "0" {
            ui.game.board_theme = 0;
            ui.dirty = true;
            ui.status_msg = String::from("Board theme: Walnut");
        } else if verb_eq(a, "emerald") || a == "1" {
            ui.game.board_theme = 1;
            ui.dirty = true;
            ui.status_msg = String::from("Board theme: Emerald");
        } else if verb_eq(a, "slate") || a == "2" {
            ui.game.board_theme = 2;
            ui.dirty = true;
            ui.status_msg = String::from("Board theme: Slate");
        } else {
            return SemanticOutcome::Unsupported;
        }
        let tname = board_theme_name(ui.game.board_theme);
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "theme", tname, &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        ui.apply_hit(Hit::BtnSave);
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "save", "state.txt", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        ui.status_msg = String::from(
            "Cmds: move select promote new undo hint ai_move flip mode depth preset fen pgn tab scroll theme save",
        );
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "help", "chess", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(ui);
        ui.status_msg = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "schema", "chess", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        ui.status_msg = format!(
            "{} | {} to move | D{} | {} | {} plies",
            ui.game.opening_name(),
            ui.game.position.side_to_move.name(),
            ui.game.ai_depth,
            format_eval_cp(ui.game.last_eval_cp),
            ui.game.history.len()
        );
        ui.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "chess", &ui.status_msg);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatches an incoming `OP_SEMANTIC_ACT` (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`) against `UiState`.
pub fn handle_semantic_act(
    ui: &mut UiState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root App Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(ui, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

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
            SemanticAction::Scroll(arg) => handle_openings_scroll(ui, arg),
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        // Chessboard Canvas (Role::Canvas)
        NODE_BOARD_FEN => match action {
            SemanticAction::Command(cmd) => execute_command(ui, cmd),
            SemanticAction::Scroll(arg) => handle_board_scroll(ui, arg),
            SemanticAction::Focus => {
                ui.focus = FocusArea::Board;
                if ui.cursor.is_none() {
                    ui.cursor = ui.selected.or_else(|| Square::from_algebraic("e4"));
                }
                if let Some(sq) = ui.cursor {
                    ui.describe_cursor_square(sq);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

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

        // Mode & AI depth selectors + AI Depth Slider
        NODE_DEPTH_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_depth_adjust(ui, arg)
            }
            SemanticAction::Focus => {
                ui.status_msg = format!("AI Depth focused (Depth {})", ui.game.ai_depth);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
            SemanticAction::Adjust(arg) => handle_depth_adjust(ui, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_DEPTH_2 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::Depth(2));
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_depth_adjust(ui, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_DEPTH_3 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ui.apply_hit(Hit::Depth(3));
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_depth_adjust(ui, arg),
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

        // Moves tab ScrollArea & scroll buttons
        NODE_MOVES_SCROLL => {
            if ui.tab != InspectorTab::Moves {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    handle_moves_scroll(ui, arg)
                }
                SemanticAction::Focus => {
                    ui.focus = FocusArea::Inspector;
                    ui.status_msg = String::from("Focused Move History");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_SCROLL_UP => {
            if ui.tab != InspectorTab::Moves {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    ui.apply_hit(Hit::ScrollUp);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => handle_moves_scroll(ui, arg),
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
                SemanticAction::Scroll(arg) => handle_moves_scroll(ui, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Openings tab list container
        NODE_OPENINGS_LIST => {
            if ui.tab != InspectorTab::Openings {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Scroll(arg) => handle_openings_scroll(ui, arg),
                SemanticAction::Focus => {
                    ui.focus = FocusArea::Inspector;
                    ui.status_msg = String::from("Focused Openings List");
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
                SemanticAction::SetValue(text) => {
                    if text.contains('/') && ui.game.load_custom_fen(text.trim()) {
                        ui.clear_selection();
                        ui.hint = None;
                        ui.scroll_moves_to_end();
                        ui.dirty = true;
                        ui.status_msg = format!(
                            "Loaded custom FEN — {} to move",
                            ui.game.position.side_to_move.name()
                        );
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Scroll(arg) => handle_moves_scroll(ui, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Non-interactive readouts return Unsupported if targeted
        NODE_GAME_STATE | NODE_OPENING | NODE_EVAL | NODE_TOP_PLAYER | NODE_BOT_PLAYER
        | NODE_LEGAL_MOVES | NODE_LAST_MOVE | NODE_STATUS_BAR | NODE_FEN_READOUT
        | NODE_SEARCH_STATS | NODE_PROMO_DIALOG => SemanticOutcome::Unsupported,

        id if (NODE_MOVE_ROW_BASE..NODE_MOVE_ROW_BASE + layout::MOVE_ROWS_VISIBLE as u32)
            .contains(&id)
            && ui.tab == InspectorTab::Moves =>
        {
            match action {
                SemanticAction::Scroll(arg) => handle_moves_scroll(ui, arg),
                _ => SemanticOutcome::Unsupported,
            }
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
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SCHEMA_JSON_MAX,
        ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    };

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

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("control byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_across_all_views_and_states() {
        let mut ui = UiState::new_default();

        // 1. Default state (Moves tab, Italian Game)
        let t_default = build_semantic_tree(&ui);
        t_default.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_default);
        assert_eq!(t_default.find(NID_APP_CTL).unwrap().label, "Chess Control");
        assert_eq!(t_default.find(NODE_BOARD_FEN).unwrap().role, Role::Canvas);
        assert_eq!(t_default.find(NODE_DEPTH_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(t_default.find(NODE_MOVES_SCROLL).unwrap().role, Role::ScrollArea);
        assert!(t_default.find(NODE_BOARD_FEN).unwrap().value.contains("r1bqk1nr"));
        assert_eq!(
            t_default.find(NODE_OPENING).unwrap().value,
            "Italian Game - Giuoco Piano"
        );
        assert!(t_default.find(NODE_LEGAL_MOVES).unwrap().value.contains("O-O"));

        // 2. Openings tab
        ui.apply_hit(Hit::Tab(InspectorTab::Openings));
        let t_openings = build_semantic_tree(&ui);
        t_openings.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_openings);
        assert_eq!(
            t_openings.find(NODE_PRESET_BASE).unwrap().parent_id,
            NODE_OPENINGS_LIST
        );
        assert!(t_openings.find(NODE_PRESET_BASE + 4).is_some());

        // 3. PGN / FEN tab
        ui.apply_hit(Hit::Tab(InspectorTab::Pgn));
        let t_pgn = build_semantic_tree(&ui);
        t_pgn.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_pgn);
        assert!(t_pgn.find(NODE_PGN_DOC).unwrap().value.contains("1. e4 e5"));
        assert!(t_pgn.find(NODE_FEN_READOUT).unwrap().value.contains(" w KQkq "));

        // 4. Piece selected (shows legal target squares) + Flipped board
        ui.apply_hit(Hit::Tab(InspectorTab::Moves));
        ui.apply_hit(Hit::BtnFlip);
        let c4 = Square::from_algebraic("c4").unwrap();
        ui.select_square(c4);
        let t_sel = build_semantic_tree(&ui);
        t_sel.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_sel);
        let c4_node = t_sel.find(NODE_SQUARE_BASE + c4.0 as u32).unwrap();
        assert_ne!(c4_node.states & ST_SELECTED, 0);
        assert_eq!(c4_node.parent_id, NODE_BOARD_FEN);

        // 5. Promotion modal open
        let mut promo_game = ChessGame::from_preset(PresetKind::Standard);
        promo_game.position = Position::from_fen("4k3/1P6/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let mut promo_ui = UiState::from_game(promo_game, String::from("Promo test"));
        promo_ui.click_square(Square::from_algebraic("b7").unwrap());
        promo_ui.click_square(Square::from_algebraic("b8").unwrap());
        assert!(promo_ui.pending_promo.is_some());
        let t_promo = build_semantic_tree(&promo_ui);
        t_promo.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_promo);
        assert_eq!(
            t_promo.find(NODE_PROMO_BASE).unwrap().parent_id,
            NODE_PROMO_DIALOG
        );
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
        // Promote to Queen via command
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("promote q")),
            SemanticOutcome::Ok
        );
        assert!(ui.pending_promo.is_none());
        assert_eq!(ui.game.history.last().unwrap().san, "b8=Q+");
    }

    #[test]
    fn semantic_custom_fen_focus_cycle_and_move_scroll() {
        let mut ui = UiState::new_default();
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

        // Play enough moves to exercise ScrollArea & scroll buttons on Moves tab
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
            handle_semantic_act(&mut long_ui, NODE_MOVES_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(long_ui.move_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut long_ui, NODE_MOVES_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(long_ui.move_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut long_ui, NODE_MOVES_SCROLL, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(long_ui.move_scroll, before_scroll);

        let tree = build_semantic_tree(&long_ui);
        tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&tree);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_adjust_and_scroll() {
        let mut ui = UiState::new_default();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::SetValue("mode 2p")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.mode, OpponentMode::TwoPlayer);

        // Move in SAN and UCI
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("move O-O")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.history.last().unwrap().san, "O-O");
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_BOARD_FEN, SemanticAction::Command("move g8f6")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.history.last().unwrap().san, "Nf6");

        // Undo 1 ply & full turn
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("undo 1")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.history.last().unwrap().san, "O-O");
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );

        // Adjust AI depth slider & depth command
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_DEPTH_SLIDER, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.ai_depth, 3);
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_DEPTH_SLIDER, SemanticAction::Adjust("-2")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.ai_depth, 1);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("depth inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.ai_depth, 2);

        // Board canvas Scroll moves cursor
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_BOARD_FEN, SemanticAction::Scroll("up")),
            SemanticOutcome::Ok
        );
        assert!(ui.cursor.is_some());

        // Hint, flip, theme, tab, preset, fen, pgn, save, new, ai_move, select, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("hint on")),
            SemanticOutcome::Ok
        );
        assert!(ui.hint.is_some());
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("hint off")),
            SemanticOutcome::Ok
        );
        assert!(ui.hint.is_none());
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("flip on")),
            SemanticOutcome::Ok
        );
        assert!(ui.game.flipped);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("theme slate")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.board_theme, 2);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("tab openings")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.tab, InspectorTab::Openings);
        assert_eq!(
            handle_semantic_act(&mut ui, NODE_OPENINGS_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("preset sicilian")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.preset, PresetKind::Sicilian);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("select d4")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("fen")),
            SemanticOutcome::Ok
        );
        assert!(ui.status_msg.starts_with("FEN:"));
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("pgn")),
            SemanticOutcome::Ok
        );
        assert!(ui.pending_export_pgn);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("save")),
            SemanticOutcome::Ok
        );
        assert!(ui.pending_save);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("new")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.preset, PresetKind::Standard);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("ai_move")),
            SemanticOutcome::Ok
        );
        assert_eq!(ui.game.history.len(), 1);
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(ui.status_msg.contains("Cmds:"));
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(ui.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        for bad in ["", "bogus_cmd", "move z9z9", "select z9", "mode invalid", "depth nope", "preset nope", "tab nope", "theme neon", "promote x"] {
            assert_eq!(
                handle_semantic_act(&mut ui, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        let tree = build_semantic_tree(&ui);
        tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut ui = UiState::new_default();
        let tree = build_semantic_tree(&ui);
        let mut log = core::mem::replace(&mut ui.sem_log, SemanticLogger::new("chess"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("mode 2p")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut ui, nid, act),
        );
        let domain = core::mem::replace(&mut ui.sem_log, log);
        merge_semantic_log(&mut ui.sem_log, &domain);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(ui.game.mode, OpponentMode::TwoPlayer);
        assert!(ui.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut ui.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let ui = UiState::new_default();
        let json = schema_json(&ui);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must produce strictly valid JSON");
        assert!(json.contains("\"app_id\":\"chess\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&UiState::new_default())"
        );
    }
}
