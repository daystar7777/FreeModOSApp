//! Game 3 — Checkers / Draughts (8x8) pure-integer engine & alpha-beta AI.
//!
//! Real rules implemented:
//! - 8x8 board on dark squares `(c + r) % 2 == 1` (`A..H` x `8..1`)
//! - Diagonal 1-step forward moves for Men, 4-way diagonal moves for Kings
//! - Mandatory jump rule (if any capture exists, non-capture moves are illegal)
//! - Multi-jump capture chains (both atomic for AI/commands and step-by-step for UI)
//! - King promotion (`K` crown emblem) on reaching the opponent's back rank
//! - Win on 0 enemy pieces or 0 legal moves; draw on 60 quiet half-moves
//! - 3-level bounded alpha-beta AI

use alloc::{format, string::String, vec, vec::Vec};

use crate::types::{mix_hash, CandidateMove, Difficulty, GameStatus, MoveEntry, Player};

pub const CHK_SIZE: usize = 8;
pub const CHK_CELLS: usize = CHK_SIZE * CHK_SIZE;
pub const CHK_COLS: [u8; CHK_SIZE] = *b"ABCDEFGH";

pub const PIECE_EMPTY: u8 = 0;
pub const PIECE_P1_MAN: u8 = 1; // Red man (bottom -> moves UP: dr = -1)
pub const PIECE_P1_KING: u8 = 2; // Red king
pub const PIECE_P2_MAN: u8 = 3; // Slate/Dark man (top -> moves DOWN: dr = +1)
pub const PIECE_P2_KING: u8 = 4; // Slate/Dark king

#[inline]
pub fn chk_idx(c: u8, r: u8) -> usize {
    (r as usize) * CHK_SIZE + (c as usize)
}

#[inline]
pub fn piece_owner(p: u8) -> Option<Player> {
    match p {
        PIECE_P1_MAN | PIECE_P1_KING => Some(Player::P1),
        PIECE_P2_MAN | PIECE_P2_KING => Some(Player::P2),
        _ => None,
    }
}

#[inline]
pub fn is_king(p: u8) -> bool {
    p == PIECE_P1_KING || p == PIECE_P2_KING
}

pub fn format_chk_coord(c: u8, r: u8) -> String {
    let ch = CHK_COLS.get(c as usize).copied().unwrap_or(b'?') as char;
    let rank = CHK_SIZE as u8 - r;
    format!("{ch}{rank}")
}

