//! Pure host-testable OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT`
//! command dispatcher for ArcadePack 3-in-1 (Tetris, 2048, Gomoku).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

use crate::engine::{
    AiDifficulty, ArcadeState, Dir2048, GameTab, GomokuGame, GomokuOutcome, HitTarget, Layout,
    Stone, GOMOKU_N,
};

// ============================================================================
// Stable Semantic Node IDs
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

// 60..79: Interactive Game Stage Documents (support SetValue, Invoke, Focus)
pub const NODE_TETRIS_BOARD: u32 = 60;
pub const NODE_2048_BOARD: u32 = 61;
pub const NODE_GOMOKU_BOARD: u32 = 62;

// 80..85: Gomoku top empty candidate intersections (ListItem)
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

fn push_button(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    enabled: bool,
    selected: bool,
    focused: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE;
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

fn push_list_item(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    value: &str,
    selected: bool,
    focused: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
    if selected {
        st |= ST_SELECTED;
    }
    if focused {
        st |= ST_FOCUSED;
    }
    tree.push(id, Role::ListItem, st, rect, label, value);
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
    // Show most recent stones first so recent tactics are always visible within 96 bytes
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

/// Builds the complete window-local semantic tree for the current ArcadePack state.
pub fn build_semantic_tree(state: &ArcadeState, window_active: bool) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let is_foc = |id: u32| window_active && state.focused_node == id;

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
    let (act1_label, act1_enabled, act1_selected) = match state.tab {
        GameTab::Tetris => (
            if state.tetris.paused {
                "Resume"
            } else {
                "Pause"
            },
            !state.tetris.game_over,
            state.tetris.paused,
        ),
        GameTab::Game2048 => ("Undo", state.g2048.can_undo(), false),
        GameTab::Gomoku => ("Undo", !state.gomoku.history.is_empty(), false),
    };
    push_button(
        &mut tree,
        NODE_BTN_HEADER_ACT1,
        Layout::HEADER_ACT1,
        act1_label,
        act1_enabled,
        act1_selected,
        is_foc(NODE_BTN_HEADER_ACT1),
    );
    push_button(
        &mut tree,
        NODE_BTN_NEW_GAME,
        Layout::HEADER_NEW,
        "New Game",
        true,
        false,
        is_foc(NODE_BTN_NEW_GAME),
    );

    // 3. Per-Game Controls, Boards, Candidate Cells, and Readouts
    let storage_tag = if state.saved_ok { "LOCAL" } else { "MEM" };

    match state.tab {
        GameTab::Tetris => {
            let g = &state.tetris;
            let live = !g.paused && !g.game_over;

            push_button(
                &mut tree,
                NODE_BTN_T_LEFT,
                Layout::BTN_T_LEFT,
                "Move Left",
                live,
                false,
                is_foc(NODE_BTN_T_LEFT),
            );
            push_button(
                &mut tree,
                NODE_BTN_T_ROTATE,
                Layout::BTN_T_ROT,
                "Rotate",
                live,
                false,
                is_foc(NODE_BTN_T_ROTATE),
            );
            push_button(
                &mut tree,
                NODE_BTN_T_RIGHT,
                Layout::BTN_T_RIGHT,
                "Move Right",
                live,
                false,
                is_foc(NODE_BTN_T_RIGHT),
            );
            push_button(
                &mut tree,
                NODE_BTN_T_SOFT,
                Layout::BTN_T_DOWN,
                "Soft Drop",
                live,
                false,
                is_foc(NODE_BTN_T_SOFT),
            );
            push_button(
                &mut tree,
                NODE_BTN_T_HARD,
                Layout::BTN_T_DROP,
                "Hard Drop",
                live,
                false,
                is_foc(NODE_BTN_T_HARD),
            );
            push_button(
                &mut tree,
                NODE_BTN_T_HOLD,
                Layout::BTN_T_HOLD,
                "Hold Piece",
                live && !g.hold_used,
                false,
                is_foc(NODE_BTN_T_HOLD),
            );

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
            tree.document(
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

            // Hall of Fame (128)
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

            push_button(
                &mut tree,
                NODE_BTN_2048_UP,
                Layout::BTN_2048_UP,
                "Slide Up",
                live,
                false,
                is_foc(NODE_BTN_2048_UP),
            );
            push_button(
                &mut tree,
                NODE_BTN_2048_LEFT,
                Layout::BTN_2048_LEFT,
                "Slide Left",
                live,
                false,
                is_foc(NODE_BTN_2048_LEFT),
            );
            push_button(
                &mut tree,
                NODE_BTN_2048_DOWN,
                Layout::BTN_2048_DOWN,
                "Slide Down",
                live,
                false,
                is_foc(NODE_BTN_2048_DOWN),
            );
            push_button(
                &mut tree,
                NODE_BTN_2048_RIGHT,
                Layout::BTN_2048_RIGHT,
                "Slide Right",
                live,
                false,
                is_foc(NODE_BTN_2048_RIGHT),
            );

            tree.document(
                NODE_2048_BOARD,
                Layout::BOARD_2048,
                "2048 Board",
                &format_2048_board(&g.grid),
                is_foc(NODE_2048_BOARD),
            );

            let best = state.scores.g2048_top[0].max(g.score);
            tree.label_val(NODE_METRIC_1, Layout::METRIC_1, "Score", &format!("{}", g.score));
            tree.label_val(NODE_METRIC_2, Layout::METRIC_2, "Best Score", &format!("{}", best));
            tree.label_val(
                NODE_METRIC_3,
                Layout::METRIC_3,
                "Max Tile",
                &format!("{}", g.max_tile()),
            );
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

            push_button(
                &mut tree,
                NODE_BTN_G_AI,
                Layout::BTN_G_AI,
                "Mode vs AI",
                true,
                g.vs_ai,
                is_foc(NODE_BTN_G_AI),
            );
            push_button(
                &mut tree,
                NODE_BTN_G_2P,
                Layout::BTN_G_2P,
                "Mode 2-Player",
                true,
                !g.vs_ai,
                is_foc(NODE_BTN_G_2P),
            );
            push_button(
                &mut tree,
                NODE_BTN_G_EASY,
                Layout::BTN_G_EASY,
                "AI Easy",
                g.vs_ai,
                g.vs_ai && g.difficulty == AiDifficulty::Easy,
                is_foc(NODE_BTN_G_EASY),
            );
            push_button(
                &mut tree,
                NODE_BTN_G_NORM,
                Layout::BTN_G_NORM,
                "AI Normal",
                g.vs_ai,
                g.vs_ai && g.difficulty == AiDifficulty::Normal,
                is_foc(NODE_BTN_G_NORM),
            );
            push_button(
                &mut tree,
                NODE_BTN_G_HARD,
                Layout::BTN_G_HARD,
                "AI Hard",
                g.vs_ai,
                g.vs_ai && g.difficulty == AiDifficulty::Hard,
                is_foc(NODE_BTN_G_HARD),
            );
            push_button(
                &mut tree,
                NODE_BTN_G_HINT,
                Layout::BTN_G_HINT,
                "Hint",
                ongoing,
                g.hint.is_some(),
                is_foc(NODE_BTN_G_HINT),
            );
            push_button(
                &mut tree,
                NODE_BTN_G_UNDO,
                Layout::BTN_G_UNDO,
                "Undo Move",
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
                    if g.turn == Stone::Black {
                        "BLACK"
                    } else {
                        "WHITE"
                    }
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
            tree.document(
                NODE_GOMOKU_BOARD,
                Layout::BOARD_GOMOKU,
                "Gomoku Board",
                board_val.trim(),
                is_foc(NODE_GOMOKU_BOARD),
            );

            // Top playable empty intersections (80..85)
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
                push_list_item(
                    &mut tree,
                    id,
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
            tree.label_val(
                NODE_METRIC_3,
                Layout::METRIC_3,
                "Stones",
                &format!("B:{} W:{}", b_cnt, w_cnt),
            );
            tree.label_val(
                NODE_METRIC_4,
                Layout::METRIC_4,
                "Win Streak",
                &format!(
                    "{} (Max {})",
                    state.scores.gomoku_streak, state.scores.gomoku_best_streak
                ),
            );

            // Coordinate & Stone Readouts (124..125)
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

            // Hall of Fame (128)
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
// Direct OP_SEMANTIC_ACT Dispatcher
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
                state.status_override = None;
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

/// Dispatches a semantic action and also reports whether the Tetris drop timer should reset.
pub fn handle_semantic_act_with_clock(
    state: &mut ArcadeState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, bool) {
    // 1. Always-present Tabs (10..12)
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
                    (SemanticOutcome::Ok, target_tab == GameTab::Tetris && prev != GameTab::Tetris)
                }
                SemanticAction::Focus => {
                    state.focused_node = node_id;
                    (SemanticOutcome::Ok, false)
                }
                _ => (SemanticOutcome::Unsupported, false),
            };
        }
        NODE_BTN_HEADER_ACT1 => {
            return match state.tab {
                GameTab::Tetris => {
                    if state.tetris.game_over {
                        return (SemanticOutcome::Unsupported, false);
                    }
                    match action {
                        SemanticAction::Invoke | SemanticAction::Toggle => {
                            let _ = state.apply_hit(HitTarget::HeaderAction1);
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, true)
                        }
                        SemanticAction::Focus => {
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, false)
                        }
                        _ => (SemanticOutcome::Unsupported, false),
                    }
                }
                GameTab::Game2048 => {
                    if !state.g2048.can_undo() {
                        return (SemanticOutcome::Unsupported, false);
                    }
                    match action {
                        SemanticAction::Invoke => {
                            let _ = state.apply_hit(HitTarget::HeaderAction1);
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, false)
                        }
                        SemanticAction::Focus => {
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, false)
                        }
                        _ => (SemanticOutcome::Unsupported, false),
                    }
                }
                GameTab::Gomoku => {
                    if state.gomoku.history.is_empty() {
                        return (SemanticOutcome::Unsupported, false);
                    }
                    match action {
                        SemanticAction::Invoke => {
                            let _ = state.apply_hit(HitTarget::HeaderAction1);
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, false)
                        }
                        SemanticAction::Focus => {
                            state.focused_node = NODE_BTN_HEADER_ACT1;
                            (SemanticOutcome::Ok, false)
                        }
                        _ => (SemanticOutcome::Unsupported, false),
                    }
                }
            };
        }
        NODE_BTN_NEW_GAME => {
            return match action {
                SemanticAction::Invoke => {
                    let _ = state.new_game();
                    state.focused_node = NODE_BTN_NEW_GAME;
                    (SemanticOutcome::Ok, state.tab == GameTab::Tetris)
                }
                SemanticAction::Focus => {
                    state.focused_node = NODE_BTN_NEW_GAME;
                    (SemanticOutcome::Ok, false)
                }
                _ => (SemanticOutcome::Unsupported, false),
            };
        }
        NODE_METRIC_1 | NODE_METRIC_2 | NODE_METRIC_3 | NODE_METRIC_4 | NODE_HALL_OF_FAME
        | NODE_STATUS => {
            return (SemanticOutcome::Unsupported, false);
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
                    return (SemanticOutcome::Unsupported, false);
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
                        (SemanticOutcome::Ok, rclk)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, false)
                    }
                    _ => (SemanticOutcome::Unsupported, false),
                }
            }
            NODE_TETRIS_BOARD => match action {
                SemanticAction::Focus => {
                    state.focused_node = NODE_TETRIS_BOARD;
                    (SemanticOutcome::Ok, false)
                }
                SemanticAction::Invoke => {
                    state.focused_node = NODE_TETRIS_BOARD;
                    if state.tetris.game_over {
                        let _ = state.new_game();
                        (SemanticOutcome::Ok, true)
                    } else if state.tetris.paused {
                        let _ = state.apply_hit(HitTarget::HeaderAction1);
                        (SemanticOutcome::Ok, true)
                    } else {
                        let _ = state.apply_hit(HitTarget::TetrisHardDrop);
                        (SemanticOutcome::Ok, true)
                    }
                }
                SemanticAction::SetValue(cmd) => apply_tetris_cmd_str(state, cmd),
                _ => (SemanticOutcome::Unsupported, false),
            },
            NODE_STAGE_INFO_1 | NODE_STAGE_INFO_2 | NODE_STAGE_INFO_3 | NODE_STAGE_INFO_4 => {
                (SemanticOutcome::Unsupported, false)
            }
            _ => (SemanticOutcome::NotFound, false),
        },

        GameTab::Game2048 => match node_id {
            NODE_BTN_2048_UP | NODE_BTN_2048_LEFT | NODE_BTN_2048_DOWN | NODE_BTN_2048_RIGHT => {
                if state.g2048.game_over {
                    return (SemanticOutcome::Unsupported, false);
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
                        (SemanticOutcome::Ok, false)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, false)
                    }
                    _ => (SemanticOutcome::Unsupported, false),
                }
            }
            NODE_2048_BOARD => match action {
                SemanticAction::Focus => {
                    state.focused_node = NODE_2048_BOARD;
                    (SemanticOutcome::Ok, false)
                }
                SemanticAction::Invoke => {
                    state.focused_node = NODE_2048_BOARD;
                    if state.g2048.game_over {
                        let _ = state.new_game();
                    }
                    (SemanticOutcome::Ok, false)
                }
                SemanticAction::SetValue(cmd) => (apply_2048_cmd_str(state, cmd), false),
                _ => (SemanticOutcome::Unsupported, false),
            },
            NODE_STAGE_INFO_1 => (SemanticOutcome::Unsupported, false),
            _ => (SemanticOutcome::NotFound, false),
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
                    (SemanticOutcome::Ok, false)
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
                    (SemanticOutcome::Ok, false)
                }
                SemanticAction::Focus => {
                    state.focused_node = node_id;
                    (SemanticOutcome::Ok, false)
                }
                _ => (SemanticOutcome::Unsupported, false),
            },
            NODE_BTN_G_EASY | NODE_BTN_G_NORM | NODE_BTN_G_HARD => {
                if !state.gomoku.vs_ai {
                    return (SemanticOutcome::Unsupported, false);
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
                        (SemanticOutcome::Ok, false)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = node_id;
                        (SemanticOutcome::Ok, false)
                    }
                    _ => (SemanticOutcome::Unsupported, false),
                }
            }
            NODE_BTN_G_HINT => {
                if state.gomoku.outcome != GomokuOutcome::Ongoing {
                    return (SemanticOutcome::Unsupported, false);
                }
                match action {
                    SemanticAction::Invoke | SemanticAction::Toggle => {
                        if matches!(action, SemanticAction::Toggle) && state.gomoku.hint.is_some() {
                            let _ = state.gomoku.clear_hint();
                        } else {
                            let _ = state.apply_hit(HitTarget::GomokuHint);
                        }
                        state.focused_node = NODE_BTN_G_HINT;
                        (SemanticOutcome::Ok, false)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = NODE_BTN_G_HINT;
                        (SemanticOutcome::Ok, false)
                    }
                    _ => (SemanticOutcome::Unsupported, false),
                }
            }
            NODE_BTN_G_UNDO => {
                if state.gomoku.history.is_empty() {
                    return (SemanticOutcome::Unsupported, false);
                }
                match action {
                    SemanticAction::Invoke => {
                        let _ = state.apply_hit(HitTarget::GomokuUndo);
                        state.focused_node = NODE_BTN_G_UNDO;
                        (SemanticOutcome::Ok, false)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = NODE_BTN_G_UNDO;
                        (SemanticOutcome::Ok, false)
                    }
                    _ => (SemanticOutcome::Unsupported, false),
                }
            }
            NODE_GOMOKU_BOARD => match action {
                SemanticAction::Focus => {
                    state.focused_node = NODE_GOMOKU_BOARD;
                    (SemanticOutcome::Ok, false)
                }
                SemanticAction::Invoke => {
                    state.focused_node = NODE_GOMOKU_BOARD;
                    if state.gomoku.outcome != GomokuOutcome::Ongoing {
                        let _ = state.new_game();
                        (SemanticOutcome::Ok, false)
                    } else {
                        let (r, c) = state.gomoku.cursor;
                        if state.gomoku.board[r][c] == Stone::Empty {
                            let _ = state.apply_hit(HitTarget::GomokuCell(r, c));
                            (SemanticOutcome::Ok, false)
                        } else {
                            state.gomoku.last_event = "Cell Occupied - Pick Empty";
                            (SemanticOutcome::Unsupported, false)
                        }
                    }
                }
                SemanticAction::SetValue(cmd) => (apply_gomoku_cmd_str(state, cmd), false),
                _ => (SemanticOutcome::Unsupported, false),
            },
            id if (NODE_GOMOKU_CELL_BASE
                ..NODE_GOMOKU_CELL_BASE + GOMOKU_SEMANTIC_CELL_LIMIT as u32)
                .contains(&id) =>
            {
                let idx = (id - NODE_GOMOKU_CELL_BASE) as usize;
                let cands = state.gomoku.top_candidates(GOMOKU_SEMANTIC_CELL_LIMIT);
                let Some(&(r, c)) = cands.get(idx) else {
                    return (SemanticOutcome::NotFound, false);
                };
                match action {
                    SemanticAction::Select | SemanticAction::Focus => {
                        state.gomoku.cursor = (r, c);
                        state.focused_node = id;
                        (SemanticOutcome::Ok, false)
                    }
                    SemanticAction::Invoke => {
                        let _ = state.apply_hit(HitTarget::GomokuCell(r, c));
                        state.focused_node = NODE_GOMOKU_BOARD;
                        (SemanticOutcome::Ok, false)
                    }
                    _ => (SemanticOutcome::Unsupported, false),
                }
            }
            NODE_STAGE_INFO_1 | NODE_STAGE_INFO_2 => (SemanticOutcome::Unsupported, false),
            _ => (SemanticOutcome::NotFound, false),
        },
    }
}

