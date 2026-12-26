//! Game 2 — Othello / Reversi (8x8) pure-integer engine & positional alpha-beta AI.
//!
//! Real rules implemented:
//! - Full 8-direction legal move generation & disc flipping
//! - Valid-move list for green-baize legal-move dots
//! - Automatic pass when a side has no legal moves
//! - Game termination when neither player has a legal move, winner by disc count
//! - 3-level positional corner/mobility minimax alpha-beta AI (strictly node-capped)

use alloc::{format, string::String, vec::Vec};

use crate::types::{mix_hash, CandidateMove, Difficulty, GameStatus, MoveEntry, Player};

pub const OTH_SIZE: usize = 8;
pub const OTH_CELLS: usize = OTH_SIZE * OTH_SIZE;
pub const OTH_COLS: [u8; OTH_SIZE] = *b"ABCDEFGH";

const DIRS: [(i32, i32); 8] = [
    (-1, -1), (0, -1), (1, -1),
    (-1, 0),           (1, 0),
    (-1, 1),  (0, 1),  (1, 1),
];

/// Classic Othello positional table (corners +120, X-squares -45, C-squares -22).
const POS_WEIGHTS: [i32; OTH_CELLS] = [
    120, -22,  20,   6,   6,  20, -22, 120,
    -22, -45,  -4,  -4,  -4,  -4, -45, -22,
     20,  -4,  15,   3,   3,  15,  -4,  20,
      6,  -4,   3,   2,   2,   3,  -4,   6,
      6,  -4,   3,   2,   2,   3,  -4,   6,
     20,  -4,  15,   3,   3,  15,  -4,  20,
    -22, -45,  -4,  -4,  -4,  -4, -45, -22,
    120, -22,  20,   6,   6,  20, -22, 120,
];

#[inline]
pub fn oth_idx(c: u8, r: u8) -> usize {
    (r as usize) * OTH_SIZE + (c as usize)
}

pub fn format_oth_coord(c: u8, r: u8) -> String {
    let ch = OTH_COLS.get(c as usize).copied().unwrap_or(b'?') as char;
    format!("{ch}{}", r + 1)
}

pub fn parse_oth_coord(s: &str) -> Option<(u8, u8)> {
    let t = s.trim().to_ascii_uppercase();
    let b = t.as_bytes();
    if b.len() != 2 {
        return None;
    }
    let col = OTH_COLS.iter().position(|&x| x == b[0])? as u8;
    let rank = b[1].checked_sub(b'1')?;
    if rank < OTH_SIZE as u8 {
        Some((col, rank))
    } else {
        None
    }
}

/// Returns list of flipped cell indices if placing `player` at `(c, r)` is legal.
pub fn flips_for_move(board: &[u8; OTH_CELLS], player: Player, c: u8, r: u8) -> ([u8; 32], usize) {
    let mut flipped = [0u8; 32];
    let mut total = 0usize;
    if (c as usize) >= OTH_SIZE || (r as usize) >= OTH_SIZE {
        return (flipped, 0);
    }
    if board[oth_idx(c, r)] != 0 {
        return (flipped, 0);
    }
    let me = player.cell_val();
    let opp = player.opponent().cell_val();

    for (dc, dr) in DIRS {
        let mut nc = c as i32 + dc;
        let mut nr = r as i32 + dr;
        let mut line = [0u8; 8];
        let mut l_cnt = 0usize;

        while (0..OTH_SIZE as i32).contains(&nc) && (0..OTH_SIZE as i32).contains(&nr) {
            let idx = (nr as usize) * OTH_SIZE + (nc as usize);
            let v = board[idx];
            if v == opp {
                line[l_cnt] = idx as u8;
                l_cnt += 1;
            } else if v == me {
                if l_cnt > 0 {
                    for &cell in &line[..l_cnt] {
                        if total < flipped.len() {
                            flipped[total] = cell;
                            total += 1;
                        }
                    }
                }
                break;
            } else {
                break;
            }
            nc += dc;
            nr += dr;
        }
    }
    (flipped, total)
}

pub fn legal_moves_on(board: &[u8; OTH_CELLS], player: Player) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    for r in 0..OTH_SIZE as u8 {
        for c in 0..OTH_SIZE as u8 {
            if board[oth_idx(c, r)] == 0 && flips_for_move(board, player, c, r).1 > 0 {
                out.push((c, r));
            }
        }
    }
    out
}

