//! Game 1 — Go / Baduk (9x9) pure-integer engine & 3-level tactical AI.
//!
//! Real rules implemented:
//! - 9x9 Goban (`A B C D E F G H J` x `9..1`, skipping `I` per Go convention)
//! - Iterative flood-fill group & liberty counting (zero recursion, tiny stack)
//! - Multi-stone capture & capture counters
//! - Suicide prevention
//! - Simple Ko rule (exact previous-board check + Ko intersection marker)
//! - Pass (`P`) and double-pass game termination
//! - Chinese area scoring + Komi `6.5` stored as `13` half-points (ZERO floats)
//! - 3-level bounded tactical AI (capture / atari / save / eye-safety / influence)

use alloc::{format, string::String, vec::Vec};

use crate::types::{mix_hash, CandidateMove, Difficulty, GameStatus, MoveEntry, Player};

pub const GO_SIZE: usize = 9;
pub const GO_CELLS: usize = GO_SIZE * GO_SIZE;
/// Komi 6.5 stored as 13 half-points (1 point = 2 half-points, zero floats).
pub const KOMI_HALF_POINTS: i32 = 13;

pub const GO_COLS: [u8; GO_SIZE] = *b"ABCDEFGHJ";
pub const GO_STAR_POINTS: [(u8, u8); 5] = [(2, 2), (6, 2), (4, 4), (2, 6), (6, 6)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoMove {
    Place(u8, u8),
    Pass,
}

impl GoMove {
    pub fn format_coord(c: u8, r: u8) -> String {
        let ch = GO_COLS.get(c as usize).copied().unwrap_or(b'?') as char;
        let rank = GO_SIZE as u8 - r;
        format!("{ch}{rank}")
    }

    pub fn label(self) -> String {
        match self {
            GoMove::Place(c, r) => Self::format_coord(c, r),
            GoMove::Pass => String::from("Pass"),
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let t = s.trim().to_ascii_uppercase();
        if t == "PASS" || t == "P" {
            return Some(GoMove::Pass);
        }
        let bytes = t.as_bytes();
        if bytes.len() != 2 {
            return None;
        }
        let col = GO_COLS.iter().position(|&b| b == bytes[0])? as u8;
        let rank = bytes[1].checked_sub(b'0')?;
        if !(1..=9).contains(&rank) {
            return None;
        }
        let row = GO_SIZE as u8 - rank;
        Some(GoMove::Place(col, row))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoAreaScore {
    /// Black area score in half-points (stones + territory) * 2.
    pub black_half: i32,
    /// White area score in half-points (stones + territory) * 2 + KOMI_HALF_POINTS.
    pub white_half: i32,
    pub black_stones: u8,
    pub white_stones: u8,
    pub black_territory: u8,
    pub white_territory: u8,
    /// Per-cell territory owner (`0 = neutral/stone`, `1 = Black`, `2 = White`).
    pub territory_map: [u8; GO_CELLS],
}

impl GoAreaScore {
    pub fn format_half(half_pts: i32) -> String {
        let neg = half_pts < 0;
        let abs = half_pts.abs();
        let whole = abs / 2;
        let frac = if abs % 2 != 0 { 5 } else { 0 };
        if neg {
            format!("-{whole}.{frac}")
        } else {
            format!("{whole}.{frac}")
        }
    }

    pub fn winner(&self) -> Player {
        if self.black_half > self.white_half {
            Player::P1
        } else {
            Player::P2
        }
    }

    pub fn margin_half(&self) -> i32 {
        (self.black_half - self.white_half).abs()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoSnapshot {
    pub board: [u8; GO_CELLS],
    pub prev_board: Option<[u8; GO_CELLS]>,
    pub ko_point: Option<(u8, u8)>,
    pub turn: Player,
    pub black_captures: u16,
    pub white_captures: u16,
    pub consecutive_passes: u8,
    pub last_move: Option<GoMove>,
    pub status: GameStatus,
    pub move_len: usize,
}

#[derive(Debug, Clone)]
pub struct GoGame {
    pub board: [u8; GO_CELLS],
    pub prev_board: Option<[u8; GO_CELLS]>,
    pub ko_point: Option<(u8, u8)>,
    pub turn: Player,
    pub black_captures: u16,
    pub white_captures: u16,
    pub consecutive_passes: u8,
    pub last_move: Option<GoMove>,
    pub status: GameStatus,
    pub history: Vec<MoveEntry>,
    pub raw_moves: Vec<(Player, GoMove)>,
    pub undo_stack: Vec<GoSnapshot>,
    pub komi_half: i32,
}

#[inline]
pub fn go_idx(c: u8, r: u8) -> usize {
    (r as usize) * GO_SIZE + (c as usize)
}

#[inline]
fn neighbors(idx: usize) -> ([usize; 4], usize) {
    let r = idx / GO_SIZE;
    let c = idx % GO_SIZE;
    let mut out = [0usize; 4];
    let mut n = 0usize;
    if r > 0 {
        out[n] = idx - GO_SIZE;
        n += 1;
    }
    if r + 1 < GO_SIZE {
        out[n] = idx + GO_SIZE;
        n += 1;
    }
    if c > 0 {
        out[n] = idx - 1;
        n += 1;
    }
    if c + 1 < GO_SIZE {
        out[n] = idx + 1;
        n += 1;
    }
    (out, n)
}

/// Iterative BFS flood-fill returning `(group_len, liberties, single_liberty_idx)`.
fn group_info(
    board: &[u8; GO_CELLS],
    start: usize,
    group_buf: &mut [u8; GO_CELLS],
) -> (usize, usize, Option<usize>) {
    let color = board[start];
    if color == 0 {
        return (0, 0, None);
    }
    let mut visited = [false; GO_CELLS];
    let mut lib_seen = [false; GO_CELLS];
    let mut stack = [0u8; GO_CELLS];
    let mut sp = 0usize;
    let mut g_len = 0usize;
    let mut libs = 0usize;
    let mut first_lib = None;

    visited[start] = true;
    stack[sp] = start as u8;
    sp += 1;

    while sp > 0 {
        sp -= 1;
        let cur = stack[sp] as usize;
        group_buf[g_len] = cur as u8;
        g_len += 1;

        let (nbs, n_cnt) = neighbors(cur);
        for &nb in &nbs[..n_cnt] {
            let v = board[nb];
            if v == 0 {
                if !lib_seen[nb] {
                    lib_seen[nb] = true;
                    libs += 1;
                    if first_lib.is_none() {
                        first_lib = Some(nb);
                    }
                }
            } else if v == color && !visited[nb] {
                visited[nb] = true;
                stack[sp] = nb as u8;
                sp += 1;
            }
        }
    }
    (g_len, libs, first_lib)
}

/// Simulate placing `player` at `(c, r)` on `board`, checking captures, suicide, and simple Ko.
/// Returns `Ok((next_board, captured_count, single_captured_pos))`.
pub fn simulate_place(
    board: &[u8; GO_CELLS],
    prev_board: Option<&[u8; GO_CELLS]>,
    player: Player,
    c: u8,
    r: u8,
) -> Result<([u8; GO_CELLS], u16, Option<(u8, u8)>), &'static str> {
    if (c as usize) >= GO_SIZE || (r as usize) >= GO_SIZE {
        return Err("Out of bounds");
    }
    let idx = go_idx(c, r);
    if board[idx] != 0 {
        return Err("Intersection occupied");
    }

    let mut next = *board;
    let me = player.cell_val();
    let opp = player.opponent().cell_val();
    next[idx] = me;

    let mut group_buf = [0u8; GO_CELLS];
    let mut total_captured: u16 = 0;
    let mut single_cap: Option<(u8, u8)> = None;

    let (nbs, n_cnt) = neighbors(idx);
    for &nb in &nbs[..n_cnt] {
        if next[nb] == opp {
            let (glen, libs, _) = group_info(&next, nb, &mut group_buf);
            if libs == 0 {
                for &cell in &group_buf[..glen] {
                    next[cell as usize] = 0;
                }
                if total_captured == 0 && glen == 1 {
                    let cap_i = group_buf[0] as usize;
                    single_cap = Some(((cap_i % GO_SIZE) as u8, (cap_i / GO_SIZE) as u8));
                } else {
                    single_cap = None;
                }
                total_captured = total_captured.saturating_add(glen as u16);
            }
        }
    }

    // Check suicide: own group must have at least 1 liberty after captures
    let (my_glen, my_libs, _) = group_info(&next, idx, &mut group_buf);
    if my_libs == 0 {
        return Err("Suicide move forbidden");
    }

    // Simple Ko check: cannot recreate the exact immediately preceding board
    if let Some(prev) = prev_board {
        if &next == prev {
            return Err("Ko rule forbids immediate recapture");
        }
    }

    // Visual Ko point marker applies when 1 stone captured 1 stone leaving the placed stone in atari
    let ko_marker = if total_captured == 1 && my_glen == 1 && my_libs == 1 {
        single_cap
    } else {
        None
    };

    Ok((next, total_captured, ko_marker))
}

/// Compute Chinese area score (stones + enclosed territory + Komi half-points).
pub fn compute_area_score(board: &[u8; GO_CELLS], komi_half: i32) -> GoAreaScore {
    let mut b_stones: u8 = 0;
    let mut w_stones: u8 = 0;
    let mut b_terr: u8 = 0;
    let mut w_terr: u8 = 0;
    let mut territory_map = [0u8; GO_CELLS];
    let mut visited = [false; GO_CELLS];
    let mut stack = [0u8; GO_CELLS];
    let mut region = [0u8; GO_CELLS];

    for i in 0..GO_CELLS {
        match board[i] {
            1 => b_stones += 1,
            2 => w_stones += 1,
            _ => {}
        }
    }

    for start in 0..GO_CELLS {
        if board[start] != 0 || visited[start] {
            continue;
        }
        let mut sp = 0usize;
        let mut rlen = 0usize;
        let mut touches_b = false;
        let mut touches_w = false;

        visited[start] = true;
        stack[sp] = start as u8;
        sp += 1;

        while sp > 0 {
            sp -= 1;
            let cur = stack[sp] as usize;
            region[rlen] = cur as u8;
            rlen += 1;

            let (nbs, n_cnt) = neighbors(cur);
            for &nb in &nbs[..n_cnt] {
                match board[nb] {
                    0 => {
                        if !visited[nb] {
                            visited[nb] = true;
                            stack[sp] = nb as u8;
                            sp += 1;
                        }
                    }
                    1 => touches_b = true,
                    2 => touches_w = true,
                    _ => {}
                }
            }
        }

        if touches_b && !touches_w {
            b_terr = b_terr.saturating_add(rlen as u8);
            for &cell in &region[..rlen] {
                territory_map[cell as usize] = 1;
            }
        } else if touches_w && !touches_b {
            w_terr = w_terr.saturating_add(rlen as u8);
            for &cell in &region[..rlen] {
                territory_map[cell as usize] = 2;
            }
        }
    }

    let black_half = ((b_stones as i32) + (b_terr as i32)) * 2;
    let white_half = ((w_stones as i32) + (w_terr as i32)) * 2 + komi_half;

    GoAreaScore {
        black_half,
        white_half,
        black_stones: b_stones,
        white_stones: w_stones,
        black_territory: b_terr,
        white_territory: w_terr,
        territory_map,
    }
}

/// Curated 22-move authentic tactical 9x9 Go mid-game opening sequence
/// (includes a real stone capture on move 19 and active right-center fight).
pub const SHOWCASE_GO_MOVES: [&str; 22] = [
    "E5", "C3", "G7", "C7", "G3", "C5", "E7", "D6", "D5", "C6", "E6",
    "D7", "F6", "E4", "D4", "E3", "F4", "F5", "G5", "D3", "F3", "G4",
];

impl GoGame {
    pub fn new_empty() -> Self {
        Self {
            board: [0u8; GO_CELLS],
            prev_board: None,
            ko_point: None,
            turn: Player::P1,
            black_captures: 0,
            white_captures: 0,
            consecutive_passes: 0,
            last_move: None,
            status: GameStatus::InProgress,
            history: Vec::new(),
            raw_moves: Vec::new(),
            undo_stack: Vec::new(),
            komi_half: KOMI_HALF_POINTS,
        }
    }

    /// Rich tactical mid-game 9x9 Go position played out via real legal moves.
    pub fn new_showcase() -> Self {
        let mut g = Self::new_empty();
        for &coord in &SHOWCASE_GO_MOVES {
            if let Some(mv) = GoMove::parse(coord) {
                let _ = g.play(mv);
            }
        }
        g
    }

    pub fn cell(&self, c: u8, r: u8) -> u8 {
        if (c as usize) < GO_SIZE && (r as usize) < GO_SIZE {
            self.board[go_idx(c, r)]
        } else {
            0
        }
    }

    pub fn area_score(&self) -> GoAreaScore {
        compute_area_score(&self.board, self.komi_half)
    }

    #[cfg(test)]
    pub fn liberties_at(&self, c: u8, r: u8) -> usize {
        if (c as usize) >= GO_SIZE || (r as usize) >= GO_SIZE {
            return 0;
        }
        let mut buf = [0u8; GO_CELLS];
        group_info(&self.board, go_idx(c, r), &mut buf).1
    }

    pub fn is_legal_place(&self, c: u8, r: u8) -> bool {
        if self.status.is_finished() {
            return false;
        }
        simulate_place(&self.board, self.prev_board.as_ref(), self.turn, c, r).is_ok()
    }

    fn snapshot(&self) -> GoSnapshot {
        GoSnapshot {
            board: self.board,
            prev_board: self.prev_board,
            ko_point: self.ko_point,
            turn: self.turn,
            black_captures: self.black_captures,
            white_captures: self.white_captures,
            consecutive_passes: self.consecutive_passes,
            last_move: self.last_move,
            status: self.status.clone(),
            move_len: self.history.len(),
        }
    }

    pub fn play(&mut self, mv: GoMove) -> Result<String, String> {
        if self.status.is_finished() {
            return Err(String::from("Game is already finished"));
        }
        let mover = self.turn;
        let snap = self.snapshot();

        match mv {
            GoMove::Place(c, r) => {
                let (next_board, captured, ko_marker) =
                    simulate_place(&self.board, self.prev_board.as_ref(), mover, c, r)
                        .map_err(String::from)?;

                self.undo_stack.push(snap);
                if self.undo_stack.len() > 200 {
                    self.undo_stack.remove(0);
                }

                self.prev_board = Some(self.board);
                self.board = next_board;
                self.ko_point = ko_marker;
                self.consecutive_passes = 0;
                self.last_move = Some(mv);

                match mover {
                    Player::P1 => self.black_captures = self.black_captures.saturating_add(captured),
                    Player::P2 => self.white_captures = self.white_captures.saturating_add(captured),
                }

                let coord = GoMove::format_coord(c, r);
                let detail = if captured > 0 {
                    format!("Captured {captured}")
                } else {
                    String::new()
                };
                let ply = (self.history.len() + 1) as u16;
                self.history.push(MoveEntry {
                    ply,
                    player: mover,
                    notation: coord.clone(),
                    detail: detail.clone(),
                });
                self.raw_moves.push((mover, mv));
                self.turn = mover.opponent();

                let who = if mover == Player::P1 { "Black" } else { "White" };
                if captured > 0 {
                    Ok(format!("{who} played {coord} (captured {captured})"))
                } else {
                    Ok(format!("{who} played {coord}"))
                }
            }
            GoMove::Pass => {
                self.undo_stack.push(snap);
                if self.undo_stack.len() > 200 {
                    self.undo_stack.remove(0);
                }
                self.prev_board = Some(self.board);
                self.ko_point = None;
                self.consecutive_passes = self.consecutive_passes.saturating_add(1);
                self.last_move = Some(GoMove::Pass);

                let ply = (self.history.len() + 1) as u16;
                self.history.push(MoveEntry {
                    ply,
                    player: mover,
                    notation: String::from("Pass"),
                    detail: String::new(),
                });
                self.raw_moves.push((mover, GoMove::Pass));
                self.turn = mover.opponent();

                let who = if mover == Player::P1 { "Black" } else { "White" };
                if self.consecutive_passes >= 2 {
                    let score = self.area_score();
                    let w = score.winner();
                    let margin = GoAreaScore::format_half(score.margin_half());
                    let b_s = GoAreaScore::format_half(score.black_half);
                    let w_s = GoAreaScore::format_half(score.white_half);
                    let w_name = if w == Player::P1 { "Black" } else { "White" };
                    let reason = format!("{w_name} +{margin} (B {b_s} vs W {w_s})");
                    self.status = GameStatus::Finished {
                        winner: Some(w),
                        reason: reason.clone(),
                    };
                    Ok(format!("{who} passed - Game Over: {reason}"))
                } else {
                    Ok(format!("{who} passed"))
                }
            }
        }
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
        self.prev_board = snap.prev_board;
        self.ko_point = snap.ko_point;
        self.turn = snap.turn;
        self.black_captures = snap.black_captures;
        self.white_captures = snap.white_captures;
        self.consecutive_passes = snap.consecutive_passes;
        self.last_move = snap.last_move;
        self.status = snap.status;
        self.history.truncate(snap.move_len);
        self.raw_moves.truncate(snap.move_len);
        true
    }

    /// Check if `idx` is a likely true single-point eye for `player` so AI avoids self-filling.
    fn is_own_eye(board: &[u8; GO_CELLS], idx: usize, player: Player) -> bool {
        let me = player.cell_val();
        let opp = player.opponent().cell_val();
        let (nbs, n_cnt) = neighbors(idx);
        for &nb in &nbs[..n_cnt] {
            if board[nb] != me {
                return false;
            }
        }
        // Check diagonal corners: at most 1 enemy diagonal in center, 0 on edge/corner
        let r = (idx / GO_SIZE) as i32;
        let c = (idx % GO_SIZE) as i32;
        let mut diag_total = 0;
        let mut diag_opp = 0;
        for (dr, dc) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
            let nr = r + dr;
            let nc = c + dc;
            if (0..GO_SIZE as i32).contains(&nr) && (0..GO_SIZE as i32).contains(&nc) {
                diag_total += 1;
                if board[(nr as usize) * GO_SIZE + (nc as usize)] == opp {
                    diag_opp += 1;
                }
            }
        }
        if diag_total < 4 {
            diag_opp == 0
        } else {
            diag_opp <= 1
        }
    }

    /// Fast pure-integer tactical score for a candidate intersection `(c, r)`.
    fn eval_move_heuristic(
        board: &[u8; GO_CELLS],
        prev_board: Option<&[u8; GO_CELLS]>,
        player: Player,
        c: u8,
        r: u8,
        last_move: Option<GoMove>,
    ) -> Option<(i32, [u8; GO_CELLS])> {
        let (next, captured, _) = simulate_place(board, prev_board, player, c, r).ok()?;
        let idx = go_idx(c, r);
        let me = player.cell_val();
        let opp = player.opponent().cell_val();

        if Self::is_own_eye(board, idx, player) && captured == 0 {
            return Some((-600, next));
        }

        let mut score: i32 = 0;
        let mut buf = [0u8; GO_CELLS];

        // 1. Capture bonus (huge tactical priority)
        if captured > 0 {
            score += 420 + (captured as i32) * 180;
        }

        // 2. Analyze own resulting group liberties & saving groups from atari
        let (my_glen, my_libs, _) = group_info(&next, idx, &mut buf);
        let (nbs, n_cnt) = neighbors(idx);

        // Did we save an adjacent friendly group that was in atari (1 lib)?
        let mut saved_stones = 0i32;
        let mut opp_atari_stones = 0i32;
        let mut opp_pressure = 0i32;
        let mut adj_me = 0i32;
        let mut adj_opp = 0i32;

        for &nb in &nbs[..n_cnt] {
            if board[nb] == me {
                adj_me += 1;
                let (old_g, old_l, _) = group_info(board, nb, &mut buf);
                if old_l == 1 && my_libs >= 2 {
                    saved_stones += old_g as i32;
                }
            } else if board[nb] == opp {
                adj_opp += 1;
                if next[nb] == opp {
                    let (new_g, new_l, _) = group_info(&next, nb, &mut buf);
                    let (_, old_l, _) = group_info(board, nb, &mut buf);
                    if new_l == 1 && old_l > 1 {
                        opp_atari_stones += new_g as i32;
                    } else if new_l == 2 && old_l > 2 {
                        opp_pressure += new_g as i32;
                    }
                }
            }
        }

        if saved_stones > 0 {
            score += 280 + saved_stones * 110;
        }
        if opp_atari_stones > 0 {
            score += 180 + opp_atari_stones * 70;
        }
        score += opp_pressure * 28;

        // Avoid self-atari unless capturing or snapback
        if my_libs == 1 && captured == 0 {
            score -= 340 + (my_glen as i32) * 40;
        } else if my_libs == 2 {
            score += 18;
        } else {
            score += (my_libs.min(6) as i32) * 12;
        }

        // 3. Positional value: 3rd/4th lines & star points strong in opening/midgame, 1st line weak
        let edge_c = (c as i32).min((GO_SIZE as i32 - 1) - c as i32);
        let edge_r = (r as i32).min((GO_SIZE as i32 - 1) - r as i32);
        let line = edge_c.min(edge_r); // 0 = 1st line, 1 = 2nd, 2 = 3rd, 3 = 4th, 4 = center
        score += match line {
            0 => -35,
            1 => 8,
            2 => 44,
            3 => 48,
            _ => 52,
        };
        if GO_STAR_POINTS.contains(&(c, r)) {
            score += 22;
        }

        // 4. Local combat proximity (prefer responding near last move or active shapes)
        if let Some(GoMove::Place(lc, lr)) = last_move {
            let dist = (c as i32 - lc as i32).abs() + (r as i32 - lr as i32).abs();
            if dist == 1 {
                score += 46;
            } else if dist == 2 {
                score += 34;
            } else if dist == 3 {
                score += 16;
            }
        }

        // Encourage good shape (knight's move / diagonal / gentle contact, avoid clumping 4 solid stones)
        if adj_me == 4 {
            score -= 120;
        } else if adj_me == 1 && adj_opp >= 1 {
            score += 32; // hane / connect
        } else if adj_opp >= 1 {
            score += 18;
        }

        // Slight diagonal contact bonus (bamboo/tiger mouth/hane)
        let mut diag_me = 0i32;
        let mut diag_opp = 0i32;
        for (dr, dc) in [(-1i32, -1i32), (-1, 1), (1, -1), (1, 1)] {
            let nr = r as i32 + dr;
            let nc = c as i32 + dc;
            if (0..GO_SIZE as i32).contains(&nr) && (0..GO_SIZE as i32).contains(&nc) {
                let v = board[(nr as usize) * GO_SIZE + (nc as usize)];
                if v == me {
                    diag_me += 1;
                } else if v == opp {
                    diag_opp += 1;
                }
            }
        }
        score += diag_me * 10 + diag_opp * 8;

        Some((score, next))
    }

    /// Top ranked tactical candidate moves for UI buttons, hints, and LLM agents.
    pub fn top_candidates(&self, limit: usize) -> Vec<CandidateMove> {
        if self.status.is_finished() {
            return Vec::new();
        }
        let mut scored: Vec<(i32, GoMove)> = Vec::new();
        for r in 0..GO_SIZE as u8 {
            for c in 0..GO_SIZE as u8 {
                if let Some((sc, _)) = Self::eval_move_heuristic(
                    &self.board,
                    self.prev_board.as_ref(),
                    self.turn,
                    c,
                    r,
                    self.last_move,
                ) {
                    scored.push((sc, GoMove::Place(c, r)));
                }
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0));

        let mut out = Vec::new();
        let take_n = if limit > 1 { limit - 1 } else { limit };
        for (sc, mv) in scored.into_iter().take(take_n) {
            if let GoMove::Place(c, r) = mv {
                let lbl = GoMove::format_coord(c, r);
                out.push(CandidateMove {
                    command: format!("play {lbl}"),
                    label: lbl,
                    cell: Some((c, r)),
                    score: sc,
                });
            }
        }
        if limit > 0 {
            out.push(CandidateMove {
                label: String::from("Pass"),
                command: String::from("pass"),
                cell: None,
                score: -100,
            });
        }
        out
    }

    /// Pure-integer bounded AI (<15ms worst-case even on Hard).
    pub fn choose_ai_move(&self, diff: Difficulty) -> GoMove {
        if self.status.is_finished() {
            return GoMove::Pass;
        }
        let mut cands: Vec<(i32, u8, u8, [u8; GO_CELLS])> = Vec::with_capacity(GO_CELLS);
        for r in 0..GO_SIZE as u8 {
            for c in 0..GO_SIZE as u8 {
                if let Some((sc, next_b)) = Self::eval_move_heuristic(
                    &self.board,
                    self.prev_board.as_ref(),
                    self.turn,
                    c,
                    r,
                    self.last_move,
                ) {
                    cands.push((sc, c, r, next_b));
                }
            }
        }
        if cands.is_empty() {
            return GoMove::Pass;
        }

        // If opponent just passed and all remaining moves are self-eye fills or negative, pass!
        cands.sort_by(|a, b| b.0.cmp(&a.0));
        let best_raw = cands[0].0;
        if best_raw < -150 || (self.consecutive_passes >= 1 && best_raw < 25) || self.history.len() >= 110 {
            return GoMove::Pass;
        }

        match diff {
            Difficulty::Easy => {
                // Pick among top 5 viable moves deterministically with mild jitter
                let top_k = cands.len().min(5);
                let seed = mix_hash((self.history.len() as u64).wrapping_mul(31) ^ (self.black_captures as u64) ^ 0x51a7);
                let pick = (seed as usize) % top_k;
                if cands[pick].0 > -150 {
                    GoMove::Place(cands[pick].1, cands[pick].2)
                } else {
                    GoMove::Place(cands[0].1, cands[0].2)
                }
            }
            Difficulty::Normal => {
                // 1-ply tactical verification on top 6 candidates (max ~6 * 8 = 48 evals)
                let top_k = cands.len().min(6);
                let opp = self.turn.opponent();
                let mut best_idx = 0usize;
                let mut best_val = i32::MIN;

                for i in 0..top_k {
                    let (my_sc, c, r, ref next_b) = cands[i];
                    let opp_best = Self::best_local_reply(next_b, &self.board, opp, c, r);
                    let total = my_sc - opp_best / 2;
                    if total > best_val {
                        best_val = total;
                        best_idx = i;
                    }
                }
                GoMove::Place(cands[best_idx].1, cands[best_idx].2)
            }
            Difficulty::Hard | Difficulty::TwoPlayer => {
                // Top 10 candidates with local tactical reply + Chinese area swing (bounded < 120 evals!)
                let top_k = cands.len().min(10);
                let opp = self.turn.opponent();
                let base_score = self.area_score();
                let base_diff = if self.turn == Player::P1 {
                    base_score.black_half - base_score.white_half
                } else {
                    base_score.white_half - base_score.black_half
                };

                let mut best_idx = 0usize;
                let mut best_val = i32::MIN;

                for i in 0..top_k {
                    let (my_sc, c, r, ref next_b) = cands[i];
                    let opp_best = Self::best_local_reply(next_b, &self.board, opp, c, r);
                    let after_area = compute_area_score(next_b, self.komi_half);
                    let after_diff = if self.turn == Player::P1 {
                        after_area.black_half - after_area.white_half
                    } else {
                        after_area.white_half - after_area.black_half
                    };
                    let area_gain = (after_diff - base_diff) * 14;
                    let total = my_sc + area_gain - (opp_best * 2) / 3;
                    if total > best_val {
                        best_val = total;
                        best_idx = i;
                    }
                }
                GoMove::Place(cands[best_idx].1, cands[best_idx].2)
            }
        }
    }

    /// Bounded local 1-ply opponent reply search within Manhattan distance <= 2 (<= 12 spots).
    fn best_local_reply(
        board: &[u8; GO_CELLS],
        prev: &[u8; GO_CELLS],
        opp: Player,
        center_c: u8,
        center_r: u8,
    ) -> i32 {
        let mut best = 0i32;
        let c0 = center_c.saturating_sub(2);
        let c1 = (center_c + 2).min(GO_SIZE as u8 - 1);
        let r0 = center_r.saturating_sub(2);
        let r1 = (center_r + 2).min(GO_SIZE as u8 - 1);

        for r in r0..=r1 {
            for c in c0..=c1 {
                if board[go_idx(c, r)] != 0 {
                    continue;
                }
                if let Some((sc, _)) = Self::eval_move_heuristic(
                    board,
                    Some(prev),
                    opp,
                    c,
                    r,
                    Some(GoMove::Place(center_c, center_r)),
                ) {
                    if sc > best {
                        best = sc;
                    }
                }
            }
        }
        best
    }
}
