//! Pure host-testable OS-Native Semantic Control v3 tree builder, `NID_APP_CTL`
//! command dispatcher, declarative schema generator, and `OP_SEMANTIC_ACT` router
//! for ArcadePack 3-in-1 (Tetris, 2048, Gomoku).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    AiDifficulty, ArcadeState, Dir2048, GameTab, GomokuGame, GomokuOutcome, HighScores, HitTarget,
    Layout, Stone, GOMOKU_N,
};

/// Canonical deterministic seed used for generating the checked-in `semantic.schema.json`.
#[cfg(not(target_os = "none"))]
pub const SCHEMA_DEFAULT_SEED: u64 = 42;

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved)
// ============================================================================

// 10..29: Navigation Tabs
pub const NODE_TAB_TETRIS: u32 = 10;
pub const NODE_TAB_2048: u32 = 11;
pub const NODE_TAB_GOMOKU: u32 = 12;

// 30..59: Header & Per-Game Control Buttons
pub const NODE_BTN_HEADER_ACT1: u32 = 30; // Pause/Resume (Tetris) or Undo (2048/Gomoku)
pub const NODE_BTN_NEW_GAME: u32 = 31;

pub const NODE_BTN_T_LEFT: u32 = 32;
pub const NODE_BTN_T_ROTATE: u32 = 33;
pub const NODE_BTN_T_RIGHT: u32 = 34;
pub const NODE_BTN_T_SOFT: u32 = 35;
pub const NODE_BTN_T_HARD: u32 = 36;
pub const NODE_BTN_T_HOLD: u32 = 37;

pub const NODE_BTN_2048_UP: u32 = 40;
pub const NODE_BTN_2048_LEFT: u32 = 41;
pub const NODE_BTN_2048_DOWN: u32 = 42;
pub const NODE_BTN_2048_RIGHT: u32 = 43;

pub const NODE_BTN_G_AI: u32 = 46;
pub const NODE_BTN_G_2P: u32 = 47;
pub const NODE_BTN_G_EASY: u32 = 48;
pub const NODE_BTN_G_NORM: u32 = 49;
pub const NODE_BTN_G_HARD: u32 = 50;
pub const NODE_BTN_G_HINT: u32 = 51;
pub const NODE_BTN_G_UNDO: u32 = 52;

// 60..79: Interactive Game Stage Canvases (support Command, SetValue, Invoke, Focus, Scroll, Adjust)
pub const NODE_TETRIS_BOARD: u32 = 60;
pub const NODE_2048_BOARD: u32 = 61;
pub const NODE_GOMOKU_BOARD: u32 = 62;

// 80..85: Gomoku top empty candidate intersections (ListItem children of NODE_GOMOKU_BOARD)
pub const NODE_GOMOKU_CELL_BASE: u32 = 80;
pub const GOMOKU_SEMANTIC_CELL_LIMIT: usize = 6;

// 120..139: Live Readouts, Score Metrics, Hall of Fame, and Status Bar
pub const NODE_METRIC_1: u32 = 120;
pub const NODE_METRIC_2: u32 = 121;
pub const NODE_METRIC_3: u32 = 122;
pub const NODE_METRIC_4: u32 = 123;
pub const NODE_STAGE_INFO_1: u32 = 124;
pub const NODE_STAGE_INFO_2: u32 = 125;
pub const NODE_STAGE_INFO_3: u32 = 126;
pub const NODE_STAGE_INFO_4: u32 = 127;
pub const NODE_HALL_OF_FAME: u32 = 128;
pub const NODE_STATUS: u32 = 130;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "game",
        args: "<tetris|2048|gomoku|next|prev>",
        summary: "Switch active arcade game tab",
    },
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Start a fresh game in active tab",
    },
    CommandSpec {
        verb: "pause",
        args: "[on|off|toggle]",
        summary: "Pause or resume Tetris",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last move in 2048 or Gomoku",
    },
    CommandSpec {
        verb: "tetris.left",
        args: "[n]",
        summary: "Move active Tetris piece left",
    },
    CommandSpec {
        verb: "tetris.right",
        args: "[n]",
        summary: "Move active Tetris piece right",
    },
    CommandSpec {
        verb: "tetris.rotate",
        args: "[cw|ccw]",
        summary: "Rotate active Tetris piece CW or CCW",
    },
    CommandSpec {
        verb: "tetris.soft",
        args: "[n]",
        summary: "Soft-drop active Tetris piece",
    },
    CommandSpec {
        verb: "tetris.drop",
        args: "",
        summary: "Hard-drop active Tetris piece",
    },
    CommandSpec {
        verb: "tetris.hold",
        args: "",
        summary: "Hold or swap active Tetris piece",
    },
    CommandSpec {
        verb: "tetris.tick",
        args: "[n]",
        summary: "Advance Tetris gravity tick",
    },
    CommandSpec {
        verb: "tetris.seq",
        args: "<left,right,rotate,ccw,soft,drop,hold>",
        summary: "Run sequence of Tetris inputs",
    },
    CommandSpec {
        verb: "2048.move",
        args: "<up|down|left|right>",
        summary: "Slide 2048 tiles in direction",
    },
    CommandSpec {
        verb: "2048.seq",
        args: "<up,left,down,right,...>",
        summary: "Run sequence of 2048 slides",
    },
    CommandSpec {
        verb: "gomoku.play",
        args: "<COORD|row,col>",
        summary: "Place Gomoku stone at coordinate (e.g. H8)",
    },
    CommandSpec {
        verb: "gomoku.cursor",
        args: "<up|down|left|right|COORD>",
        summary: "Move Gomoku board cursor",
    },
    CommandSpec {
        verb: "gomoku.mode",
        args: "<ai|2p|toggle>",
        summary: "Switch Gomoku vs-AI or 2-Player mode",
    },
    CommandSpec {
        verb: "gomoku.difficulty",
        args: "<easy|normal|hard>",
        summary: "Set Gomoku AI difficulty level",
    },
    CommandSpec {
        verb: "gomoku.hint",
        args: "[clear]",
        summary: "Compute or clear Gomoku hint move",
    },
    CommandSpec {
        verb: "scores.save",
        args: "",
        summary: "Persist Hall of Fame high scores",
    },
    CommandSpec {
        verb: "scores.reset",
        args: "",
        summary: "Reset Hall of Fame scores to defaults",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active game score and state summary",
    },
];

/// Side-effect reported back to the bare-metal FreeModOS event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SemanticActionMeta {
    pub reset_tetris_clock: bool,
    pub save_scores_now: bool,
}