pub fn apply_on_board(board: &[u8; OTH_CELLS], player: Player, c: u8, r: u8) -> Option<([u8; OTH_CELLS], usize)> {
    let (flips, cnt) = flips_for_move(board, player, c, r);
    if cnt == 0 {
        return None;
    }
    let mut next = *board;
    let me = player.cell_val();
    next[oth_idx(c, r)] = me;
    for &idx in &flips[..cnt] {
        next[idx as usize] = me;
    }
    Some((next, cnt))
}

#[derive(Debug, Clone)]
pub struct OthelloSnapshot {
    pub board: [u8; OTH_CELLS],
    pub turn: Player,
    pub last_move: Option<(u8, u8)>,
    pub last_flipped: Vec<(u8, u8)>,
    pub status: GameStatus,
    pub move_len: usize,
    pub raw_len: usize,
}

#[derive(Debug, Clone)]
pub struct OthelloGame {
    pub board: [u8; OTH_CELLS],
    pub turn: Player,
    pub last_move: Option<(u8, u8)>,
    pub last_flipped: Vec<(u8, u8)>,
    pub status: GameStatus,
    pub history: Vec<MoveEntry>,
    pub raw_moves: Vec<(Player, Option<(u8, u8)>)>,
    pub undo_stack: Vec<OthelloSnapshot>,
}

impl OthelloGame {
    pub fn new() -> Self {
        let mut board = [0u8; OTH_CELLS];
        board[oth_idx(3, 3)] = Player::P2.cell_val(); // D4 White
        board[oth_idx(4, 3)] = Player::P1.cell_val(); // E4 Black
        board[oth_idx(3, 4)] = Player::P1.cell_val(); // D5 Black
        board[oth_idx(4, 4)] = Player::P2.cell_val(); // E5 White
        Self {
            board,
            turn: Player::P1,
            last_move: None,
            last_flipped: Vec::new(),
            status: GameStatus::InProgress,
            history: Vec::new(),
            raw_moves: Vec::new(),
            undo_stack: Vec::new(),
        }
    }

    /// Tactical mid-opening Othello position (8 moves in, dynamic edges & mobility).
    pub fn new_showcase() -> Self {
        let mut g = Self::new();
        for coord in ["D3", "C5", "D6", "E3", "F4", "C3", "B4", "F5"] {
            if let Some((c, r)) = parse_oth_coord(coord) {
                let _ = g.play(c, r);
            }
        }
        g
    }

    pub fn cell(&self, c: u8, r: u8) -> u8 {
        if (c as usize) < OTH_SIZE && (r as usize) < OTH_SIZE {
            self.board[oth_idx(c, r)]
        } else {
            0
        }
    }

    pub fn counts(&self) -> (u8, u8) {
        let mut b = 0u8;
        let mut w = 0u8;
        for &v in &self.board {
            if v == 1 {
                b += 1;
            } else if v == 2 {
                w += 1;
            }
        }
        (b, w)
    }

    pub fn legal_moves(&self) -> Vec<(u8, u8)> {
        if self.status.is_finished() {
            return Vec::new();
        }
        legal_moves_on(&self.board, self.turn)
    }

    fn snapshot(&self) -> OthelloSnapshot {
        OthelloSnapshot {
            board: self.board,
            turn: self.turn,
            last_move: self.last_move,
            last_flipped: self.last_flipped.clone(),
            status: self.status.clone(),
            move_len: self.history.len(),
            raw_len: self.raw_moves.len(),
        }
    }

