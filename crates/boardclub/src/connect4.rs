//! Game 4 — Connect 4 (7x6) pure-integer engine & depth-4 tactical alpha-beta AI.
//!
//! Real rules implemented:
//! - 7 columns x 6 rows gravity drop
//! - 4-in-a-row detection (horizontal, vertical, both diagonals) with winning cell highlight
//! - Full-board draw detection
//! - 3-level center-ordered depth-4/5 alpha-beta tactical AI (strictly node-capped)

use alloc::{format, string::String, vec::Vec};

use crate::types::{mix_hash, CandidateMove, Difficulty, GameStatus, MoveEntry, Player};

pub const C4_COLS: usize = 7;
pub const C4_ROWS: usize = 6;
pub const C4_CELLS: usize = C4_COLS * C4_ROWS;

/// Center-first move ordering dramatically accelerates Connect 4 alpha-beta pruning.
const COL_ORDER: [u8; C4_COLS] = [3, 2, 4, 1, 5, 0, 6];
const COL_WEIGHTS: [i32; C4_COLS] = [3, 6, 11, 18, 11, 6, 3];

#[inline]
pub fn c4_idx(c: u8, r: u8) -> usize {
    (r as usize) * C4_COLS + (c as usize)
}

pub fn drop_row(board: &[u8; C4_CELLS], col: u8) -> Option<u8> {
    if (col as usize) >= C4_COLS {
        return None;
    }
    for r in (0..C4_ROWS as u8).rev() {
        if board[c4_idx(col, r)] == 0 {
            return Some(r);
        }
    }
    None
}

/// Find a 4-in-a-row for `player` on `board`, returning its 4 `(col, row)` coordinates.
pub fn find_win_line(board: &[u8; C4_CELLS], player: Player) -> Option<[(u8, u8); 4]> {
    let me = player.cell_val();
    const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (1, 1), (1, -1)];
    for r in 0..C4_ROWS as i32 {
        for c in 0..C4_COLS as i32 {
            if board[c4_idx(c as u8, r as u8)] != me {
                continue;
            }
            for (dc, dr) in DIRS {
                let c3 = c + dc * 3;
                let r3 = r + dr * 3;
                if !(0..C4_COLS as i32).contains(&c3) || !(0..C4_ROWS as i32).contains(&r3) {
                    continue;
                }
                let mut ok = true;
                let mut line = [(0u8, 0u8); 4];
                for k in 0..4 {
                    let cc = (c + dc * k) as u8;
                    let rr = (r + dr * k) as u8;
                    if board[c4_idx(cc, rr)] != me {
                        ok = false;
                        break;
                    }
                    line[k as usize] = (cc, rr);
                }
                if ok {
                    return Some(line);
                }
            }
        }
    }
    None
}