fn push_button_caps(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    caps: u16,
    enabled: bool,
    selected: bool,
    focused: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | caps;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    if focused && enabled {
        st |= ST_FOCUSED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

fn push_board_canvas(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    value: &str,
    focused: bool,
) {
    let mut st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SET_VALUE
        | CAP_INVOKE
        | CAP_SCROLL
        | CAP_ADJUST;
    if focused {
        st |= ST_FOCUSED;
    }
    tree.push(id, Role::Canvas, st, rect, label, value);
}

fn push_list_item_child(
    tree: &mut SemanticTree,
    id: u32,
    parent_id: u32,
    rect: Rect,
    label: &str,
    value: &str,
    selected: bool,
    focused: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE;
    if selected {
        st |= ST_SELECTED;
    }
    if focused {
        st |= ST_FOCUSED;
    }
    tree.push_child(id, parent_id, Role::ListItem, st, rect, label, value);
}

fn format_2048_board(grid: &[[u32; 4]; 4]) -> String {
    format!(
        "{},{},{},{} | {},{},{},{} | {},{},{},{} | {},{},{},{}",
        grid[0][0],
        grid[0][1],
        grid[0][2],
        grid[0][3],
        grid[1][0],
        grid[1][1],
        grid[1][2],
        grid[1][3],
        grid[2][0],
        grid[2][1],
        grid[2][2],
        grid[2][3],
        grid[3][0],
        grid[3][1],
        grid[3][2],
        grid[3][3],
    )
}

fn format_gomoku_stones(g: &GomokuGame) -> String {
    let mut b_str = String::new();
    let mut w_str = String::new();
    for &(r, c, st) in g.history.iter().rev() {
        let coord = GomokuGame::coord_label(r, c);
        match st {
            Stone::Black => {
                if b_str.len() + coord.len() + 1 <= 42 {
                    if !b_str.is_empty() {
                        b_str.push(',');
                    }
                    b_str.push_str(&coord);
                }
            }
            Stone::White => {
                if w_str.len() + coord.len() + 1 <= 42 {
                    if !w_str.is_empty() {
                        w_str.push(',');
                    }
                    w_str.push_str(&coord);
                }
            }
            Stone::Empty => {}
        }
    }
    if b_str.is_empty() && w_str.is_empty() {
        String::from("Board empty (15x15)")
    } else {
        format!("B:{} W:{}", b_str, w_str)
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ArcadePack.
pub fn schema_json(state: &ArcadeState, window_active: bool) -> String {
    let tree = build_semantic_tree(state, window_active);
    format_schema_json("arcadepack", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Builds the complete window-local Semantic Control v3 tree for the current ArcadePack state.
pub fn build_semantic_tree(state: &ArcadeState, window_active: bool) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let is_foc = |id: u32| window_active && state.focused_node == id;

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = match state.tab {
        GameTab::Tetris => format!(
            "tetris | score={} lines={} lv={} {}",
            state.tetris.score,
            state.tetris.lines,
            state.tetris.level,
            if state.tetris.game_over {
                "over"
            } else if state.tetris.paused {
                "paused"
            } else {
                "live"
            }
        ),
        GameTab::Game2048 => format!(
            "2048 | score={} max={} moves={}",
            state.g2048.score,
            state.g2048.max_tile(),
            state.g2048.moves
        ),
        GameTab::Gomoku => {
            let (b, w) = state.gomoku.stone_counts();
            format!(
                "gomoku | {} | B:{} W:{} cur:{}",
                if state.gomoku.vs_ai {
                    state.gomoku.difficulty.label()
                } else {
                    "2P"
                },
                b,
                w,
                GomokuGame::coord_label(state.gomoku.cursor.0, state.gomoku.cursor.1)
            )
        }
    };
    tree.app_control(Layout::APP_CTL_RECT, "ArcadePack Control", &ctl_summary);

    // 1. Navigation Tabs (10..12)
    tree.tab(
        NODE_TAB_TETRIS,
        Layout::TAB_TETRIS,
        "1 Tetris",
        state.tab == GameTab::Tetris,
        is_foc(NODE_TAB_TETRIS),
    );
    tree.tab(
        NODE_TAB_2048,
        Layout::TAB_2048,
        "2 2048",
        state.tab == GameTab::Game2048,
        is_foc(NODE_TAB_2048),
    );
    tree.tab(
        NODE_TAB_GOMOKU,
        Layout::TAB_GOMOKU,
        "3 Gomoku 오목",
        state.tab == GameTab::Gomoku,
        is_foc(NODE_TAB_GOMOKU),
    );

    // 2. Header Action Buttons (30..31)
    let (act1_label, act1_caps, act1_enabled, act1_selected) = match state.tab {
        GameTab::Tetris => (
            if state.tetris.paused { "Resume" } else { "Pause" },
            CAP_INVOKE | CAP_TOGGLE,
            !state.tetris.game_over,
            state.tetris.paused,
        ),
        GameTab::Game2048 => ("Undo", CAP_INVOKE, state.g2048.can_undo(), false),
        GameTab::Gomoku => ("Undo", CAP_INVOKE, !state.gomoku.history.is_empty(), false),
    };
    push_button_caps(
        &mut tree,
        NODE_BTN_HEADER_ACT1,
        Layout::HEADER_ACT1,
        act1_label,
        act1_caps,
        act1_enabled,
        act1_selected,
        is_foc(NODE_BTN_HEADER_ACT1),
    );
    push_button_caps(
        &mut tree,
        NODE_BTN_NEW_GAME,
        Layout::HEADER_NEW,
        "New Game",
        CAP_INVOKE,
        true,
        false,
        is_foc(NODE_BTN_NEW_GAME),
    );

    // 3. Per-Game Controls, Interactive Canvases, Candidate Cells, and Readouts
    let storage_tag = if state.saved_ok { "LOCAL" } else { "MEM" };

    match state.tab {
        GameTab::Tetris => {
            let g = &state.tetris;
            let live = !g.paused && !g.game_over;

            push_button_caps(&mut tree, NODE_BTN_T_LEFT, Layout::BTN_T_LEFT, "Move Left", CAP_INVOKE, live, false, is_foc(NODE_BTN_T_LEFT));
            push_button_caps(&mut tree, NODE_BTN_T_ROTATE, Layout::BTN_T_ROT, "Rotate", CAP_INVOKE, live, false, is_foc(NODE_BTN_T_ROTATE));
            push_button_caps(&mut tree, NODE_BTN_T_RIGHT, Layout::BTN_T_RIGHT, "Move Right", CAP_INVOKE, live, false, is_foc(NODE_BTN_T_RIGHT));
            push_button_caps(&mut tree, NODE_BTN_T_SOFT, Layout::BTN_T_DOWN, "Soft Drop", CAP_INVOKE, live, false, is_foc(NODE_BTN_T_SOFT));
            push_button_caps(&mut tree, NODE_BTN_T_HARD, Layout::BTN_T_DROP, "Hard Drop", CAP_INVOKE, live, false, is_foc(NODE_BTN_T_HARD));
            push_button_caps(&mut tree, NODE_BTN_T_HOLD, Layout::BTN_T_HOLD, "Hold Piece", CAP_INVOKE, live && !g.hold_used, false, is_foc(NODE_BTN_T_HOLD));

            let nxt = g.next_preview();
            let hold_txt = g.hold.map(|p| p.name()).unwrap_or("None");
            let state_tag = if g.game_over {
                "GameOver"
            } else if g.paused {
                "Paused"
            } else {
                "Playing"
            };
            let board_val = format!(
                "Act:{}@{},{}(r{}) Gh:{} Hold:{} Nxt:{},{},{} {}",
                g.active.kind.name(),
                g.active.x,
                g.active.y,
                g.active.rot,
                g.ghost_y(),
                hold_txt,
                nxt[0].name(),
                nxt[1].name(),
                nxt[2].name(),
                state_tag,
            );
            push_board_canvas(
                &mut tree,
                NODE_TETRIS_BOARD,
                Layout::TETRIS_WELL_OUTER,
                "Tetris Board",
                &board_val,
                is_foc(NODE_TETRIS_BOARD),
            );

            // Live Score Metrics (120..123)
            let best = state.scores.tetris_top[0].max(g.score);
            tree.label_val(NODE_METRIC_1, Layout::METRIC_1, "Score", &format!("{}", g.score));
            tree.label_val(NODE_METRIC_2, Layout::METRIC_2, "Best Score", &format!("{}", best));
            tree.label_val(NODE_METRIC_3, Layout::METRIC_3, "Lines", &format!("{}", g.lines));
            tree.label_val(NODE_METRIC_4, Layout::METRIC_4, "Level", &format!("{}", g.level));

            // Stage Info Readouts (124..127)
            let hold_state = if g.hold_used { "locked" } else { "ready" };
            tree.panel(
                NODE_STAGE_INFO_1,
                Layout::TETRIS_HOLD_BOX,
                "Hold Slot",
                &format!("{} ({})", hold_txt, hold_state),
            );
            tree.label_val(
                NODE_STAGE_INFO_2,
                Layout::TETRIS_INFO_BOX,
                "Level Pace",
                &format!(
                    "Lv.{} Drop:{}ms Next:{}/10 Combo:{}",
                    g.level,
                    g.drop_interval_ms(),
                    g.lines % 10,
                    g.combo
                ),
            );
            tree.label_val(
                NODE_STAGE_INFO_3,
                Layout::TETRIS_NEXT_BOX,
                "Next Queue",
                &format!("{}, {}, {}", nxt[0].name(), nxt[1].name(), nxt[2].name()),
            );
            let h = g.column_heights();
            tree.label_val(
                NODE_STAGE_INFO_4,
                Layout::TETRIS_TIP_BOX,
                "Well Columns",
                &format!(
                    "H:{},{},{},{},{},{},{},{},{},{} (10x20)",
                    h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], h[8], h[9]
                ),
            );

            tree.panel(
                NODE_HALL_OF_FAME,
                Layout::CARD_SCORES,
                "Hall of Fame",
                &format!(
                    "#1:{} #2:{} #3:{} BestLines:{} ({})",
                    state.scores.tetris_top[0],
                    state.scores.tetris_top[1],
                    state.scores.tetris_top[2],
                    state.scores.tetris_best_lines,
                    storage_tag
                ),
            );
        }
        GameTab::Game2048 => {
            let g = &state.g2048;
            let live = !g.game_over;

            push_button_caps(&mut tree, NODE_BTN_2048_UP, Layout::BTN_2048_UP, "Slide Up", CAP_INVOKE, live, false, is_foc(NODE_BTN_2048_UP));
            push_button_caps(&mut tree, NODE_BTN_2048_LEFT, Layout::BTN_2048_LEFT, "Slide Left", CAP_INVOKE, live, false, is_foc(NODE_BTN_2048_LEFT));
            push_button_caps(&mut tree, NODE_BTN_2048_DOWN, Layout::BTN_2048_DOWN, "Slide Down", CAP_INVOKE, live, false, is_foc(NODE_BTN_2048_DOWN));
            push_button_caps(&mut tree, NODE_BTN_2048_RIGHT, Layout::BTN_2048_RIGHT, "Slide Right", CAP_INVOKE, live, false, is_foc(NODE_BTN_2048_RIGHT));

            push_board_canvas(
                &mut tree,
                NODE_2048_BOARD,
                Layout::BOARD_2048,
                "2048 Board",
                &format_2048_board(&g.grid),
                is_foc(NODE_2048_BOARD),
            );

            let best = state.scores.g2048_top[0].max(g.score);
            tree.label_val(NODE_METRIC_1, Layout::METRIC_1, "Score", &format!("{}", g.score));
            tree.label_val(NODE_METRIC_2, Layout::METRIC_2, "Best Score", &format!("{}", best));
            tree.label_val(NODE_METRIC_3, Layout::METRIC_3, "Max Tile", &format!("{}", g.max_tile()));
            tree.label_val(NODE_METRIC_4, Layout::METRIC_4, "Moves", &format!("{}", g.moves));

            let goal_val = if g.won {
                format!("2048 REACHED (Max {}) | Undo:{}/16", g.max_tile(), g.undo_depth())
            } else if g.game_over {
                format!("Game Over (Max {}) | Undo:{}/16", g.max_tile(), g.undo_depth())
            } else {
                format!("{} / 2048 | Undo:{}/16", g.max_tile(), g.undo_depth())
            };
            tree.label_val(NODE_STAGE_INFO_1, Layout::GOAL_2048_BAR, "Goal 2048", &goal_val);

            tree.panel(
                NODE_HALL_OF_FAME,
                Layout::CARD_SCORES,
                "Hall of Fame",
                &format!(
                    "#1:{} #2:{} #3:{} BestTile:{} ({})",
                    state.scores.g2048_top[0],
                    state.scores.g2048_top[1],
                    state.scores.g2048_top[2],
                    state.scores.g2048_best_tile,
                    storage_tag
                ),
            );
        }
        GameTab::Gomoku => {
            let g = &state.gomoku;
            let ongoing = g.outcome == GomokuOutcome::Ongoing;

            push_button_caps(
                &mut tree,
                NODE_BTN_G_AI,
                Layout::BTN_G_AI,
                "Mode vs AI",
                CAP_INVOKE | CAP_SELECT | CAP_TOGGLE,
                true,
                g.vs_ai,
                is_foc(NODE_BTN_G_AI),
            );
            push_button_caps(
                &mut tree,
                NODE_BTN_G_2P,
                Layout::BTN_G_2P,
                "Mode 2-Player",
                CAP_INVOKE | CAP_SELECT | CAP_TOGGLE,
                true,
                !g.vs_ai,
                is_foc(NODE_BTN_G_2P),
            );
            push_button_caps(
                &mut tree,
                NODE_BTN_G_EASY,
                Layout::BTN_G_EASY,
                "AI Easy",
                CAP_INVOKE | CAP_SELECT | CAP_ADJUST,
                g.vs_ai,
                g.vs_ai && g.difficulty == AiDifficulty::Easy,
                is_foc(NODE_BTN_G_EASY),
            );
            push_button_caps(
                &mut tree,
                NODE_BTN_G_NORM,
                Layout::BTN_G_NORM,
                "AI Normal",
                CAP_INVOKE | CAP_SELECT | CAP_ADJUST,
                g.vs_ai,
                g.vs_ai && g.difficulty == AiDifficulty::Normal,
                is_foc(NODE_BTN_G_NORM),
            );
            push_button_caps(
                &mut tree,
                NODE_BTN_G_HARD,
                Layout::BTN_G_HARD,
                "AI Hard",
                CAP_INVOKE | CAP_SELECT | CAP_ADJUST,
                g.vs_ai,
                g.vs_ai && g.difficulty == AiDifficulty::Hard,
                is_foc(NODE_BTN_G_HARD),
            );
            push_button_caps(
                &mut tree,
                NODE_BTN_G_HINT,
                Layout::BTN_G_HINT,
                "Hint",
                CAP_INVOKE | CAP_TOGGLE,
                ongoing,
                g.hint.is_some(),
                is_foc(NODE_BTN_G_HINT),
            );
            push_button_caps(
                &mut tree,
                NODE_BTN_G_UNDO,
                Layout::BTN_G_UNDO,
                "Undo Move",
                CAP_INVOKE,
                !g.history.is_empty(),
                false,
                is_foc(NODE_BTN_G_UNDO),
            );

            let (b_cnt, w_cnt) = g.stone_counts();
            let turn_lbl = match g.outcome {
                GomokuOutcome::BlackWin => "BLACK WON",
                GomokuOutcome::WhiteWin => "WHITE WON",
                GomokuOutcome::Draw => "DRAW",
                GomokuOutcome::Ongoing => {
                    if g.turn == Stone::Black { "BLACK" } else { "WHITE" }
                }
            };
            let cur_lbl = GomokuGame::coord_label(g.cursor.0, g.cursor.1);
            let last_lbl = g
                .last_move()
                .map(|(r, c)| GomokuGame::coord_label(r, c))
                .unwrap_or_else(|| String::from("--"));
            let hint_lbl = g
                .hint
                .map(|(r, c)| GomokuGame::coord_label(r, c))
                .unwrap_or_else(|| String::from("--"));

            let board_val = format!(
                "Turn:{} Cur:{} Last:{} Hint:{} Mode:{} {}",
                turn_lbl,
                cur_lbl,
                last_lbl,
                hint_lbl,
                if g.vs_ai { "AI" } else { "2P" },
                if g.vs_ai { g.difficulty.label() } else { "" },
            );
            push_board_canvas(
                &mut tree,
                NODE_GOMOKU_BOARD,
                Layout::BOARD_GOMOKU,
                "Gomoku Board",
                board_val.trim(),
                is_foc(NODE_GOMOKU_BOARD),
            );

            // Top playable empty intersections (80..85, parented under NODE_GOMOKU_BOARD)
            let cands = g.top_candidates(GOMOKU_SEMANTIC_CELL_LIMIT);
            for (idx, (r, c)) in cands.into_iter().enumerate() {
                let id = NODE_GOMOKU_CELL_BASE + idx as u32;
                let (cx, cy) = Layout::gomoku_point(r, c);
                let cell_rect = Rect::from_xywh(cx - 12, cy - 12, 24, 24);
                let coord = GomokuGame::coord_label(r, c);
                let tag = if g.hint == Some((r, c)) {
                    "Hint recommended"
                } else if g.cursor == (r, c) {
                    "Cursor cell"
                } else {
                    "Playable intersection"
                };
                push_list_item_child(
                    &mut tree,
                    id,
                    NODE_GOMOKU_BOARD,
                    cell_rect,
                    &format!("Play {}", coord),
                    tag,
                    g.cursor == (r, c),
                    is_foc(id),
                );
            }

            // Live Score Metrics (120..123)
            tree.label_val(NODE_METRIC_1, Layout::METRIC_1, "Turn State", turn_lbl);
            tree.label_val(
                NODE_METRIC_2,
                Layout::METRIC_2,
                "AI Record",
                &format!("{}-{}", state.scores.gomoku_wins, state.scores.gomoku_losses),
            );
            tree.label_val(NODE_METRIC_3, Layout::METRIC_3, "Stones", &format!("B:{} W:{}", b_cnt, w_cnt));
            tree.label_val(
                NODE_METRIC_4,
                Layout::METRIC_4,
                "Win Streak",
                &format!("{} (Max {})", state.scores.gomoku_streak, state.scores.gomoku_best_streak),
            );

            tree.label_val(
                NODE_STAGE_INFO_1,
                Layout::GOMOKU_STATUS_BAR,
                "Board Cursor",
                &format!("Cur:{} Last:{} Hint:{}", cur_lbl, last_lbl, hint_lbl),
            );
            tree.panel(
                NODE_STAGE_INFO_2,
                Layout::STAGE_CARD,
                "Placed Stones",
                &format_gomoku_stones(g),
            );

            tree.panel(
                NODE_HALL_OF_FAME,
                Layout::CARD_SCORES,
                "Hall of Fame",
                &format!(
                    "AI W:{} L:{} D:{} Streak:{} Best:{} ({})",
                    state.scores.gomoku_wins,
                    state.scores.gomoku_losses,
                    state.scores.gomoku_draws,
                    state.scores.gomoku_streak,
                    state.scores.gomoku_best_streak,
                    storage_tag
                ),
            );
        }
    }

    // 4. Status Bar Readout (130)
    tree.label_val(NODE_STATUS, Layout::STATUS_BAR, "Status", state.status_text());

    tree
}

// ============================================================================
// Game Move Sequence Parsers & Semantic Control v3 Command Execution
// ============================================================================

fn apply_tetris_cmd_str(state: &mut ArcadeState, raw: &str) -> (SemanticOutcome, bool) {
    let mut ran = 0usize;
    let mut reset_clk = false;
    for tok in raw
        .split(|c: char| c == ',' || c == ';' || c.is_ascii_whitespace())
        .filter(|t| !t.is_empty())
        .take(16)
    {
        match tok.to_ascii_lowercase().as_str() {
            "left" | "l" | "a" => {
                let _ = state.apply_hit(HitTarget::TetrisLeft);
                ran += 1;
            }
            "right" | "r" | "d" => {
                let _ = state.apply_hit(HitTarget::TetrisRight);
                ran += 1;
            }
            "rotate" | "rot" | "cw" | "up" | "w" | "x" => {
                let _ = state.apply_hit(HitTarget::TetrisRotate);
                ran += 1;
            }
            "ccw" | "z" => {
                state.clear_status_overrides();
                let _ = state.tetris.rotate(false);
                ran += 1;
            }
            "down" | "soft" | "s" => {
                let _ = state.apply_hit(HitTarget::TetrisSoftDrop);
                reset_clk = true;
                ran += 1;
            }
            "drop" | "hard" | "space" => {
                let _ = state.apply_hit(HitTarget::TetrisHardDrop);
                reset_clk = true;
                ran += 1;
            }
            "hold" | "c" => {
                let _ = state.apply_hit(HitTarget::TetrisHold);
                ran += 1;
            }
            "pause" | "resume" | "p" => {
                let _ = state.apply_hit(HitTarget::HeaderAction1);
                reset_clk = true;
                ran += 1;
            }
            "new" | "reset" => {
                let _ = state.new_game();
                reset_clk = true;
                ran += 1;
            }
            _ => return (SemanticOutcome::Unsupported, reset_clk),
        }
    }
    if ran > 0 {
        state.focused_node = NODE_TETRIS_BOARD;
        (SemanticOutcome::Ok, reset_clk)
    } else {
        (SemanticOutcome::Unsupported, false)
    }
}

fn apply_2048_cmd_str(state: &mut ArcadeState, raw: &str) -> SemanticOutcome {
    let mut ran = 0usize;
    for tok in raw
        .split(|c: char| c == ',' || c == ';' || c.is_ascii_whitespace())
        .filter(|t| !t.is_empty())
        .take(8)
    {
        match tok.to_ascii_lowercase().as_str() {
            "up" | "u" | "w" => {
                let _ = state.apply_hit(HitTarget::Move2048(Dir2048::Up));
                ran += 1;
            }
            "down" | "d" | "s" => {
                let _ = state.apply_hit(HitTarget::Move2048(Dir2048::Down));
                ran += 1;
            }
            "left" | "l" | "a" => {
                let _ = state.apply_hit(HitTarget::Move2048(Dir2048::Left));
                ran += 1;
            }
            "right" | "r" => {
                let _ = state.apply_hit(HitTarget::Move2048(Dir2048::Right));
                ran += 1;
            }
            "undo" | "z" => {
                if !state.g2048.can_undo() {
                    return SemanticOutcome::Unsupported;
                }
                let _ = state.apply_hit(HitTarget::HeaderAction1);
                ran += 1;
            }
            "new" | "reset" => {
                let _ = state.new_game();
                ran += 1;
            }
            _ => return SemanticOutcome::Unsupported,
        }
    }
    if ran > 0 {
        state.focused_node = NODE_2048_BOARD;
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

fn apply_gomoku_cmd_str(state: &mut ArcadeState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    match s.to_ascii_lowercase().as_str() {
        "hint" | "h" => {
            if state.gomoku.outcome != GomokuOutcome::Ongoing {
                return SemanticOutcome::Unsupported;
            }
            let _ = state.apply_hit(HitTarget::GomokuHint);
            state.focused_node = NODE_GOMOKU_BOARD;
            return SemanticOutcome::Ok;
        }
        "undo" | "u" => {
            if state.gomoku.history.is_empty() {
                return SemanticOutcome::Unsupported;
            }
            let _ = state.apply_hit(HitTarget::GomokuUndo);
            state.focused_node = NODE_GOMOKU_BOARD;
            return SemanticOutcome::Ok;
        }
        "new" | "reset" => {
            let _ = state.new_game();
            state.focused_node = NODE_GOMOKU_BOARD;
            return SemanticOutcome::Ok;
        }
        "up" => {
            state.gomoku.move_cursor(-1, 0);
            state.focused_node = NODE_GOMOKU_BOARD;
            return SemanticOutcome::Ok;
        }
        "down" => {
            state.gomoku.move_cursor(1, 0);
            state.focused_node = NODE_GOMOKU_BOARD;
            return SemanticOutcome::Ok;
        }
        "left" => {
            state.gomoku.move_cursor(0, -1);
            state.focused_node = NODE_GOMOKU_BOARD;
            return SemanticOutcome::Ok;
        }
        "right" => {
            state.gomoku.move_cursor(0, 1);
            state.focused_node = NODE_GOMOKU_BOARD;
            return SemanticOutcome::Ok;
        }
        _ => {}
    }

    let Some((r, c)) = GomokuGame::parse_coord(s) else {
        return SemanticOutcome::Unsupported;
    };
    if state.gomoku.outcome != GomokuOutcome::Ongoing || r >= GOMOKU_N || c >= GOMOKU_N {
        return SemanticOutcome::Unsupported;
    }
    if state.gomoku.board[r][c] != Stone::Empty {
        state.gomoku.cursor = (r, c);
        state.gomoku.last_event = "Cell Occupied - Pick Empty";
        return SemanticOutcome::Unsupported;
    }
    let _ = state.apply_hit(HitTarget::GomokuCell(r, c));
    state.focused_node = NODE_GOMOKU_BOARD;
    SemanticOutcome::Ok
}

fn parse_repeat_count(args: &str) -> usize {
    let s = parse_kv_arg(args, "n").unwrap_or(args).trim();
    if s.is_empty() {
        return 1;
    }
    s.parse::<usize>().unwrap_or(0).min(16)
}

fn step_ai_difficulty(cur: AiDifficulty, forward: bool) -> AiDifficulty {
    match (cur, forward) {
        (AiDifficulty::Easy, true) => AiDifficulty::Normal,
        (AiDifficulty::Normal, true) => AiDifficulty::Hard,
        (AiDifficulty::Hard, true) => AiDifficulty::Easy,
        (AiDifficulty::Easy, false) => AiDifficulty::Hard,
        (AiDifficulty::Normal, false) => AiDifficulty::Easy,
        (AiDifficulty::Hard, false) => AiDifficulty::Normal,
    }
}

/// Execute a Semantic Control v3 command string against ArcadePack state.
pub fn execute_command(
    state: &mut ArcadeState,
    raw: &str,
) -> (SemanticOutcome, SemanticActionMeta) {
    let (verb, args) = parse_command_line(raw);
    let mut meta = SemanticActionMeta::default();
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, meta);
    }

    if verb_eq(verb, "game") || verb_eq(verb, "tab") {
        let g = parse_kv_arg(args, "game")
            .or_else(|| parse_kv_arg(args, "tab"))
            .unwrap_or(args)
            .trim();
        let target = if verb_eq(g, "tetris") || g == "1" {
            GameTab::Tetris
        } else if verb_eq(g, "2048") || g == "2" {
            GameTab::Game2048
        } else if verb_eq(g, "gomoku") || g == "3" {
            GameTab::Gomoku
        } else if verb_eq(g, "next") {
            state.tab.next()
        } else if verb_eq(g, "prev") {
            state.tab.prev()
        } else {
            return (SemanticOutcome::Unsupported, meta);
        };
        let prev = state.tab;
        let _ = state.switch_tab(target);
        meta.reset_tetris_clock = target == GameTab::Tetris && prev != GameTab::Tetris;
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "new") {
        let _ = state.new_game();
        meta.reset_tetris_clock = state.tab == GameTab::Tetris;
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "pause") {
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            let _ = state.tetris.toggle_pause();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            state.tetris.paused = true;
            state.tetris.last_event = "Paused";
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") || verb_eq(a, "resume") {
            state.tetris.paused = false;
            state.tetris.last_event = "Resumed";
        } else {
            return (SemanticOutcome::Unsupported, meta);
        }
        state.clear_status_overrides();
        meta.reset_tetris_clock = true;
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "undo") {
        return match state.tab {
            GameTab::Game2048 => {
                if state.g2048.can_undo() {
                    let _ = state.apply_hit(HitTarget::HeaderAction1);
                    (SemanticOutcome::Ok, meta)
                } else {
                    (SemanticOutcome::Unsupported, meta)
                }
            }
            GameTab::Gomoku => {
                if !state.gomoku.history.is_empty() {
                    let _ = state.apply_hit(HitTarget::GomokuUndo);
                    (SemanticOutcome::Ok, meta)
                } else {
                    (SemanticOutcome::Unsupported, meta)
                }
            }
            GameTab::Tetris => (SemanticOutcome::Unsupported, meta),
        };
    }

    if verb_eq(verb, "tetris.left") {
        let n = parse_repeat_count(args);
        if n == 0 {
            return (SemanticOutcome::Unsupported, meta);
        }
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.paused || state.tetris.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        for _ in 0..n {
            let _ = state.apply_hit(HitTarget::TetrisLeft);
        }
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "tetris.right") {
        let n = parse_repeat_count(args);
        if n == 0 {
            return (SemanticOutcome::Unsupported, meta);
        }
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.paused || state.tetris.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        for _ in 0..n {
            let _ = state.apply_hit(HitTarget::TetrisRight);
        }
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "tetris.rotate") {
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.paused || state.tetris.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cw") {
            let _ = state.apply_hit(HitTarget::TetrisRotate);
            return (SemanticOutcome::Ok, meta);
        }
        if verb_eq(a, "ccw") {
            state.clear_status_overrides();
            let _ = state.tetris.rotate(false);
            return (SemanticOutcome::Ok, meta);
        }
        return (SemanticOutcome::Unsupported, meta);
    }

    if verb_eq(verb, "tetris.soft") {
        let n = parse_repeat_count(args);
        if n == 0 {
            return (SemanticOutcome::Unsupported, meta);
        }
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.paused || state.tetris.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        for _ in 0..n {
            let _ = state.apply_hit(HitTarget::TetrisSoftDrop);
        }
        meta.reset_tetris_clock = true;
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "tetris.drop") {
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.paused || state.tetris.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        let _ = state.apply_hit(HitTarget::TetrisHardDrop);
        meta.reset_tetris_clock = true;
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "tetris.hold") {
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.paused || state.tetris.game_over || state.tetris.hold_used {
            return (SemanticOutcome::Unsupported, meta);
        }
        let _ = state.apply_hit(HitTarget::TetrisHold);
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "tetris.tick") {
        let n = parse_repeat_count(args);
        if n == 0 {
            return (SemanticOutcome::Unsupported, meta);
        }
        let _ = state.switch_tab(GameTab::Tetris);
        if state.tetris.paused || state.tetris.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        for _ in 0..n {
            let _ = state.tick_tetris();
        }
        meta.reset_tetris_clock = true;
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "tetris.seq") {
        let _ = state.switch_tab(GameTab::Tetris);
        let (out, rclk) = apply_tetris_cmd_str(state, args);
        meta.reset_tetris_clock = rclk;
        return (out, meta);
    }

    if verb_eq(verb, "2048.move") {
        let _ = state.switch_tab(GameTab::Game2048);
        if state.g2048.game_over {
            return (SemanticOutcome::Unsupported, meta);
        }
        let d = parse_kv_arg(args, "dir").unwrap_or(args).trim();
        let dir = if verb_eq(d, "up") || verb_eq(d, "u") {
            Dir2048::Up
        } else if verb_eq(d, "down") || verb_eq(d, "d") {
            Dir2048::Down
        } else if verb_eq(d, "left") || verb_eq(d, "l") {
            Dir2048::Left
        } else if verb_eq(d, "right") || verb_eq(d, "r") {
            Dir2048::Right
        } else {
            return (SemanticOutcome::Unsupported, meta);
        };
        let _ = state.apply_hit(HitTarget::Move2048(dir));
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "2048.seq") {
        let _ = state.switch_tab(GameTab::Game2048);
        return (apply_2048_cmd_str(state, args), meta);
    }

    if verb_eq(verb, "gomoku.play") {
        let _ = state.switch_tab(GameTab::Gomoku);
        let coord = parse_kv_arg(args, "coord").unwrap_or(args).trim();
        return (apply_gomoku_cmd_str(state, coord), meta);
    }

    if verb_eq(verb, "gomoku.cursor") {
        let _ = state.switch_tab(GameTab::Gomoku);
        let a = args.trim();
        if verb_eq(a, "up") {
            state.gomoku.move_cursor(-1, 0);
            return (SemanticOutcome::Ok, meta);
        }
        if verb_eq(a, "down") {
            state.gomoku.move_cursor(1, 0);
            return (SemanticOutcome::Ok, meta);
        }
        if verb_eq(a, "left") {
            state.gomoku.move_cursor(0, -1);
            return (SemanticOutcome::Ok, meta);
        }
        if verb_eq(a, "right") {
            state.gomoku.move_cursor(0, 1);
            return (SemanticOutcome::Ok, meta);
        }
        if let Some((r, c)) = GomokuGame::parse_coord(a) {
            state.gomoku.cursor = (r, c);
            return (SemanticOutcome::Ok, meta);
        }
        return (SemanticOutcome::Unsupported, meta);
    }

    if verb_eq(verb, "gomoku.mode") {
        let _ = state.switch_tab(GameTab::Gomoku);
        let a = parse_kv_arg(args, "mode").unwrap_or(args).trim();
        if verb_eq(a, "ai") {
            let _ = state.apply_hit(HitTarget::GomokuModeAi);
            return (SemanticOutcome::Ok, meta);
        }
        if verb_eq(a, "2p") || verb_eq(a, "local") {
            let _ = state.apply_hit(HitTarget::GomokuMode2P);
            return (SemanticOutcome::Ok, meta);
        }
        if a.is_empty() || verb_eq(a, "toggle") {
            let hit = if state.gomoku.vs_ai {
                HitTarget::GomokuMode2P
            } else {
                HitTarget::GomokuModeAi
            };
            let _ = state.apply_hit(hit);
            return (SemanticOutcome::Ok, meta);
        }
        return (SemanticOutcome::Unsupported, meta);
    }

    if verb_eq(verb, "gomoku.difficulty") {
        let _ = state.switch_tab(GameTab::Gomoku);
        if !state.gomoku.vs_ai {
            let _ = state.apply_hit(HitTarget::GomokuModeAi);
        }
        let a = parse_kv_arg(args, "level").unwrap_or(args).trim();
        let diff = if verb_eq(a, "easy") {
            AiDifficulty::Easy
        } else if verb_eq(a, "normal") || verb_eq(a, "med") {
            AiDifficulty::Normal
        } else if verb_eq(a, "hard") {
            AiDifficulty::Hard
        } else {
            return (SemanticOutcome::Unsupported, meta);
        };
        let _ = state.apply_hit(HitTarget::GomokuDiff(diff));
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "gomoku.hint") {
        let _ = state.switch_tab(GameTab::Gomoku);
        if verb_eq(args.trim(), "clear") {
            let _ = state.gomoku.clear_hint();
            return (SemanticOutcome::Ok, meta);
        }
        if state.gomoku.outcome != GomokuOutcome::Ongoing {
            return (SemanticOutcome::Unsupported, meta);
        }
        let _ = state.apply_hit(HitTarget::GomokuHint);
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "scores.save") || verb_eq(verb, "save") {
        state.scores_dirty = true;
        meta.save_scores_now = true;
        state.set_status_dyn(String::from("Saving Hall of Fame scores..."));
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "scores.reset") {
        state.scores = HighScores::default();
        state.scores_dirty = true;
        meta.save_scores_now = true;
        state.set_status_dyn(String::from("High scores reset to defaults"));
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "help") {
        state.set_status_dyn(String::from(
            "Cmds: game new pause undo tetris.* 2048.* gomoku.* scores.save scores.reset schema status",
        ));
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state, true);
        state.set_status_dyn(format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()));
        return (SemanticOutcome::Ok, meta);
    }

    if verb_eq(verb, "status") {
        let msg = match state.tab {
            GameTab::Tetris => format!(
                "Tetris | Score:{} Lines:{} Lv:{} Active:{} | Best:{}",
                state.tetris.score,
                state.tetris.lines,
                state.tetris.level,
                state.tetris.active.kind.name(),
                state.scores.tetris_top[0]
            ),
            GameTab::Game2048 => format!(
                "2048 | Score:{} Max:{} Moves:{} | Best:{}",
                state.g2048.score,
                state.g2048.max_tile(),
                state.g2048.moves,
                state.scores.g2048_top[0]
            ),
            GameTab::Gomoku => {
                let (b, w) = state.gomoku.stone_counts();
                format!(
                    "Gomoku | B:{} W:{} Cur:{} | AI {}-{}",
                    b,
                    w,
                    GomokuGame::coord_label(state.gomoku.cursor.0, state.gomoku.cursor.1),
                    state.scores.gomoku_wins,
                    state.scores.gomoku_losses
                )
            }
        };
        state.set_status_dyn(msg);
        return (SemanticOutcome::Ok, meta);
    }

    (SemanticOutcome::Unsupported, meta)
}