    pub fn play(&mut self, c: u8, r: u8) -> Result<String, String> {
        if self.status.is_finished() {
            return Err(String::from("Game is already finished"));
        }
        let mover = self.turn;
        let (flips, cnt) = flips_for_move(&self.board, mover, c, r);
        if cnt == 0 {
            return Err(format!("Illegal Othello move {}", format_oth_coord(c, r)));
        }

        self.undo_stack.push(self.snapshot());
        if self.undo_stack.len() > 128 {
            self.undo_stack.remove(0);
        }

        let me = mover.cell_val();
        self.board[oth_idx(c, r)] = me;
        self.last_flipped.clear();
        for &idx in &flips[..cnt] {
            self.board[idx as usize] = me;
            self.last_flipped.push(((idx as usize % OTH_SIZE) as u8, (idx as usize / OTH_SIZE) as u8));
        }
        self.last_move = Some((c, r));

        let coord = format_oth_coord(c, r);
        let ply = (self.history.len() + 1) as u16;
        self.history.push(MoveEntry {
            ply,
            player: mover,
            notation: coord.clone(),
            detail: format!("+{cnt} flip"),
        });
        self.raw_moves.push((mover, Some((c, r))));

        let opp = mover.opponent();
        let opp_moves = legal_moves_on(&self.board, opp);
        let who = if mover == Player::P1 { "Black" } else { "White" };

        if !opp_moves.is_empty() {
            self.turn = opp;
            Ok(format!("{who} played {coord} (flipped {cnt})"))
        } else {
            // Opponent has no moves -> check if mover has moves (auto-pass) or game ends
            let my_moves = legal_moves_on(&self.board, mover);
            if !my_moves.is_empty() {
                let opp_name = if opp == Player::P1 { "Black" } else { "White" };
                let pass_ply = (self.history.len() + 1) as u16;
                self.history.push(MoveEntry {
                    ply: pass_ply,
                    player: opp,
                    notation: String::from("Pass"),
                    detail: String::from("No moves"),
                });
                self.raw_moves.push((opp, None));
                self.turn = mover;
                Ok(format!("{who} played {coord} - {opp_name} auto-passed!"))
            } else {
                self.finish_by_count();
                let (b, w) = self.counts();
                Ok(format!("{who} played {coord} - Final: Black {b} vs White {w}"))
            }
        }
    }

    fn finish_by_count(&mut self) {
        let (b, w) = self.counts();
        let (winner, reason) = if b > w {
            (Some(Player::P1), format!("Black wins {b}-{w}"))
        } else if w > b {
            (Some(Player::P2), format!("White wins {w}-{b}"))
        } else {
            (None, format!("Draw {b}-{w}"))
        };
        self.status = GameStatus::Finished { winner, reason };
    }

    pub fn resign(&mut self, loser: Player) {
        if self.status.is_finished() {
            return;
        }
        let winner = loser.opponent();
        let w_name = if winner == Player::P1 { "Black" } else { "White" };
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
        self.last_flipped = snap.last_flipped;
        self.status = snap.status;
        self.history.truncate(snap.move_len);
        self.raw_moves.truncate(snap.raw_len);
        true
    }

    fn eval_board(board: &[u8; OTH_CELLS], perspective: Player) -> i32 {
        let me = perspective.cell_val();
        let opp = perspective.opponent().cell_val();
        let mut pos_score = 0i32;
        let mut my_discs = 0i32;
        let mut opp_discs = 0i32;

        for i in 0..OTH_CELLS {
            let v = board[i];
            if v == me {
                my_discs += 1;
                pos_score += POS_WEIGHTS[i];
            } else if v == opp {
                opp_discs += 1;
                pos_score -= POS_WEIGHTS[i];
            }
        }

        // Dynamic corner adjacency correction: if a corner is occupied by us, its C/X squares are good
        let corners = [
            (0usize, [1usize, 8, 9]),
            (7, [6, 15, 14]),
            (56, [48, 57, 49]),
            (63, [55, 62, 54]),
        ];
        for (corner, adj) in corners {
            let cv = board[corner];
            if cv == me {
                for a in adj {
                    if board[a] == me {
                        pos_score += 45;
                    }
                }
            } else if cv == opp {
                for a in adj {
                    if board[a] == opp {
                        pos_score -= 45;
                    }
                }
            }
        }

        let empties = (OTH_CELLS as i32) - (my_discs + opp_discs);
        if empties == 0 {
            return (my_discs - opp_discs) * 1000;
        }
        if empties <= 10 {
            return pos_score + (my_discs - opp_discs) * 28;
        }

        let my_mob = legal_moves_on(board, perspective).len() as i32;
        let opp_mob = legal_moves_on(board, perspective.opponent()).len() as i32;
        if my_mob == 0 && opp_mob == 0 {
            return (my_discs - opp_discs) * 1000;
        }
        pos_score + (my_mob - opp_mob) * 14 + (my_discs - opp_discs) * 2
    }

