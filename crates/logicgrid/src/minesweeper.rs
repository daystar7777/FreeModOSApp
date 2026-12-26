//! Game 3 — Minesweeper Pro (12x10) pure-integer puzzle engine.
//!
//! Features:
//! - 3 mine densities (`15`, `20`, `26` mines).
//! - Guaranteed Safe First-Click (generates minefield avoiding first clicked cell & its 8 neighbors!).
//! - Iterative BFS flood-reveal of zero-adjacent regions (zero recursion stack risk).
//! - RMB Flag (`F`), Chording (click satisfied number cell to open remaining unflagged neighbors).
//! - Mine counter, clear %, Hint, Check Flags, and Win/Loss detection.

use alloc::vec::Vec;

use crate::types::PuzzleOutcome;

pub const MINE_COLS: usize = 12;
pub const MINE_ROWS: usize = 10;
pub const MINE_CELLS: usize = MINE_COLS * MINE_ROWS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MineDensity {
    Mines15 = 0,
    Mines20 = 1,
    Mines26 = 2,
}

impl MineDensity {
    #[cfg(test)]
    pub const ALL: [MineDensity; 3] = [
        MineDensity::Mines15,
        MineDensity::Mines20,
        MineDensity::Mines26,
    ];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => MineDensity::Mines15,
            1 => MineDensity::Mines20,
            _ => MineDensity::Mines26,
        }
    }

    pub const fn count(self) -> usize {
        match self {
            MineDensity::Mines15 => 15,
            MineDensity::Mines20 => 20,
            MineDensity::Mines26 => 26,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            MineDensity::Mines15 => "15 Mines",
            MineDensity::Mines20 => "20 Mines",
            MineDensity::Mines26 => "26 Mines",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellCover {
    Hidden = 0,
    Revealed = 1,
    Flagged = 2,
}

impl CellCover {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => CellCover::Revealed,
            2 => CellCover::Flagged,
            _ => CellCover::Hidden,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinesweeperSnapshot {
    pub mines_placed: bool,
    pub mines: [bool; MINE_CELLS],
    pub adjacent: [u8; MINE_CELLS],
    pub cover: [CellCover; MINE_CELLS],
    pub outcome: PuzzleOutcome,
    pub exploded_cell: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinesweeperGame {
    pub density: MineDensity,
    pub mines_placed: bool,
    pub mines: [bool; MINE_CELLS],
    pub adjacent: [u8; MINE_CELLS],
    pub cover: [CellCover; MINE_CELLS],
    pub flag_mode: bool,
    pub outcome: PuzzleOutcome,
    pub exploded_cell: Option<(usize, usize)>,
    pub bad_flags: [bool; MINE_CELLS],
    pub hint_cell: Option<(usize, usize)>,
    pub seed: u64,
    pub moves: u32,
}

impl MinesweeperGame {
    pub fn new(density: MineDensity, seed: u64) -> Self {
        let s = if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed };
        Self {
            density,
            mines_placed: false,
            mines: [false; MINE_CELLS],
            adjacent: [0u8; MINE_CELLS],
            cover: [CellCover::Hidden; MINE_CELLS],
            flag_mode: false,
            outcome: PuzzleOutcome::Playing,
            exploded_cell: None,
            bad_flags: [false; MINE_CELLS],
            hint_cell: None,
            seed: s,
            moves: 0,
        }
    }

    pub fn snapshot(&self) -> MinesweeperSnapshot {
        MinesweeperSnapshot {
            mines_placed: self.mines_placed,
            mines: self.mines,
            adjacent: self.adjacent,
            cover: self.cover,
            outcome: self.outcome,
            exploded_cell: self.exploded_cell,
        }
    }

    pub fn restore(&mut self, snap: MinesweeperSnapshot) {
        self.mines_placed = snap.mines_placed;
        self.mines = snap.mines;
        self.adjacent = snap.adjacent;
        self.cover = snap.cover;
        self.outcome = snap.outcome;
        self.exploded_cell = snap.exploded_cell;
        self.bad_flags = [false; MINE_CELLS];
        self.hint_cell = None;
    }

    pub fn mine_count(&self) -> usize {
        if self.mines_placed {
            self.mines.iter().filter(|&&m| m).count()
        } else {
            self.density.count()
        }
    }

    pub fn flag_count(&self) -> usize {
        self.cover
            .iter()
            .filter(|&&c| c == CellCover::Flagged)
            .count()
    }

    pub fn remaining_mines(&self) -> i32 {
        (self.mine_count() as i32) - (self.flag_count() as i32)
    }

    pub fn revealed_safe_count(&self) -> usize {
        (0..MINE_CELLS)
            .filter(|&i| self.cover[i] == CellCover::Revealed && !self.mines[i])
            .count()
    }

    pub fn clear_pct(&self) -> u32 {
        let total_safe = MINE_CELLS.saturating_sub(self.mine_count());
        if total_safe == 0 {
            return 100;
        }
        ((self.revealed_safe_count() * 100) / total_safe) as u32
    }

    #[inline]
    pub fn idx(c: usize, r: usize) -> usize {
        r * MINE_COLS + c
    }

    pub fn neighbors(c: usize, r: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::with_capacity(8);
        for dr in -1i32..=1 {
            for dc in -1i32..=1 {
                if dr == 0 && dc == 0 {
                    continue;
                }
                let nc = c as i32 + dc;
                let nr = r as i32 + dr;
                if nc >= 0 && nc < MINE_COLS as i32 && nr >= 0 && nr < MINE_ROWS as i32 {
                    out.push((nc as usize, nr as usize));
                }
            }
        }
        out
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.seed;
        if x == 0 {
            x = 0xD1B5_4A32_D192_ED03;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        x
    }

    /// Generate minefield guaranteeing `(safe_c, safe_r)` and all its 8 neighbors have ZERO mines.
    pub fn generate_around(&mut self, safe_c: usize, safe_r: usize) {
        self.mines = [false; MINE_CELLS];
        self.adjacent = [0u8; MINE_CELLS];

        // Collect all eligible indices outside the 3x3 safe zone
        let mut pool: Vec<usize> = Vec::with_capacity(MINE_CELLS);
        for r in 0..MINE_ROWS {
            for c in 0..MINE_COLS {
                let dc = c.abs_diff(safe_c);
                let dr = r.abs_diff(safe_r);
                if dc <= 1 && dr <= 1 {
                    continue;
                }
                pool.push(Self::idx(c, r));
            }
        }

        // Mix click coordinate into seed so first-click placement varies cleanly
        self.seed ^= ((safe_r as u64 + 1) << 24) ^ ((safe_c as u64 + 1) << 8) ^ 0xA5A5_5A5A;
        let want = self.density.count().min(pool.len());

        // Partial Fisher-Yates shuffle (pure integer)
        for i in 0..want {
            let rem = pool.len() - i;
            let pick = i + (self.next_rand() as usize % rem);
            pool.swap(i, pick);
            self.mines[pool[i]] = true;
        }

        self.recompute_adjacent();
        self.mines_placed = true;
    }

    pub fn recompute_adjacent(&mut self) {
        self.adjacent = [0u8; MINE_CELLS];
        for r in 0..MINE_ROWS {
            for c in 0..MINE_COLS {
                let idx = Self::idx(c, r);
                if self.mines[idx] {
                    continue;
                }
                let mut cnt = 0u8;
                for (nc, nr) in Self::neighbors(c, r) {
                    if self.mines[Self::idx(nc, nr)] {
                        cnt += 1;
                    }
                }
                self.adjacent[idx] = cnt;
            }
        }
    }

    /// Reveal `(c, r)`. If already revealed and numbered, attempts Chording!
    /// Returns true if board state mutated.
    pub fn reveal(&mut self, c: usize, r: usize) -> bool {
        if c >= MINE_COLS || r >= MINE_ROWS || self.outcome.is_finished() {
            return false;
        }
        let idx = Self::idx(c, r);
        if self.cover[idx] == CellCover::Flagged {
            return false;
        }
        if self.cover[idx] == CellCover::Revealed {
            return self.chord(c, r);
        }

        if !self.mines_placed {
            self.generate_around(c, r);
        }

        self.bad_flags = [false; MINE_CELLS];
        self.hint_cell = None;
        self.moves = self.moves.saturating_add(1);

        if self.mines[idx] {
            self.trigger_loss(c, r);
            return true;
        }

        self.flood_reveal_bfs(c, r);
        self.check_win();
        true
    }

    /// Iterative BFS flood-reveal starting from a guaranteed non-mine cell `(start_c, start_r)`.
    fn flood_reveal_bfs(&mut self, start_c: usize, start_r: usize) {
        let mut queue: Vec<(usize, usize)> = Vec::with_capacity(MINE_CELLS);
        let start_idx = Self::idx(start_c, start_r);
        if self.cover[start_idx] == CellCover::Revealed || self.cover[start_idx] == CellCover::Flagged {
            return;
        }
        self.cover[start_idx] = CellCover::Revealed;
        queue.push((start_c, start_r));

        let mut head = 0usize;
        while head < queue.len() {
            let (cc, cr) = queue[head];
            head += 1;
            let cur_idx = Self::idx(cc, cr);
            if self.adjacent[cur_idx] != 0 {
                continue;
            }
            for (nc, nr) in Self::neighbors(cc, cr) {
                let nidx = Self::idx(nc, nr);
                if self.cover[nidx] == CellCover::Hidden && !self.mines[nidx] {
                    self.cover[nidx] = CellCover::Revealed;
                    queue.push((nc, nr));
                }
            }
        }
    }

    /// Toggle Flag (`F` / RMB) on an unrevealed cell.
    pub fn toggle_flag(&mut self, c: usize, r: usize) -> bool {
        if c >= MINE_COLS || r >= MINE_ROWS || self.outcome.is_finished() {
            return false;
        }
        let idx = Self::idx(c, r);
        match self.cover[idx] {
            CellCover::Hidden => {
                self.cover[idx] = CellCover::Flagged;
                self.bad_flags[idx] = false;
                self.hint_cell = None;
                self.moves = self.moves.saturating_add(1);
                true
            }
            CellCover::Flagged => {
                self.cover[idx] = CellCover::Hidden;
                self.bad_flags[idx] = false;
                self.hint_cell = None;
                self.moves = self.moves.saturating_add(1);
                true
            }
            CellCover::Revealed => false,
        }
    }

    /// Chording: on a revealed numbered cell whose adjacent flags == its number,
    /// open all remaining hidden unflagged neighbors!
    pub fn chord(&mut self, c: usize, r: usize) -> bool {
        if c >= MINE_COLS || r >= MINE_ROWS || self.outcome.is_finished() || !self.mines_placed {
            return false;
        }
        let idx = Self::idx(c, r);
        if self.cover[idx] != CellCover::Revealed {
            return false;
        }
        let needed = self.adjacent[idx];
        if needed == 0 {
            return false;
        }
        let nbrs = Self::neighbors(c, r);
        let flagged = nbrs
            .iter()
            .filter(|&&(nc, nr)| self.cover[Self::idx(nc, nr)] == CellCover::Flagged)
            .count() as u8;
        if flagged != needed {
            return false;
        }

        let mut opened_any = false;
        let mut hit_mine: Option<(usize, usize)> = None;
        for &(nc, nr) in &nbrs {
            let nidx = Self::idx(nc, nr);
            if self.cover[nidx] == CellCover::Hidden {
                opened_any = true;
                if self.mines[nidx] {
                    if hit_mine.is_none() {
                        hit_mine = Some((nc, nr));
                    }
                } else {
                    self.flood_reveal_bfs(nc, nr);
                }
            }
        }
        if !opened_any {
            return false;
        }
        self.bad_flags = [false; MINE_CELLS];
        self.hint_cell = None;
        self.moves = self.moves.saturating_add(1);
        if let Some((mc, mr)) = hit_mine {
            self.trigger_loss(mc, mr);
        } else {
            self.check_win();
        }
        true
    }

    fn trigger_loss(&mut self, c: usize, r: usize) {
        self.outcome = PuzzleOutcome::Lost;
        self.exploded_cell = Some((c, r));
        // Reveal all unflagged mines so player sees the full minefield
        for i in 0..MINE_CELLS {
            if self.mines[i] && self.cover[i] != CellCover::Flagged {
                self.cover[i] = CellCover::Revealed;
            }
            if !self.mines[i] && self.cover[i] == CellCover::Flagged {
                self.bad_flags[i] = true;
            }
        }
    }

    fn check_win(&mut self) {
        if !self.mines_placed || self.outcome == PuzzleOutcome::Lost {
            return;
        }
        let total_safe = MINE_CELLS.saturating_sub(self.mine_count());
        if self.revealed_safe_count() >= total_safe {
            self.outcome = PuzzleOutcome::Won;
            // Auto-flag all mines on victory
            for i in 0..MINE_CELLS {
                if self.mines[i] {
                    self.cover[i] = CellCover::Flagged;
                }
            }
        }
    }

    /// Check currently placed flags without revealing hidden mines; returns `(correct_flags, wrong_flags)`.
    pub fn check_flags(&mut self) -> (u32, u32) {
        self.bad_flags = [false; MINE_CELLS];
        if !self.mines_placed {
            return (0, 0);
        }
        let mut ok = 0u32;
        let mut wrong = 0u32;
        for i in 0..MINE_CELLS {
            if self.cover[i] == CellCover::Flagged {
                if self.mines[i] {
                    ok += 1;
                } else {
                    self.bad_flags[i] = true;
                    wrong += 1;
                }
            }
        }
        (ok, wrong)
    }

    /// Reveal a safe cell as a hint (preferring frontier cells adjacent to already-revealed cells).
    pub fn apply_hint(&mut self) -> Option<(usize, usize)> {
        if self.outcome.is_finished() {
            return None;
        }
        if !self.mines_placed {
            let (sc, sr) = (5, 4);
            self.reveal(sc, sr);
            self.hint_cell = Some((sc, sr));
            return Some((sc, sr));
        }
        // Prefer an unrevealed safe cell adjacent to a revealed numbered cell
        for r in 0..MINE_ROWS {
            for c in 0..MINE_COLS {
                let idx = Self::idx(c, r);
                if self.cover[idx] == CellCover::Hidden && !self.mines[idx] {
                    let touches_revealed = Self::neighbors(c, r)
                        .iter()
                        .any(|&(nc, nr)| self.cover[Self::idx(nc, nr)] == CellCover::Revealed);
                    if touches_revealed {
                        self.reveal(c, r);
                        self.hint_cell = Some((c, r));
                        return Some((c, r));
                    }
                }
            }
        }
        // Fallback: any unrevealed safe cell (including removing a wrong flag on a safe cell)
        for r in 0..MINE_ROWS {
            for c in 0..MINE_COLS {
                let idx = Self::idx(c, r);
                if self.cover[idx] != CellCover::Revealed && !self.mines[idx] {
                    self.cover[idx] = CellCover::Hidden;
                    self.reveal(c, r);
                    self.hint_cell = Some((c, r));
                    return Some((c, r));
                }
            }
        }
        None
    }

    pub fn reset(&mut self, next_seed: u64) {
        let s = if next_seed == 0 {
            self.seed.wrapping_add(0x517C_C1B7_2722_0A95)
        } else {
            next_seed
        };
        *self = Self::new(self.density, s);
    }
}