fn handle_board_scroll_or_adjust(
    state: &mut ArcadeState,
    raw: &str,
) -> (SemanticOutcome, SemanticActionMeta) {
    let s = raw.trim();
    let mut meta = SemanticActionMeta::default();
    if s.is_empty() {
        return (SemanticOutcome::Unsupported, meta);
    }
    match state.tab {
        GameTab::Tetris => {
            if state.tetris.paused || state.tetris.game_over {
                return (SemanticOutcome::Unsupported, meta);
            }
            if verb_eq(s, "left") || verb_eq(s, "dec") || s.starts_with('-') {
                let _ = state.apply_hit(HitTarget::TetrisLeft);
                (SemanticOutcome::Ok, meta)
            } else if verb_eq(s, "right") || verb_eq(s, "inc") || s.starts_with('+') {
                let _ = state.apply_hit(HitTarget::TetrisRight);
                (SemanticOutcome::Ok, meta)
            } else if verb_eq(s, "down") || verb_eq(s, "page_down") {
                let _ = state.apply_hit(HitTarget::TetrisSoftDrop);
                meta.reset_tetris_clock = true;
                (SemanticOutcome::Ok, meta)
            } else if verb_eq(s, "up") || verb_eq(s, "page_up") {
                let _ = state.apply_hit(HitTarget::TetrisRotate);
                (SemanticOutcome::Ok, meta)
            } else {
                (SemanticOutcome::Unsupported, meta)
            }
        }
        GameTab::Game2048 => {
            if state.g2048.game_over {
                return (SemanticOutcome::Unsupported, meta);
            }
            let dir = if verb_eq(s, "up") || verb_eq(s, "page_up") {
                Dir2048::Up
            } else if verb_eq(s, "down") || verb_eq(s, "page_down") {
                Dir2048::Down
            } else if verb_eq(s, "left") || verb_eq(s, "dec") || s.starts_with('-') {
                Dir2048::Left
            } else if verb_eq(s, "right") || verb_eq(s, "inc") || s.starts_with('+') {
                Dir2048::Right
            } else {
                return (SemanticOutcome::Unsupported, meta);
            };
            let _ = state.apply_hit(HitTarget::Move2048(dir));
            (SemanticOutcome::Ok, meta)
        }
        GameTab::Gomoku => {
            if verb_eq(s, "up") || verb_eq(s, "page_up") {
                state.gomoku.move_cursor(-1, 0);
                (SemanticOutcome::Ok, meta)
            } else if verb_eq(s, "down") || verb_eq(s, "page_down") {
                state.gomoku.move_cursor(1, 0);
                (SemanticOutcome::Ok, meta)
            } else if verb_eq(s, "left") || verb_eq(s, "dec") || s.starts_with('-') {
                state.gomoku.move_cursor(0, -1);
                (SemanticOutcome::Ok, meta)
            } else if verb_eq(s, "right") || verb_eq(s, "inc") || s.starts_with('+') {
                state.gomoku.move_cursor(0, 1);
                (SemanticOutcome::Ok, meta)
            } else {
                (SemanticOutcome::Unsupported, meta)
            }
        }
    }
}