    fn alphabeta(
        board: &[u8; OTH_CELLS],
        to_move: Player,
        perspective: Player,
        depth: u8,
        mut alpha: i32,
        mut beta: i32,
        nodes: &mut u32,
        node_limit: u32,
    ) -> i32 {
        *nodes = nodes.saturating_add(1);
        if depth == 0 || *nodes >= node_limit {
            return Self::eval_board(board, perspective);
        }

        let mut moves = legal_moves_on(board, to_move);
        if moves.is_empty() {
            let opp_moves = legal_moves_on(board, to_move.opponent());
            if opp_moves.is_empty() {
                return Self::eval_board(board, perspective);
            }
            return Self::alphabeta(
                board,
                to_move.opponent(),
                perspective,
                depth - 1,
                alpha,
                beta,
                nodes,
                node_limit,
            );
        }

        // Order corners & strong squares first for sharp alpha-beta pruning
        moves.sort_by(|a, b| POS_WEIGHTS[oth_idx(b.0, b.1)].cmp(&POS_WEIGHTS[oth_idx(a.0, a.1)]));

        let maximizing = to_move == perspective;
        if maximizing {
            let mut best = i32::MIN + 1;
            for (c, r) in moves {
                if let Some((next, _)) = apply_on_board(board, to_move, c, r) {
                    let val = Self::alphabeta(
                        &next,
                        to_move.opponent(),
                        perspective,
                        depth - 1,
                        alpha,
                        beta,
                        nodes,
                        node_limit,
                    );
                    if val > best {
                        best = val;
                    }
                    if best > alpha {
                        alpha = best;
                    }
                    if beta <= alpha || *nodes >= node_limit {
                        break;
                    }
                }
            }
            best
        } else {
            let mut best = i32::MAX - 1;
            for (c, r) in moves {
                if let Some((next, _)) = apply_on_board(board, to_move, c, r) {
                    let val = Self::alphabeta(
                        &next,
                        to_move.opponent(),
                        perspective,
                        depth - 1,
                        alpha,
                        beta,
                        nodes,
                        node_limit,
                    );
                    if val < best {
                        best = val;
                    }
                    if best < beta {
                        beta = best;
                    }
                    if beta <= alpha || *nodes >= node_limit {
                        break;
                    }
                }
            }
            best
        }
    }

    pub fn top_candidates(&self, limit: usize) -> Vec<CandidateMove> {
        let moves = self.legal_moves();
        if moves.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(i32, u8, u8)> = Vec::with_capacity(moves.len());
        for (c, r) in moves {
            if let Some((next, flips)) = apply_on_board(&self.board, self.turn, c, r) {
                let sc = Self::eval_board(&next, self.turn) + (flips as i32) * 3;
                scored.push((sc, c, r));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored
            .into_iter()
            .take(limit)
            .map(|(sc, c, r)| {
                let lbl = format_oth_coord(c, r);
                CandidateMove {
                    command: format!("play {lbl}"),
                    label: lbl,
                    cell: Some((c, r)),
                    score: sc,
                }
            })
            .collect()
    }

    pub fn choose_ai_move(&self, diff: Difficulty) -> Option<(u8, u8)> {
        let mut moves = self.legal_moves();
        if moves.is_empty() {
            return None;
        }
        if moves.len() == 1 {
            return Some(moves[0]);
        }

        moves.sort_by(|a, b| POS_WEIGHTS[oth_idx(b.0, b.1)].cmp(&POS_WEIGHTS[oth_idx(a.0, a.1)]));

        let (depth, node_limit) = match diff {
            Difficulty::Easy => (1u8, 120u32),
            Difficulty::Normal => (2u8, 600u32),
            Difficulty::Hard | Difficulty::TwoPlayer => (4u8, 2_400u32),
        };

        let mut nodes = 0u32;
        let mut scored: Vec<(i32, (u8, u8))> = Vec::with_capacity(moves.len());
        let mut alpha = i32::MIN + 1;
        let beta = i32::MAX - 1;

        for (c, r) in moves {
            if let Some((next, _)) = apply_on_board(&self.board, self.turn, c, r) {
                let val = Self::alphabeta(
                    &next,
                    self.turn.opponent(),
                    self.turn,
                    depth.saturating_sub(1),
                    alpha,
                    beta,
                    &mut nodes,
                    node_limit,
                );
                scored.push((val, (c, r)));
                if val > alpha && diff != Difficulty::Easy {
                    alpha = val;
                }
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0));

        if diff == Difficulty::Easy && scored.len() > 1 {
            let top_k = scored.len().min(3);
            let h = mix_hash((self.history.len() as u64).wrapping_mul(17) ^ 0x9e37);
            return Some(scored[(h as usize) % top_k].1);
        }
        scored.first().map(|x| x.1)
    }
}