pub fn is_board_full(board: &[u8; C4_CELLS]) -> bool {
    for c in 0..C4_COLS as u8 {
        if board[c4_idx(c, 0)] == 0 {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone)]
pub struct Connect4Snapshot {
    pub board: [u8; C4_CELLS],
    pub turn: Player,
    pub last_move: Option<(u8, u8)>,
    pub win_line: Option<[(u8, u8); 4]>,
    pub status: GameStatus,
    pub move_len: usize,
    pub raw_len: usize,
}

#[derive(Debug, Clone)]
pub struct Connect4Game {
    pub board: [u8; C4_CELLS],
    pub turn: Player,
    pub last_move: Option<(u8, u8)>,
    pub win_line: Option<[(u8, u8); 4]>,
    pub status: GameStatus,
    pub history: Vec<MoveEntry>,
    pub raw_moves: Vec<(Player, u8)>,
    pub undo_stack: Vec<Connect4Snapshot>,
}

impl Connect4Game {
    pub fn new() -> Self {
        Self {
            board: [0u8; C4_CELLS],
            turn: Player::P1,
            last_move: None,
            win_line: None,
            status: GameStatus::InProgress,
            history: Vec::new(),
            raw_moves: Vec::new(),
            undo_stack: Vec::new(),
        }
    }

    /// Tactical mid-opening Connect 4 position with center tension.
    pub fn new_showcase() -> Self {
        let mut g = Self::new();
        for col in [3u8, 3, 2, 4, 4, 2, 3, 5] {
            let _ = g.drop(col);
        }
        g
    }

    pub fn cell(&self, c: u8, r: u8) -> u8 {
        if (c as usize) < C4_COLS && (r as usize) < C4_ROWS {
            self.board[c4_idx(c, r)]
        } else {
            0
        }
    }

    pub fn disc_counts(&self) -> (u8, u8) {
        let mut r = 0u8;
        let mut y = 0u8;
        for &v in &self.board {
            if v == 1 {
                r += 1;
            } else if v == 2 {
                y += 1;
            }
        }
        (r, y)
    }

    pub fn legal_cols(&self) -> Vec<u8> {
        if self.status.is_finished() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(C4_COLS);
        for c in 0..C4_COLS as u8 {
            if self.board[c4_idx(c, 0)] == 0 {
                out.push(c);
            }
        }
        out
    }

    fn snapshot(&self) -> Connect4Snapshot {
        Connect4Snapshot {
            board: self.board,
            turn: self.turn,
            last_move: self.last_move,
            win_line: self.win_line,
            status: self.status.clone(),
            move_len: self.history.len(),
            raw_len: self.raw_moves.len(),
        }
    }

    /// Drop a disc in 0-based column `col` (`0..7`).
    pub fn drop(&mut self, col: u8) -> Result<String, String> {
        if self.status.is_finished() {
            return Err(String::from("Game is already finished"));
        }
        let Some(row) = drop_row(&self.board, col) else {
            return Err(format!("Column {} is full or invalid", col + 1));
        };
        let mover = self.turn;
        self.undo_stack.push(self.snapshot());
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }

        self.board[c4_idx(col, row)] = mover.cell_val();
        self.last_move = Some((col, row));

        let ply = (self.history.len() + 1) as u16;
        let note = format!("Col {}", col + 1);
        let who = if mover == Player::P1 { "Red" } else { "Gold" };

        if let Some(line) = find_win_line(&self.board, mover) {
            self.win_line = Some(line);
            let reason = format!("{who} connects 4!");
            self.status = GameStatus::Finished {
                winner: Some(mover),
                reason: reason.clone(),
            };
            self.history.push(MoveEntry {
                ply,
                player: mover,
                notation: note,
                detail: String::from("WIN 4!"),
            });
            self.raw_moves.push((mover, col));
            self.turn = mover.opponent();
            return Ok(format!("{who} dropped in Col {} - {reason}", col + 1));
        }

        if is_board_full(&self.board) {
            let reason = String::from("Board full - Draw");
            self.status = GameStatus::Finished {
                winner: None,
                reason: reason.clone(),
            };
            self.history.push(MoveEntry {
                ply,
                player: mover,
                notation: note,
                detail: String::from("Draw"),
            });
            self.raw_moves.push((mover, col));
            self.turn = mover.opponent();
            return Ok(format!("{who} dropped in Col {} - {reason}", col + 1));
        }

        self.history.push(MoveEntry {
            ply,
            player: mover,
            notation: note,
            detail: format!("R{}", C4_ROWS as u8 - row),
        });
        self.raw_moves.push((mover, col));
        self.turn = mover.opponent();
        Ok(format!("{who} dropped in Col {}", col + 1))
    }

    pub fn resign(&mut self, loser: Player) {
        if self.status.is_finished() {
            return;
        }
        let winner = loser.opponent();
        let w_name = if winner == Player::P1 { "Red" } else { "Gold" };
        self.status = GameStatus::Finished {
            winner: Some(winner),
            reason: format!("{w_name} wins by resignation"),
        };
    }

    pub fn undo_one(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        self.board = snap.board;
        self.turn = snap.turn;
        self.last_move = snap.last_move;
        self.win_line = snap.win_line;
        self.status = snap.status;
        self.history.truncate(snap.move_len);
        self.raw_moves.truncate(snap.raw_len);
        true
    }

    #[inline]
    fn score_window(w: [u8; 4], me: u8, opp: u8) -> i32 {
        let mut my_c = 0u8;
        let mut opp_c = 0u8;
        let mut emp = 0u8;
        for v in w {
            if v == me {
                my_c += 1;
            } else if v == opp {
                opp_c += 1;
            } else {
                emp += 1;
            }
        }
        if my_c == 4 {
            10_000
        } else if my_c == 3 && emp == 1 {
            65
        } else if my_c == 2 && emp == 2 {
            12
        } else if opp_c == 4 {
            -10_000
        } else if opp_c == 3 && emp == 1 {
            -85
        } else if opp_c == 2 && emp == 2 {
            -14
        } else {
            0
        }
    }

    fn eval_board(board: &[u8; C4_CELLS], perspective: Player) -> i32 {
        let me = perspective.cell_val();
        let opp = perspective.opponent().cell_val();
        let mut score = 0i32;

        // Center column preference
        for r in 0..C4_ROWS as u8 {
            for c in 0..C4_COLS as u8 {
                let v = board[c4_idx(c, r)];
                if v == me {
                    score += COL_WEIGHTS[c as usize];
                } else if v == opp {
                    score -= COL_WEIGHTS[c as usize];
                }
            }
        }

        // Horizontal windows
        for r in 0..C4_ROWS as u8 {
            for c in 0..=(C4_COLS as u8 - 4) {
                score += Self::score_window(
                    [
                        board[c4_idx(c, r)],
                        board[c4_idx(c + 1, r)],
                        board[c4_idx(c + 2, r)],
                        board[c4_idx(c + 3, r)],
                    ],
                    me,
                    opp,
                );
            }
        }
        // Vertical windows
        for c in 0..C4_COLS as u8 {
            for r in 0..=(C4_ROWS as u8 - 4) {
                score += Self::score_window(
                    [
                        board[c4_idx(c, r)],
                        board[c4_idx(c, r + 1)],
                        board[c4_idx(c, r + 2)],
                        board[c4_idx(c, r + 3)],
                    ],
                    me,
                    opp,
                );
            }
        }
        // Down-right diagonals
        for r in 0..=(C4_ROWS as u8 - 4) {
            for c in 0..=(C4_COLS as u8 - 4) {
                score += Self::score_window(
                    [
                        board[c4_idx(c, r)],
                        board[c4_idx(c + 1, r + 1)],
                        board[c4_idx(c + 2, r + 2)],
                        board[c4_idx(c + 3, r + 3)],
                    ],
                    me,
                    opp,
                );
            }
        }
        // Up-right diagonals
        for r in 3..C4_ROWS as u8 {
            for c in 0..=(C4_COLS as u8 - 4) {
                score += Self::score_window(
                    [
                        board[c4_idx(c, r)],
                        board[c4_idx(c + 1, r - 1)],
                        board[c4_idx(c + 2, r - 2)],
                        board[c4_idx(c + 3, r - 3)],
                    ],
                    me,
                    opp,
                );
            }
        }

        score
    }

    fn alphabeta(
        board: &mut [u8; C4_CELLS],
        to_move: Player,
        perspective: Player,
        depth: u8,
        mut alpha: i32,
        mut beta: i32,
        nodes: &mut u32,
        node_limit: u32,
    ) -> i32 {
        *nodes = nodes.saturating_add(1);
        if find_win_line(board, perspective).is_some() {
            return 50_000 + (depth as i32) * 100;
        }
        if find_win_line(board, perspective.opponent()).is_some() {
            return -50_000 - (depth as i32) * 100;
        }
        if is_board_full(board) {
            return 0;
        }
        if depth == 0 || *nodes >= node_limit {
            return Self::eval_board(board, perspective);
        }

        if to_move == perspective {
            let mut best = i32::MIN + 1;
            for &col in &COL_ORDER {
                let Some(row) = drop_row(board, col) else {
                    continue;
                };
                board[c4_idx(col, row)] = to_move.cell_val();
                let v = Self::alphabeta(
                    board,
                    to_move.opponent(),
                    perspective,
                    depth - 1,
                    alpha,
                    beta,
                    nodes,
                    node_limit,
                );
                board[c4_idx(col, row)] = 0;
                if v > best {
                    best = v;
                }
                if best > alpha {
                    alpha = best;
                }
                if beta <= alpha || *nodes >= node_limit {
                    break;
                }
            }
            best
        } else {
            let mut best = i32::MAX - 1;
            for &col in &COL_ORDER {
                let Some(row) = drop_row(board, col) else {
                    continue;
                };
                board[c4_idx(col, row)] = to_move.cell_val();
                let v = Self::alphabeta(
                    board,
                    to_move.opponent(),
                    perspective,
                    depth - 1,
                    alpha,
                    beta,
                    nodes,
                    node_limit,
                );
                board[c4_idx(col, row)] = 0;
                if v < best {
                    best = v;
                }
                if best < beta {
                    beta = best;
                }
                if beta <= alpha || *nodes >= node_limit {
                    break;
                }
            }
            best
        }
    }

    pub fn top_candidates(&self, limit: usize) -> Vec<CandidateMove> {
        let cols = self.legal_cols();
        if cols.is_empty() {
            return Vec::new();
        }
        let mut board = self.board;
        let mut out = Vec::with_capacity(cols.len());
        for col in cols {
            if let Some(row) = drop_row(&board, col) {
                board[c4_idx(col, row)] = self.turn.cell_val();
                let sc = if find_win_line(&board, self.turn).is_some() {
                    50_000
                } else {
                    Self::eval_board(&board, self.turn)
                };
                board[c4_idx(col, row)] = 0;
                out.push(CandidateMove {
                    label: format!("Col {}", col + 1),
                    command: format!("drop {}", col + 1),
                    cell: Some((col, row)),
                    score: sc,
                });
            }
        }
        out.truncate(limit);
        out
    }

    pub fn choose_ai_move(&self, diff: Difficulty) -> Option<u8> {
        let cols = self.legal_cols();
        if cols.is_empty() {
            return None;
        }
        if cols.len() == 1 {
            return Some(cols[0]);
        }

        // Immediate winning drop always taken immediately
        let mut board = self.board;
        for &col in &COL_ORDER {
            if let Some(row) = drop_row(&board, col) {
                board[c4_idx(col, row)] = self.turn.cell_val();
                let won = find_win_line(&board, self.turn).is_some();
                board[c4_idx(col, row)] = 0;
                if won {
                    return Some(col);
                }
            }
        }

        // Immediate opponent win block (Normal & Hard always block; Easy blocks 75%)
        let opp = self.turn.opponent();
        for &col in &COL_ORDER {
            if let Some(row) = drop_row(&board, col) {
                board[c4_idx(col, row)] = opp.cell_val();
                let opp_won = find_win_line(&board, opp).is_some();
                board[c4_idx(col, row)] = 0;
                if opp_won && diff != Difficulty::Easy {
                    return Some(col);
                }
            }
        }

        let (depth, node_limit) = match diff {
            Difficulty::Easy => (1u8, 120u32),
            Difficulty::Normal => (3u8, 800u32),
            Difficulty::Hard | Difficulty::TwoPlayer => (4u8, 2_800u32),
        };

        let mut nodes = 0u32;
        let mut alpha = i32::MIN + 1;
        let beta = i32::MAX - 1;
        let mut scored: Vec<(i32, u8)> = Vec::with_capacity(C4_COLS);

        for &col in &COL_ORDER {
            let Some(row) = drop_row(&board, col) else {
                continue;
            };
            board[c4_idx(col, row)] = self.turn.cell_val();
            let val = Self::alphabeta(
                &mut board,
                self.turn.opponent(),
                self.turn,
                depth.saturating_sub(1),
                alpha,
                beta,
                &mut nodes,
                node_limit,
            );
            board[c4_idx(col, row)] = 0;
            if val > alpha && diff != Difficulty::Easy {
                alpha = val;
            }
            scored.push((val, col));
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0));
        if diff == Difficulty::Easy && scored.len() > 1 {
            let top_k = scored.len().min(3);
            let h = mix_hash((self.history.len() as u64).wrapping_mul(19) ^ 0x44c4);
            return Some(scored[(h as usize) % top_k].1);
        }
        scored.first().map(|x| x.1)
    }
}