/// Dispatches a semantic action and returns side-effect metadata (`reset_tetris_clock`, `save_scores_now`).
pub fn handle_semantic_act_with_meta(
    state: &mut ArcadeState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticActionMeta) {
    let mut meta = SemanticActionMeta::default();

    // 0. Root App Command Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Scroll(dir) => handle_board_scroll_or_adjust(state, dir),
            SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "inc") || s.starts_with('+') || verb_eq(s, "next") {
                    let next = state.tab.next();
                    let _ = state.switch_tab(next);
                    meta.reset_tetris_clock = next == GameTab::Tetris;
                    (SemanticOutcome::Ok, meta)
                } else if verb_eq(s, "dec") || s.starts_with('-') || verb_eq(s, "prev") {
                    let prev = state.tab.prev();
                    let _ = state.switch_tab(prev);
                    meta.reset_tetris_clock = prev == GameTab::Tetris;
                    (SemanticOutcome::Ok, meta)
                } else {
                    (SemanticOutcome::Unsupported, meta)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, meta),
            SemanticAction::Invoke => execute_command(state, "status"),
            _ => (SemanticOutcome::Unsupported, meta),
        };
    }

    // 1. Always-present Tabs & Header Buttons
    match node_id {
        NODE_TAB_TETRIS | NODE_TAB_2048 | NODE_TAB_GOMOKU => {
            let target_tab = match node_id {
                NODE_TAB_TETRIS => GameTab::Tetris,
                NODE_TAB_2048 => GameTab::Game2048,
                _ => GameTab::Gomoku,
            };
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let prev = state.tab;
                    let _ = state.switch_tab(target_tab);
                    state.focused_node = node_id;
                    meta.reset_tetris_clock =
                        target_tab == GameTab::Tetris && prev != GameTab::Tetris;
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::Focus => {
                    state.focused_node = node_id;
                    (SemanticOutcome::Ok, meta)
                }
                _ => (SemanticOutcome::Unsupported, meta),
            };
        }
        NODE_BTN_HEADER_ACT1 => {
            return match state.tab {
                GameTab::Tetris => {
                    if state.tetris.game_over {
                        return (SemanticOutcome::Unsupported, meta);
                    }
                    match action {
                        SemanticAction::Invoke | SemanticAction::Toggle => {
                            let _ = state.apply_hit(HitTarget::HeaderAction1);
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            meta.reset_tetris_clock = true;
                            (SemanticOutcome::Ok, meta)
                        }
                        SemanticAction::Focus => {
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, meta)
                        }
                        _ => (SemanticOutcome::Unsupported, meta),
                    }
                }
                GameTab::Game2048 => {
                    if !state.g2048.can_undo() {
                        return (SemanticOutcome::Unsupported, meta);
                    }
                    match action {
                        SemanticAction::Invoke => {
                            let _ = state.apply_hit(HitTarget::HeaderAction1);
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, meta)
                        }
                        SemanticAction::Focus => {
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, meta)
                        }
                        _ => (SemanticOutcome::Unsupported, meta),
                    }
                }
                GameTab::Gomoku => {
                    if state.gomoku.history.is_empty() {
                        return (SemanticOutcome::Unsupported, meta);
                    }
                    match action {
                        SemanticAction::Invoke => {
                            let _ = state.apply_hit(HitTarget::HeaderAction1);
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, meta)
                        }
                        SemanticAction::Focus => {
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, meta)
                        }
                        _ => (SemanticOutcome::Unsupported, meta),
                    }
                }
            };
        }
        NODE_BTN_NEW_GAME => {
            return match action {
                SemanticAction::Invoke => {
                    let _ = state.new_game();
                    state.focused_node = NODE_BTN_NEW_GAME;
                    meta.reset_tetris_clock = state.tab == GameTab::Tetris;
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::Focus => {
                    state.focused_node = NODE_BTN_NEW_GAME;
                    (SemanticOutcome::Ok, meta)
                }
                _ => (SemanticOutcome::Unsupported, meta),
            };
        }
        NODE_METRIC_1 | NODE_METRIC_2 | NODE_METRIC_3 | NODE_METRIC_4 | NODE_HALL_OF_FAME
        | NODE_STATUS => {
            return (SemanticOutcome::Unsupported, meta);
        }
        _ => {}
    }

    // 2. Tab-specific interactive and readout nodes
    match state.tab {
        GameTab::Tetris => match node_id {
            NODE_BTN_T_LEFT | NODE_BTN_T_ROTATE | NODE_BTN_T_RIGHT | NODE_BTN_T_SOFT
            | NODE_BTN_T_HARD | NODE_BTN_T_HOLD => {
                let enabled = !state.tetris.paused
                    && !state.tetris.game_over
                    && (node_id != NODE_BTN_T_HOLD || !state.tetris.hold_used);
                if !enabled {
                    return (SemanticOutcome::Unsupported, meta);
                }
                match action {
                    SemanticAction::Invoke => {
                        let (hit, rclk) = match node_id {
                            NODE_BTN_T_LEFT => (HitTarget::TetrisLeft, false),
                            NODE_BTN_T_ROTATE => (HitTarget::TetrisRotate, false),
                            NODE_BTN_T_RIGHT => (HitTarget::TetrisRight, false),
                            NODE_BTN_T_SOFT => (HitTarget::TetrisSoftDrop, true),
                            NODE_BTN_T_HARD => (HitTarget::TetrisHardDrop, true),
                            _ => (HitTarget::TetrisHold, false),
                        };
                        let _ = state.apply_hit(hit);
                        state.focused_node = node_id;
                        meta.reset_tetris_clock = rclk;
                        (SemanticOutcome::Ok, meta)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, meta)
                    }
                    _ => (SemanticOutcome::Unsupported, meta),
                }
            }
            NODE_TETRIS_BOARD => match action {
                SemanticAction::Focus => {
                    state.focused_node = NODE_TETRIS_BOARD;
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::Invoke => {
                    state.focused_node = NODE_TETRIS_BOARD;
                    if state.tetris.game_over {
                        let _ = state.new_game();
                        meta.reset_tetris_clock = true;
                        (SemanticOutcome::Ok, meta)
                    } else if state.tetris.paused {
                        let _ = state.apply_hit(HitTarget::HeaderAction1);
                        meta.reset_tetris_clock = true;
                        (SemanticOutcome::Ok, meta)
                    } else {
                        let _ = state.apply_hit(HitTarget::TetrisHardDrop);
                        meta.reset_tetris_clock = true;
                        (SemanticOutcome::Ok, meta)
                    }
                }
                SemanticAction::SetValue(cmd) | SemanticAction::Command(cmd) => {
                    let (out, rclk) = apply_tetris_cmd_str(state, cmd);
                    meta.reset_tetris_clock = rclk;
                    (out, meta)
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    handle_board_scroll_or_adjust(state, arg)
                }
                _ => (SemanticOutcome::Unsupported, meta),
            },
            NODE_STAGE_INFO_1 | NODE_STAGE_INFO_2 | NODE_STAGE_INFO_3 | NODE_STAGE_INFO_4 => {
                (SemanticOutcome::Unsupported, meta)
            }
            _ => (SemanticOutcome::NotFound, meta),
        },

        GameTab::Game2048 => match node_id {
            NODE_BTN_2048_UP | NODE_BTN_2048_LEFT | NODE_BTN_2048_DOWN | NODE_BTN_2048_RIGHT => {
                if state.g2048.game_over {
                    return (SemanticOutcome::Unsupported, meta);
                }
                match action {
                    SemanticAction::Invoke => {
                        let dir = match node_id {
                            NODE_BTN_2048_UP => Dir2048::Up,
                            NODE_BTN_2048_LEFT => Dir2048::Left,
                            NODE_BTN_2048_DOWN => Dir2048::Down,
                            _ => Dir2048::Right,
                        };
                        let _ = state.apply_hit(HitTarget::Move2048(dir));
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, meta)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, meta)
                    }
                    _ => (SemanticOutcome::Unsupported, meta),
                }
            }
            NODE_2048_BOARD => match action {
                SemanticAction::Focus => {
                    state.focused_node = NODE_2048_BOARD;
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::Invoke => {
                    state.focused_node = NODE_2048_BOARD;
                    if state.g2048.game_over {
                        let _ = state.new_game();
                    }
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::SetValue(cmd) | SemanticAction::Command(cmd) => {
                    (apply_2048_cmd_str(state, cmd), meta)
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    handle_board_scroll_or_adjust(state, arg)
                }
                _ => (SemanticOutcome::Unsupported, meta),
            },
            NODE_STAGE_INFO_1 => (SemanticOutcome::Unsupported, meta),
            _ => (SemanticOutcome::NotFound, meta),
        },

        GameTab::Gomoku => match node_id {
            NODE_BTN_G_AI | NODE_BTN_G_2P => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let hit = if node_id == NODE_BTN_G_AI {
                        HitTarget::GomokuModeAi
                    } else {
                        HitTarget::GomokuMode2P
                    };
                    let _ = state.apply_hit(hit);
                    state.focused_node = node_id;
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::Toggle => {
                    let hit = if state.gomoku.vs_ai {
                        HitTarget::GomokuMode2P
                    } else {
                        HitTarget::GomokuModeAi
                    };
                    let _ = state.apply_hit(hit);
                    state.focused_node = if state.gomoku.vs_ai {
                        NODE_BTN_G_AI
                    } else {
                        NODE_BTN_G_2P
                    };
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::Focus => {
                    state.focused_node = node_id;
                    (SemanticOutcome::Ok, meta)
                }
                _ => (SemanticOutcome::Unsupported, meta),
            },
            NODE_BTN_G_EASY | NODE_BTN_G_NORM | NODE_BTN_G_HARD => {
                if !state.gomoku.vs_ai {
                    return (SemanticOutcome::Unsupported, meta);
                }
                let diff = match node_id {
                    NODE_BTN_G_EASY => AiDifficulty::Easy,
                    NODE_BTN_G_NORM => AiDifficulty::Normal,
                    _ => AiDifficulty::Hard,
                };
                match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        let _ = state.apply_hit(HitTarget::GomokuDiff(diff));
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, meta)
                    }
                    SemanticAction::Adjust(arg) => {
                        let s = arg.trim();
                        let next = if verb_eq(s, "inc") || s.starts_with('+') {
                            step_ai_difficulty(state.gomoku.difficulty, true)
                        } else if verb_eq(s, "dec") || s.starts_with('-') {
                            step_ai_difficulty(state.gomoku.difficulty, false)
                        } else {
                            return (SemanticOutcome::Unsupported, meta);
                        };
                        let _ = state.apply_hit(HitTarget::GomokuDiff(next));
                        (SemanticOutcome::Ok, meta)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, meta)
                    }
                    _ => (SemanticOutcome::Unsupported, meta),
                }
            }
            NODE_BTN_G_HINT => {
                if state.gomoku.outcome != GomokuOutcome::Ongoing {
                    return (SemanticOutcome::Unsupported, meta);
                }
                match action {
                    SemanticAction::Invoke | SemanticAction::Toggle => {
                        if matches!(action, SemanticAction::Toggle) && state.gomoku.hint.is_some() {
                            let _ = state.gomoku.clear_hint();
                        } else {
                            let _ = state.apply_hit(HitTarget::GomokuHint);
                        }
                        state.focused_node = NODE_BTN_G_HINT;
                        (SemanticOutcome::Ok, meta)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = NODE_BTN_G_HINT;
                        (SemanticOutcome::Ok, meta)
                    }
                    _ => (SemanticOutcome::Unsupported, meta),
                }
            }
            NODE_BTN_G_UNDO => {
                if state.gomoku.history.is_empty() {
                    return (SemanticOutcome::Unsupported, meta);
                }
                match action {
                    SemanticAction::Invoke => {
                        let _ = state.apply_hit(HitTarget::GomokuUndo);
                        state.focused_node = NODE_BTN_G_UNDO;
                        (SemanticOutcome::Ok, meta)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = NODE_BTN_G_UNDO;
                        (SemanticOutcome::Ok, meta)
                    }
                    _ => (SemanticOutcome::Unsupported, meta),
                }
            }
            NODE_GOMOKU_BOARD => match action {
                SemanticAction::Focus => {
                    state.focused_node = NODE_GOMOKU_BOARD;
                    (SemanticOutcome::Ok, meta)
                }
                SemanticAction::Invoke => {
                    state.focused_node = NODE_GOMOKU_BOARD;
                    if state.gomoku.outcome != GomokuOutcome::Ongoing {
                        let _ = state.new_game();
                        (SemanticOutcome::Ok, meta)
                    } else {
                        let (r, c) = state.gomoku.cursor;
                        if state.gomoku.board[r][c] == Stone::Empty {
                            let _ = state.apply_hit(HitTarget::GomokuCell(r, c));
                            (SemanticOutcome::Ok, meta)
                        } else {
                            state.gomoku.last_event = "Cell Occupied - Pick Empty";
                            (SemanticOutcome::Unsupported, meta)
                        }
                    }
                }
                SemanticAction::SetValue(cmd) | SemanticAction::Command(cmd) => {
                    (apply_gomoku_cmd_str(state, cmd), meta)
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    handle_board_scroll_or_adjust(state, arg)
                }
                _ => (SemanticOutcome::Unsupported, meta),
            },
            id if (NODE_GOMOKU_CELL_BASE
                ..NODE_GOMOKU_CELL_BASE + GOMOKU_SEMANTIC_CELL_LIMIT as u32)
                .contains(&id) =>
            {
                let idx = (id - NODE_GOMOKU_CELL_BASE) as usize;
                let cands = state.gomoku.top_candidates(GOMOKU_SEMANTIC_CELL_LIMIT);
                let Some(&(r, c)) = cands.get(idx) else {
                    return (SemanticOutcome::NotFound, meta);
                };
                match action {
                    SemanticAction::Select | SemanticAction::Focus => {
                        state.gomoku.cursor = (r, c);
                        state.focused_node = id;
                        (SemanticOutcome::Ok, meta)
                    }
                    SemanticAction::Invoke => {
                        let _ = state.apply_hit(HitTarget::GomokuCell(r, c));
                        state.focused_node = NODE_GOMOKU_BOARD;
                        (SemanticOutcome::Ok, meta)
                    }
                    _ => (SemanticOutcome::Unsupported, meta),
                }
            }
            NODE_STAGE_INFO_1 | NODE_STAGE_INFO_2 => (SemanticOutcome::Unsupported, meta),
            _ => (SemanticOutcome::NotFound, meta),
        },
    }
}