pub fn parse_chk_coord(s: &str) -> Option<(u8, u8)> {
    let t = s.trim().to_ascii_uppercase();
    let b = t.as_bytes();
    if b.len() != 2 {
        return None;
    }
    let col = CHK_COLS.iter().position(|&x| x == b[0])? as u8;
    let rank = b[1].checked_sub(b'0')?;
    if !(1..=8).contains(&rank) {
        return None;
    }
    let row = CHK_SIZE as u8 - rank;
    Some((col, row))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckersMove {
    /// Ordered squares visited: `[from, ..., to]` (`len >= 2`).
    pub path: Vec<(u8, u8)>,
    /// Enemy squares jumped along `path`.
    pub captured: Vec<(u8, u8)>,
    /// Whether this move crowns a man into a King.
    pub promotes: bool,
}

impl CheckersMove {
    pub fn from_sq(&self) -> (u8, u8) {
        self.path[0]
    }

    pub fn to_sq(&self) -> (u8, u8) {
        *self.path.last().unwrap_or(&self.path[0])
    }

    pub fn is_capture(&self) -> bool {
        !self.captured.is_empty()
    }

    pub fn notation(&self) -> String {
        let sep = if self.is_capture() { "x" } else { "-" };
        let mut s = String::new();
        for (i, &(c, r)) in self.path.iter().enumerate() {
            if i > 0 {
                s.push_str(sep);
            }
            s.push_str(&format_chk_coord(c, r));
        }
        if self.promotes {
            s.push('K');
        }
        s
    }

    pub fn short_label(&self) -> String {
        let sep = if self.is_capture() { "x" } else { "-" };
        let a = self.from_sq();
        let b = self.to_sq();
        if self.path.len() > 2 {
            format!("{}x{}*", format_chk_coord(a.0, a.1), format_chk_coord(b.0, b.1))
        } else {
            format!("{}{sep}{}", format_chk_coord(a.0, a.1), format_chk_coord(b.0, b.1))
        }
    }
}

fn move_dirs(piece: u8) -> (&'static [(i32, i32)], usize) {
    const P1_DIRS: [(i32, i32); 2] = [(-1, -1), (1, -1)];
    const P2_DIRS: [(i32, i32); 2] = [(-1, 1), (1, 1)];
    const KING_DIRS: [(i32, i32); 4] = [(-1, -1), (1, -1), (-1, 1), (1, 1)];
    match piece {
        PIECE_P1_MAN => (&P1_DIRS, 2),
        PIECE_P2_MAN => (&P2_DIRS, 2),
        PIECE_P1_KING | PIECE_P2_KING => (&KING_DIRS, 4),
        _ => (&P1_DIRS, 0),
    }
}

#[inline]
fn reaches_king_row(piece: u8, r: u8) -> bool {
    (piece == PIECE_P1_MAN && r == 0) || (piece == PIECE_P2_MAN && r == (CHK_SIZE as u8 - 1))
}

/// Collect all maximal multi-jump capture chains starting from `(c, r)`.
fn collect_jumps_from(
    board: &[u8; CHK_CELLS],
    piece: u8,
    owner: Player,
    c: u8,
    r: u8,
    path: &mut Vec<(u8, u8)>,
    captured: &mut Vec<(u8, u8)>,
    out: &mut Vec<CheckersMove>,
) {
    let (dirs, dcnt) = move_dirs(piece);
    let mut found_next = false;

    for &(dc, dr) in &dirs[..dcnt] {
        let mc = c as i32 + dc;
        let mr = r as i32 + dr;
        let lc = c as i32 + dc * 2;
        let lr = r as i32 + dr * 2;
        if !(0..CHK_SIZE as i32).contains(&lc) || !(0..CHK_SIZE as i32).contains(&lr) {
            continue;
        }
        let mid = (mc as u8, mr as u8);
        let land = (lc as u8, lr as u8);
        let mid_p = board[chk_idx(mid.0, mid.1)];
        let land_p = board[chk_idx(land.0, land.1)];
        if land_p != PIECE_EMPTY {
            continue;
        }
        if piece_owner(mid_p) != Some(owner.opponent()) {
            continue;
        }
        if captured.contains(&mid) {
            continue;
        }

        found_next = true;
        let mut next_board = *board;
        next_board[chk_idx(c, r)] = PIECE_EMPTY;
        next_board[chk_idx(mid.0, mid.1)] = PIECE_EMPTY;
        let promoted = reaches_king_row(piece, land.1);
        let placed = if promoted {
            if owner == Player::P1 { PIECE_P1_KING } else { PIECE_P2_KING }
        } else {
            piece
        };
        next_board[chk_idx(land.0, land.1)] = placed;

        path.push(land);
        captured.push(mid);

        // Under standard Checkers rules, promotion to King ends the capture turn
        if promoted {
            out.push(CheckersMove {
                path: path.clone(),
                captured: captured.clone(),
                promotes: true,
            });
        } else {
            collect_jumps_from(
                &next_board,
                placed,
                owner,
                land.0,
                land.1,
                path,
                captured,
                out,
            );
        }

        path.pop();
        captured.pop();
    }

    if !found_next && !captured.is_empty() {
        out.push(CheckersMove {
            path: path.clone(),
            captured: captured.clone(),
            promotes: false,
        });
    }
}

/// Generate all legal moves for `player` on `board` (strict mandatory jump enforcement).
pub fn legal_moves_on(board: &[u8; CHK_CELLS], player: Player) -> Vec<CheckersMove> {
    let mut jumps = Vec::new();
    let mut path = Vec::with_capacity(8);
    let mut captured = Vec::with_capacity(8);

    for r in 0..CHK_SIZE as u8 {
        for c in 0..CHK_SIZE as u8 {
            let p = board[chk_idx(c, r)];
            if piece_owner(p) != Some(player) {
                continue;
            }
            path.clear();
            captured.clear();
            path.push((c, r));
            collect_jumps_from(board, p, player, c, r, &mut path, &mut captured, &mut jumps);
        }
    }

    if !jumps.is_empty() {
        return jumps;
    }

    let mut steps = Vec::new();
    for r in 0..CHK_SIZE as u8 {
        for c in 0..CHK_SIZE as u8 {
            let p = board[chk_idx(c, r)];
            if piece_owner(p) != Some(player) {
                continue;
            }
            let (dirs, dcnt) = move_dirs(p);
            for &(dc, dr) in &dirs[..dcnt] {
                let nc = c as i32 + dc;
                let nr = r as i32 + dr;
                if !(0..CHK_SIZE as i32).contains(&nc) || !(0..CHK_SIZE as i32).contains(&nr) {
                    continue;
                }
                let to = (nc as u8, nr as u8);
                if board[chk_idx(to.0, to.1)] == PIECE_EMPTY {
                    steps.push(CheckersMove {
                        path: vec![(c, r), to],
                        captured: Vec::new(),
                        promotes: reaches_king_row(p, to.1),
                    });
                }
            }
        }
    }
    steps
}

pub fn apply_move_on(board: &[u8; CHK_CELLS], mv: &CheckersMove) -> [u8; CHK_CELLS] {
    let mut next = *board;
    let from = mv.from_sq();
    let to = mv.to_sq();
    let p = next[chk_idx(from.0, from.1)];
    next[chk_idx(from.0, from.1)] = PIECE_EMPTY;
    for &(cc, cr) in &mv.captured {
        next[chk_idx(cc, cr)] = PIECE_EMPTY;
    }
    let placed = if mv.promotes {
        match piece_owner(p) {
            Some(Player::P1) => PIECE_P1_KING,
            Some(Player::P2) => PIECE_P2_KING,
            None => p,
        }
    } else {
        p
    };
    next[chk_idx(to.0, to.1)] = placed;
    next
}

#[derive(Debug, Clone)]
pub struct CheckersSnapshot {
    pub board: [u8; CHK_CELLS],
    pub turn: Player,
    pub selected: Option<(u8, u8)>,
    pub chain_from: Option<(u8, u8)>,
    pub last_path: Vec<(u8, u8)>,
    pub quiet_plies: u16,
    pub status: GameStatus,
    pub move_len: usize,
    pub raw_len: usize,
}

#[derive(Debug, Clone)]
pub struct CheckersGame {
    pub board: [u8; CHK_CELLS],
    pub turn: Player,
    pub selected: Option<(u8, u8)>,
    /// Set during an interactive multi-jump chain when the same piece must keep jumping.
    pub chain_from: Option<(u8, u8)>,
    pub chain_path: Vec<(u8, u8)>,
    pub chain_captured: Vec<(u8, u8)>,
    pub last_path: Vec<(u8, u8)>,
    pub quiet_plies: u16,
    pub status: GameStatus,
    pub history: Vec<MoveEntry>,
    pub raw_moves: Vec<(Player, CheckersMove)>,
    pub undo_stack: Vec<CheckersSnapshot>,
}

impl CheckersGame {
    pub fn new() -> Self {
        let mut board = [PIECE_EMPTY; CHK_CELLS];
        for r in 0..3u8 {
            for c in 0..CHK_SIZE as u8 {
                if (r + c) % 2 == 1 {
                    board[chk_idx(c, r)] = PIECE_P2_MAN;
                }
            }
        }
        for r in 5..8u8 {
            for c in 0..CHK_SIZE as u8 {
                if (r + c) % 2 == 1 {
                    board[chk_idx(c, r)] = PIECE_P1_MAN;
                }
            }
        }
        Self {
            board,
            turn: Player::P1,
            selected: None,
            chain_from: None,
            chain_path: Vec::new(),
            chain_captured: Vec::new(),
            last_path: Vec::new(),
            quiet_plies: 0,
            status: GameStatus::InProgress,
            history: Vec::new(),
            raw_moves: Vec::new(),
            undo_stack: Vec::new(),
        }
    }

    /// Tactical Checkers showcase with immediate capture tension.
    pub fn new_showcase() -> Self {
        let mut g = Self::new();
        for cmd in ["C3-D4", "B6-C5", "E3-F4", "D6-E5", "B3-C4"] {
            if let Some(mv) = g.parse_move(cmd) {
                let _ = g.play_move(mv);
            }
        }
        g
    }

    pub fn cell(&self, c: u8, r: u8) -> u8 {
        if (c as usize) < CHK_SIZE && (r as usize) < CHK_SIZE {
            self.board[chk_idx(c, r)]
        } else {
            PIECE_EMPTY
        }
    }

    /// Returns `(p1_total, p1_kings, p2_total, p2_kings)`.
    pub fn counts(&self) -> (u8, u8, u8, u8) {
        let (mut p1, mut k1, mut p2, mut k2) = (0u8, 0u8, 0u8, 0u8);
        for &v in &self.board {
            match v {
                PIECE_P1_MAN => p1 += 1,
                PIECE_P1_KING => {
                    p1 += 1;
                    k1 += 1;
                }
                PIECE_P2_MAN => p2 += 1,
                PIECE_P2_KING => {
                    p2 += 1;
                    k2 += 1;
                }
                _ => {}
            }
        }
        (p1, k1, p2, k2)
    }

    pub fn legal_moves(&self) -> Vec<CheckersMove> {
        if self.status.is_finished() {
            return Vec::new();
        }
        if let Some((fc, fr)) = self.chain_from {
            let p = self.board[chk_idx(fc, fr)];
            let mut jumps = Vec::new();
            let mut path = vec![(fc, fr)];
            let mut cap = Vec::new();
            collect_jumps_from(&self.board, p, self.turn, fc, fr, &mut path, &mut cap, &mut jumps);
            return jumps;
        }
        legal_moves_on(&self.board, self.turn)
    }

    pub fn has_mandatory_jump(&self) -> bool {
        self.legal_moves().iter().any(|m| m.is_capture())
    }

    /// Immediate next-hop destinations for the currently selected piece (used for board highlights).
    pub fn selected_destinations(&self) -> Vec<(u8, u8)> {
        let Some(sel) = self.selected else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for m in self.legal_moves() {
            if m.from_sq() == sel && m.path.len() >= 2 {
                let hop = m.path[1];
                if !out.contains(&hop) {
                    out.push(hop);
                }
                let end = m.to_sq();
                if !out.contains(&end) {
                    out.push(end);
                }
            }
        }
        out
    }

    fn snapshot(&self) -> CheckersSnapshot {
        CheckersSnapshot {
            board: self.board,
            turn: self.turn,
            selected: self.selected,
            chain_from: self.chain_from,
            last_path: self.last_path.clone(),
            quiet_plies: self.quiet_plies,
            status: self.status.clone(),
            move_len: self.history.len(),
            raw_len: self.raw_moves.len(),
        }
    }

    /// Interactive board click handler. Returns `Ok((turn_finished, message))`.
    pub fn click_square(&mut self, c: u8, r: u8) -> Result<(bool, String), String> {
        if self.status.is_finished() {
            return Err(String::from("Game is already finished"));
        }
        let legal = self.legal_moves();
        if legal.is_empty() {
            return Err(String::from("No legal moves"));
        }

        // If a piece is already selected, try matching a destination square
        if let Some(sel) = self.selected {
            // Exact full move ending at (c, r)
            if let Some(exact) = legal.iter().find(|m| m.from_sq() == sel && m.to_sq() == (c, r)) {
                let msg = self.play_move(exact.clone())?;
                return Ok((true, msg));
            }
            // Or first hop of a multi-jump starting at `sel` landing at `(c, r)`
            if let Some(multi) = legal.iter().find(|m| m.from_sq() == sel && m.path.len() > 2 && m.path[1] == (c, r)) {
                let hop_to = multi.path[1];
                let jumped = multi.captured[0];
                if self.chain_from.is_none() {
                    self.undo_stack.push(self.snapshot());
                    if self.undo_stack.len() > 128 {
                        self.undo_stack.remove(0);
                    }
                    self.chain_path = vec![sel];
                    self.chain_captured.clear();
                }
                let p = self.board[chk_idx(sel.0, sel.1)];
                self.board[chk_idx(sel.0, sel.1)] = PIECE_EMPTY;
                self.board[chk_idx(jumped.0, jumped.1)] = PIECE_EMPTY;
                self.board[chk_idx(hop_to.0, hop_to.1)] = p;
                self.chain_path.push(hop_to);
                self.chain_captured.push(jumped);
                self.chain_from = Some(hop_to);
                self.selected = Some(hop_to);
                return Ok((
                    false,
                    format!(
                        "Multi-jump! Continue jumping from {}",
                        format_chk_coord(hop_to.0, hop_to.1)
                    ),
                ));
            }
        }

        // Otherwise select a movable piece belonging to current player (unless locked in chain)
        if let Some(cf) = self.chain_from {
            return Err(format!(
                "Must continue multi-jump from {}",
                format_chk_coord(cf.0, cf.1)
            ));
        }

        if piece_owner(self.cell(c, r)) == Some(self.turn) {
            if legal.iter().any(|m| m.from_sq() == (c, r)) {
                self.selected = Some((c, r));
                return Ok((false, format!("Selected {}", format_chk_coord(c, r))));
            }
            if self.has_mandatory_jump() {
                return Err(String::from("Mandatory capture! Select a jumping piece"));
            }
            return Err(format!("Piece at {} has no legal moves", format_chk_coord(c, r)));
        }

        Err(String::from("Select one of your movable pieces"))
    }

    /// Execute a full (or chain-completing) legal `CheckersMove`.
    pub fn play_move(&mut self, mv: CheckersMove) -> Result<String, String> {
        if self.status.is_finished() {
            return Err(String::from("Game is already finished"));
        }
        let legal = self.legal_moves();
        if !legal.contains(&mv) {
            return Err(format!("Illegal checkers move {}", mv.notation()));
        }

        let mover = self.turn;
        let from = mv.from_sq();
        let moved_piece = self.board[chk_idx(from.0, from.1)];
        let is_man_move = !is_king(moved_piece);

        let full_move = if self.chain_from.is_some() {
            let mut path = self.chain_path.clone();
            path.extend_from_slice(&mv.path[1..]);
            let mut cap = self.chain_captured.clone();
            cap.extend_from_slice(&mv.captured);
            CheckersMove {
                path,
                captured: cap,
                promotes: mv.promotes,
            }
        } else {
            self.undo_stack.push(self.snapshot());
            if self.undo_stack.len() > 128 {
                self.undo_stack.remove(0);
            }
            mv.clone()
        };

        self.board = apply_move_on(&self.board, &mv);
        self.selected = None;
        self.chain_from = None;
        self.chain_path.clear();
        self.chain_captured.clear();
        self.last_path = full_move.path.clone();

        if full_move.is_capture() || is_man_move {
            self.quiet_plies = 0;
        } else {
            self.quiet_plies = self.quiet_plies.saturating_add(1);
        }

        let note = full_move.notation();
        let detail = if full_move.promotes {
            String::from("Crowned K!")
        } else if full_move.captured.len() > 1 {
            format!("x{} multi", full_move.captured.len())
        } else if full_move.captured.len() == 1 {
            String::from("Capture")
        } else {
            String::new()
        };

        let ply = (self.history.len() + 1) as u16;
        self.history.push(MoveEntry {
            ply,
            player: mover,
            notation: note.clone(),
            detail,
        });
        self.raw_moves.push((mover, full_move));

        let next_turn = mover.opponent();
        self.turn = next_turn;

        let (p1, _, p2, _) = self.counts();
        let opp_moves = legal_moves_on(&self.board, next_turn);
        let who = if mover == Player::P1 { "Red" } else { "Slate" };

        if p1 == 0 || p2 == 0 || opp_moves.is_empty() {
            let reason = format!("{who} wins!");
            self.status = GameStatus::Finished {
                winner: Some(mover),
                reason: reason.clone(),
            };
            return Ok(format!("{who} played {note} - {reason}"));
        }
        if self.quiet_plies >= 60 {
            let reason = String::from("Draw by 60-ply quiet rule");
            self.status = GameStatus::Finished {
                winner: None,
                reason: reason.clone(),
            };
            return Ok(format!("{who} played {note} - {reason}"));
        }

        Ok(format!("{who} played {note}"))
    }

    /// Parse notations like `"B3-C4"`, `"B3 C4"`, `"B3xD5"`, `"B3xD5xF7"`, `"move B3 C4"`.
    pub fn parse_move(&self, s: &str) -> Option<CheckersMove> {
        let cleaned = s
            .trim()
            .to_ascii_uppercase()
            .replace("MOVE ", "")
            .replace("PLAY ", "")
            .replace('K', "");
        let tokens: Vec<&str> = cleaned
            .split(|c: char| c == '-' || c == 'X' || c == ' ' || c == ',' || c == '>')
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.len() < 2 {
            return None;
        }
        let mut coords = Vec::with_capacity(tokens.len());
        for tok in tokens {
            coords.push(parse_chk_coord(tok)?);
        }
        let legal = self.legal_moves();
        if let Some(m) = legal.iter().find(|m| m.path == coords) {
            return Some(m.clone());
        }
        if coords.len() == 2 {
            let from = coords[0];
            let to = coords[1];
            if let Some(m) = legal.iter().find(|m| m.from_sq() == from && m.to_sq() == to) {
                return Some(m.clone());
            }
        }
        None
    }

    pub fn resign(&mut self, loser: Player) {
        if self.status.is_finished() {
            return;
        }
        let winner = loser.opponent();
        let w_name = if winner == Player::P1 { "Red" } else { "Slate" };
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
        self.selected = snap.selected;
        self.chain_from = snap.chain_from;
        self.chain_path.clear();
        self.chain_captured.clear();
        self.last_path = snap.last_path;
        self.quiet_plies = snap.quiet_plies;
        self.status = snap.status;
        self.history.truncate(snap.move_len);
        self.raw_moves.truncate(snap.raw_len);
        true
    }

    fn eval_board(board: &[u8; CHK_CELLS], perspective: Player) -> i32 {
        let mut score = 0i32;
        let mut p1_cnt = 0i32;
        let mut p2_cnt = 0i32;

        for r in 0..CHK_SIZE as u8 {
            for c in 0..CHK_SIZE as u8 {
                let p = board[chk_idx(c, r)];
                if p == PIECE_EMPTY {
                    continue;
                }
                let center_bonus = if (2..=5).contains(&c) && (2..=5).contains(&r) { 12 } else { 0 };
                let edge_guard = if c == 0 || c == 7 { 5 } else { 0 };
                match p {
                    PIECE_P1_MAN => {
                        p1_cnt += 1;
                        let adv = (7 - r as i32) * 8;
                        let back = if r == 7 { 14 } else { 0 };
                        score += 100 + adv + center_bonus + edge_guard + back;
                    }
                    PIECE_P1_KING => {
                        p1_cnt += 1;
                        score += 185 + center_bonus * 2;
                    }
                    PIECE_P2_MAN => {
                        p2_cnt += 1;
                        let adv = (r as i32) * 8;
                        let back = if r == 0 { 14 } else { 0 };
                        score -= 100 + adv + center_bonus + edge_guard + back;
                    }
                    PIECE_P2_KING => {
                        p2_cnt += 1;
                        score -= 185 + center_bonus * 2;
                    }
                    _ => {}
                }
            }
        }
        if p1_cnt == 0 {
            score = -50_000;
        } else if p2_cnt == 0 {
            score = 50_000;
        }
        if perspective == Player::P1 { score } else { -score }
    }

    fn alphabeta(
        board: &[u8; CHK_CELLS],
        to_move: Player,
        perspective: Player,
        depth: u8,
        mut alpha: i32,
        mut beta: i32,
        nodes: &mut u32,
        node_limit: u32,
    ) -> i32 {
        *nodes = nodes.saturating_add(1);
        let mut moves = legal_moves_on(board, to_move);
        if moves.is_empty() {
            return if to_move == perspective {
                -40_000 - (depth as i32) * 10
            } else {
                40_000 + (depth as i32) * 10
            };
        }
        if depth == 0 || *nodes >= node_limit {
            return Self::eval_board(board, perspective);
        }

        // Order multi-captures & promotions first
        moves.sort_by(|a, b| {
            let ka = (a.captured.len() as i32) * 10 + i32::from(a.promotes) * 6;
            let kb = (b.captured.len() as i32) * 10 + i32::from(b.promotes) * 6;
            kb.cmp(&ka)
        });

        if to_move == perspective {
            let mut best = i32::MIN + 1;
            for mv in &moves {
                let next = apply_move_on(board, mv);
                let v = Self::alphabeta(
                    &next,
                    to_move.opponent(),
                    perspective,
                    depth - 1,
                    alpha,
                    beta,
                    nodes,
                    node_limit,
                );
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
            for mv in &moves {
                let next = apply_move_on(board, mv);
                let v = Self::alphabeta(
                    &next,
                    to_move.opponent(),
                    perspective,
                    depth - 1,
                    alpha,
                    beta,
                    nodes,
                    node_limit,
                );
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
        let moves = self.legal_moves();
        if moves.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(i32, CheckersMove)> = moves
            .into_iter()
            .map(|m| {
                let next = apply_move_on(&self.board, &m);
                let sc = Self::eval_board(&next, self.turn)
                    + (m.captured.len() as i32) * 30
                    + i32::from(m.promotes) * 40;
                (sc, m)
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored
            .into_iter()
            .take(limit)
            .map(|(sc, m)| {
                let note = m.notation();
                let lbl = m.short_label();
                let to = m.to_sq();
                CandidateMove {
                    label: lbl,
                    command: format!("move {note}"),
                    cell: Some(to),
                    score: sc,
                }
            })
            .collect()
    }

    pub fn choose_ai_move(&self, diff: Difficulty) -> Option<CheckersMove> {
        let mut moves = self.legal_moves();
        if moves.is_empty() {
            return None;
        }
        if moves.len() == 1 {
            return Some(moves.remove(0));
        }
        moves.sort_by(|a, b| {
            let ka = (a.captured.len() as i32) * 10 + i32::from(a.promotes) * 6;
            let kb = (b.captured.len() as i32) * 10 + i32::from(b.promotes) * 6;
            kb.cmp(&ka)
        });

        let (depth, node_limit) = match diff {
            Difficulty::Easy => (1u8, 120u32),
            Difficulty::Normal => (3u8, 800u32),
            Difficulty::Hard | Difficulty::TwoPlayer => (5u8, 2_800u32),
        };

        let mut nodes = 0u32;
        let mut alpha = i32::MIN + 1;
        let beta = i32::MAX - 1;
        let mut scored: Vec<(i32, CheckersMove)> = Vec::with_capacity(moves.len());

        for mv in moves {
            let next = apply_move_on(&self.board, &mv);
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
            if val > alpha && diff != Difficulty::Easy {
                alpha = val;
            }
            scored.push((val, mv));
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0));
        if diff == Difficulty::Easy && scored.len() > 1 {
            let top_k = scored.len().min(3);
            let h = mix_hash((self.history.len() as u64).wrapping_mul(23) ^ 0xc4e7);
            return Some(scored[(h as usize) % top_k].1.clone());
        }
        scored.into_iter().next().map(|x| x.1)
    }
}