/// Standard pure host-testable entry point for `OP_SEMANTIC_ACT`.
#[allow(dead_code)]
pub fn handle_semantic_act(
    state: &mut ArcadeState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_clock(state, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{HighScores, WIN_H, WIN_W};

    #[test]
    fn semantic_tree_valid_across_all_games_and_states() {
        let mut st = ArcadeState::new(42, HighScores::default());

        // 1. Default Tetris starter state
        let t1 = build_semantic_tree(&st, true);
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t1.find(NODE_TETRIS_BOARD).unwrap().value.contains("Act:T"));
        assert!(t1.find(NODE_STATUS).unwrap().value.contains("Starter"));

        // 2. Tetris paused state
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_HEADER_ACT1, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.tetris.paused);
        let t1_paused = build_semantic_tree(&st, true);
        t1_paused.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t1_paused.find(NODE_BTN_HEADER_ACT1).unwrap().label, "Resume");
        assert_eq!(
            t1_paused.find(NODE_BTN_T_ROTATE).unwrap().states & ST_ENABLED,
            0
        );

        // 3. Switch to 2048 & verify complete 4x4 board readout
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_2048, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, GameTab::Game2048);
        let t2 = build_semantic_tree(&st, true);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(
            t2.find(NODE_2048_BOARD).unwrap().value,
            "2,4,8,2 | 4,16,32,4 | 8,64,128,8 | 2,2,4,0"
        );
        // Undo starts disabled on fresh starter
        assert_eq!(t2.find(NODE_BTN_HEADER_ACT1).unwrap().states & ST_ENABLED, 0);

        // 4. Switch to Gomoku (vs AI, Hint, 2-Player)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_GOMOKU, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, GameTab::Gomoku);
        let t3 = build_semantic_tree(&st, true);
        t3.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t3.find(NODE_GOMOKU_CELL_BASE).is_some());
        assert!(t3.find(NODE_STAGE_INFO_2).unwrap().value.contains("H8"));

        // 2-Player mode disables AI difficulty buttons cleanly
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_G_AI, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!st.gomoku.vs_ai);
        let t3_2p = build_semantic_tree(&st, true);
        t3_2p.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t3_2p.find(NODE_BTN_G_HARD).unwrap().states & ST_ENABLED, 0);
    }

    #[test]
    fn semantic_actions_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut st = ArcadeState::new(99, HighScores::default());

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive tab's button -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_2048_UP, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Read-only status node -> Unsupported
        assert_eq!(
            handle_semantic_act(&mut st, NODE_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );

        // Focus on Tetris Rotate button updates focused state
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_T_ROTATE, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        let t_foc = build_semantic_tree(&st, true);
        assert_ne!(
            t_foc.find(NODE_BTN_T_ROTATE).unwrap().states & ST_FOCUSED,
            0
        );

        // SetValue on Tetris board executes sequence (rotate + hard drop)
        let score0 = st.tetris.score;
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_TETRIS_BOARD,
                SemanticAction::SetValue("rotate,drop")
            ),
            SemanticOutcome::Ok
        );
        assert!(st.tetris.score > score0);

        // Switch to 2048 via Invoke and play via SetValue("left")
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_2048, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let s2048_0 = st.g2048.score;
        assert_eq!(
            handle_semantic_act(&mut st, NODE_2048_BOARD, SemanticAction::SetValue("left")),
            SemanticOutcome::Ok
        );
        assert!(st.g2048.score > s2048_0);
        // Undo is now enabled and works via Invoke
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_HEADER_ACT1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.g2048.score, s2048_0);

        // Switch to Gomoku via Select, select candidate cell, then place stone via SetValue("I9")
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_GOMOKU, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_GOMOKU_CELL_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        let before = st.gomoku.history.len();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_GOMOKU_BOARD, SemanticAction::SetValue("I9")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.gomoku.history.len(), before + 2);
        assert_eq!(st.gomoku.board[8][8], Stone::Black);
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

        // Check all 3 tabs in normal starter state
        for tab in [GameTab::Tetris, GameTab::Game2048, GameTab::Gomoku] {
            st.tab = tab;
            let tree = build_semantic_tree(&st, true);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            assert_unique_interactive_labels(&tree);
        }

        // Check Tetris game over state
        st.tab = GameTab::Tetris;
        st.tetris.game_over = true;
        let t_go = build_semantic_tree(&st, true);
        t_go.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_T_HARD, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_NEW_GAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!st.tetris.game_over);

        // Check 2048 game over state
        st.tab = GameTab::Game2048;
        st.g2048.game_over = true;
        let g2_go = build_semantic_tree(&st, true);
        g2_go.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_2048_UP, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_NEW_GAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!st.g2048.game_over);

        // Check Gomoku candidate Invoke & game-over state
        st.tab = GameTab::Gomoku;
        let before = st.gomoku.history.len();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_GOMOKU_CELL_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.gomoku.history.len() > before);

        st.gomoku.outcome = GomokuOutcome::BlackWin;
        let g3_go = build_semantic_tree(&st, true);
        g3_go.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(g3_go.find(NODE_GOMOKU_CELL_BASE).is_none());
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_G_HINT, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
    }
}