/// Dispatches a semantic action and also reports whether the Tetris drop timer should reset.
#[allow(dead_code)]
pub fn handle_semantic_act_with_clock(
    state: &mut ArcadeState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, bool) {
    let (out, meta) = handle_semantic_act_with_meta(state, node_id, action);
    (out, meta.reset_tetris_clock)
}

/// Standard pure host-testable entry point for `OP_SEMANTIC_ACT`.
#[allow(dead_code)]
pub fn handle_semantic_act(
    state: &mut ArcadeState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_meta(state, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{WIN_H, WIN_W};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        SCHEMA_JSON_MAX,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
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
            fn val(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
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
            fn obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.str()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.val()?;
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
            fn arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.val()?;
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
            fn str(&mut self) -> Result<(), String> {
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
                                    self.i += 5;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("ctrl byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn num(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad num at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = P { b: s.as_bytes(), i: 0 };
        p.val()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_v3_valid_across_all_games_and_states() {
        let mut st = ArcadeState::new(SCHEMA_DEFAULT_SEED, HighScores::default());

        // 1. Default Tetris starter state
        let t1 = build_semantic_tree(&st, true);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t1.find(NID_APP_CTL).unwrap().label, "ArcadePack Control");
        assert_eq!(t1.find(NODE_TETRIS_BOARD).unwrap().role, Role::Canvas);
        assert!(t1.find(NODE_TETRIS_BOARD).unwrap().value.contains("Act:T"));
        assert!(t1.find(NODE_STATUS).unwrap().value.contains("Starter"));

        // 2. Tetris paused state
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_HEADER_ACT1, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.tetris.paused);
        let t1_paused = build_semantic_tree(&st, true);
        t1_paused.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t1_paused.find(NODE_BTN_HEADER_ACT1).unwrap().label, "Resume");
        assert_eq!(t1_paused.find(NODE_BTN_T_ROTATE).unwrap().states & ST_ENABLED, 0);

        // 3. Switch to 2048 & verify complete 4x4 board readout
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_2048, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, GameTab::Game2048);
        let t2 = build_semantic_tree(&st, true);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t2.find(NODE_2048_BOARD).unwrap().role, Role::Canvas);
        assert_eq!(
            t2.find(NODE_2048_BOARD).unwrap().value,
            "2,4,8,2 | 4,16,32,4 | 8,64,128,8 | 2,2,4,0"
        );
        assert_eq!(t2.find(NODE_BTN_HEADER_ACT1).unwrap().states & ST_ENABLED, 0);

        // 4. Switch to Gomoku (vs AI, Hint, 2-Player) + verify candidate parent_id = NODE_GOMOKU_BOARD
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_GOMOKU, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, GameTab::Gomoku);
        let t3 = build_semantic_tree(&st, true);
        t3.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t3.find(NODE_GOMOKU_BOARD).unwrap().role, Role::Canvas);
        assert_eq!(t3.find(NODE_GOMOKU_CELL_BASE).unwrap().parent_id, NODE_GOMOKU_BOARD);
        assert!(t3.find(NODE_STAGE_INFO_2).unwrap().value.contains("H8"));

        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_G_AI, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!st.gomoku.vs_ai);
        let t3_2p = build_semantic_tree(&st, true);
        t3_2p.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t3_2p.find(NODE_BTN_G_HARD).unwrap().states & ST_ENABLED, 0);
    }

    #[test]
    fn semantic_actions_all_eight_variants_and_commands() {
        let mut st = ArcadeState::new(99, HighScores::default());

        // Unknown / Inactive / Read-only
        assert_eq!(handle_semantic_act(&mut st, 999999, SemanticAction::Invoke), SemanticOutcome::NotFound);
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_2048_UP, SemanticAction::Invoke), SemanticOutcome::NotFound);
        assert_eq!(handle_semantic_act(&mut st, NODE_STATUS, SemanticAction::Invoke), SemanticOutcome::Unsupported);

        // Focus
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_T_ROTATE, SemanticAction::Focus), SemanticOutcome::Ok);
        assert_ne!(build_semantic_tree(&st, true).find(NODE_BTN_T_ROTATE).unwrap().states & ST_FOCUSED, 0);

        // Scroll & Adjust on Tetris Canvas + NID_APP_CTL
        let x0 = st.tetris.active.x;
        assert_eq!(handle_semantic_act(&mut st, NODE_TETRIS_BOARD, SemanticAction::Scroll("left")), SemanticOutcome::Ok);
        assert_eq!(st.tetris.active.x, x0 - 1);
        assert_eq!(handle_semantic_act(&mut st, NODE_TETRIS_BOARD, SemanticAction::Adjust("+1")), SemanticOutcome::Ok);
        assert_eq!(st.tetris.active.x, x0);

        // Command & SetValue fallback on NID_APP_CTL for Tetris
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tetris.left 1")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.right 1")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.rotate cw")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.rotate ccw")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.hold")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.soft 1")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.tick 1")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pause on")), SemanticOutcome::Ok);
        assert!(st.tetris.paused);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pause off")), SemanticOutcome::Ok);
        assert!(!st.tetris.paused);
        let score0 = st.tetris.score;
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.drop")), SemanticOutcome::Ok);
        assert!(st.tetris.score > score0);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tetris.seq left,rotate,drop")), SemanticOutcome::Ok);

        // Adjust on NID_APP_CTL cycles game tabs: Tetris -> 2048 -> Gomoku -> Tetris
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Adjust("+1")), SemanticOutcome::Ok);
        assert_eq!(st.tab, GameTab::Game2048);

        // 2048 commands & Scroll on canvas
        let s2048_0 = st.g2048.score;
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("2048.move left")), SemanticOutcome::Ok);
        assert!(st.g2048.score > s2048_0);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("undo")), SemanticOutcome::Ok);
        assert_eq!(st.g2048.score, s2048_0);
        assert_eq!(handle_semantic_act(&mut st, NODE_2048_BOARD, SemanticAction::Scroll("left")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("2048.seq down,right")), SemanticOutcome::Ok);

        // Gomoku commands, difficulty Adjust, Scroll cursor, hint, play, undo
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("game gomoku")), SemanticOutcome::Ok);
        assert_eq!(st.tab, GameTab::Gomoku);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gomoku.difficulty hard")), SemanticOutcome::Ok);
        assert_eq!(st.gomoku.difficulty, AiDifficulty::Hard);
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_G_HARD, SemanticAction::Adjust("+1")), SemanticOutcome::Ok);
        assert_eq!(st.gomoku.difficulty, AiDifficulty::Easy);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gomoku.hint")), SemanticOutcome::Ok);
        assert!(st.gomoku.hint.is_some());
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gomoku.hint clear")), SemanticOutcome::Ok);
        assert!(st.gomoku.hint.is_none());
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gomoku.cursor I9")), SemanticOutcome::Ok);
        assert_eq!(st.gomoku.cursor, (8, 8));
        assert_eq!(handle_semantic_act(&mut st, NODE_GOMOKU_BOARD, SemanticAction::Scroll("up")), SemanticOutcome::Ok);
        assert_eq!(st.gomoku.cursor, (7, 8));
        let before = st.gomoku.history.len();
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gomoku.play I9")), SemanticOutcome::Ok);
        assert_eq!(st.gomoku.history.len(), before + 2);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("undo")), SemanticOutcome::Ok);
        assert_eq!(st.gomoku.history.len(), before);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gomoku.mode 2p")), SemanticOutcome::Ok);
        assert!(!st.gomoku.vs_ai);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("new")), SemanticOutcome::Ok);

        // Scores, help, schema, status
        let (out_save, meta_save) = handle_semantic_act_with_meta(&mut st, NID_APP_CTL, SemanticAction::Command("scores.save"));
        assert_eq!(out_save, SemanticOutcome::Ok);
        assert!(meta_save.save_scores_now);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scores.reset")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")), SemanticOutcome::Ok);
        assert!(st.status_text().contains("Cmds:"));
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")), SemanticOutcome::Ok);
        assert!(st.status_text().contains("Schema v3:"));
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")), SemanticOutcome::Ok);
        assert!(st.status_text().contains("Gomoku"));

        build_semantic_tree(&st, true).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut st = ArcadeState::new(SCHEMA_DEFAULT_SEED, HighScores::default());
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&st, true);
        let mut logger = SemanticLogger::new("arcadepack");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            5,
            Some(SemanticAction::SetValue("game 2048")),
            &mut logger,
            250,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.tab, GameTab::Game2048);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "ArcadePack Control");

        assert_logger_bounded_and_redacted(&mut st.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let st = ArcadeState::new(SCHEMA_DEFAULT_SEED, HighScores::default());
        let json = schema_json(&st, true);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeded 8 KiB: {}", json.len());
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"arcadepack\""));
        for c in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", c.verb);
            assert!(json.contains(&needle), "schema missing verb {}", c.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state, true)"
        );
    }

    #[test]
    fn gomoku_coord_parse_and_format_roundtrip() {
        assert_eq!(GomokuGame::coord_label(0, 0), "A1");
        assert_eq!(GomokuGame::coord_label(7, 7), "H8");
        assert_eq!(GomokuGame::coord_label(8, 8), "I9");
        assert_eq!(GomokuGame::coord_label(14, 14), "O15");

        assert_eq!(GomokuGame::parse_coord("A1"), Some((0, 0)));
        assert_eq!(GomokuGame::parse_coord("h8"), Some((7, 7)));
        assert_eq!(GomokuGame::parse_coord("I9"), Some((8, 8)));
        assert_eq!(GomokuGame::parse_coord("o15"), Some((14, 14)));
        assert_eq!(GomokuGame::parse_coord("8,8"), Some((8, 8)));
        assert_eq!(GomokuGame::parse_coord("Z99"), None);
        assert_eq!(GomokuGame::parse_coord("A0"), None);
    }

    #[test]
    fn all_tabs_have_unique_interactive_labels_and_valid_game_over_states() {
        let mut st = ArcadeState::new(314, HighScores::default());

        let assert_unique_interactive_labels = |tree: &SemanticTree| {
            let mut labels: alloc::vec::Vec<&str> = alloc::vec::Vec::new();
            for n in tree.nodes() {
                if (n.states & ST_INTERACTIVE) != 0 {
                    assert!(
                        !labels.contains(&n.label.as_str()),
                        "duplicate interactive label '{}' on node {}",
                        n.label,
                        n.id
                    );
                    labels.push(n.label.as_str());
                }
            }
        };

        for tab in [GameTab::Tetris, GameTab::Game2048, GameTab::Gomoku] {
            st.tab = tab;
            let tree = build_semantic_tree(&st, true);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            assert_unique_interactive_labels(&tree);
        }

        // Tetris game over state
        st.tab = GameTab::Tetris;
        st.tetris.game_over = true;
        build_semantic_tree(&st, true).assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_T_HARD, SemanticAction::Invoke), SemanticOutcome::Unsupported);
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_NEW_GAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(!st.tetris.game_over);

        // 2048 game over state
        st.tab = GameTab::Game2048;
        st.g2048.game_over = true;
        build_semantic_tree(&st, true).assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_2048_UP, SemanticAction::Invoke), SemanticOutcome::Unsupported);
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_NEW_GAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(!st.g2048.game_over);

        // Gomoku candidate Invoke & game-over state
        st.tab = GameTab::Gomoku;
        let before = st.gomoku.history.len();
        assert_eq!(handle_semantic_act(&mut st, NODE_GOMOKU_CELL_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(st.gomoku.history.len() > before);

        st.gomoku.outcome = GomokuOutcome::BlackWin;
        let g3_go = build_semantic_tree(&st, true);
        g3_go.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(g3_go.find(NODE_GOMOKU_CELL_BASE).is_none());
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_G_HINT, SemanticAction::Invoke), SemanticOutcome::Unsupported);
    }
}
