//! Game 2 — Sudoku (9x9) pure-integer puzzle engine.
//!
//! Features:
//! - 3 difficulty presets (`Easy`, `Medium`, `Hard`) with verified unique valid solutions.
//! - Pencil-Mark Candidate Notes (`N`) with 3x3 mini-digits per cell + `Auto-Notes` + peer pruning.
//! - Real-time row, column, and 3x3 box conflict detection.
//! - Digit pad `1..9` + Erase, `Hint`, `Check`, and completion detection.

use crate::types::PuzzleOutcome;

pub const SUDO_SIZE: usize = 9;
pub const SUDO_CELLS: usize = 81;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SudokuDiff {
    Easy = 0,
    Medium = 1,
    Hard = 2,
}

impl SudokuDiff {
    #[cfg(test)]
    pub const ALL: [SudokuDiff; 3] = [SudokuDiff::Easy, SudokuDiff::Medium, SudokuDiff::Hard];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => SudokuDiff::Easy,
            1 => SudokuDiff::Medium,
            _ => SudokuDiff::Hard,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            SudokuDiff::Easy => "Easy",
            SudokuDiff::Medium => "Medium",
            SudokuDiff::Hard => "Hard",
        }
    }
}

pub struct SudokuPreset {
    #[allow(dead_code)]
    pub diff: SudokuDiff,
    pub givens: [u8; SUDO_CELLS],
    pub solution: [u8; SUDO_CELLS],
}

/// 3 distinct, hand-verified 9x9 Sudoku puzzles (uniqueness verified in `cargo test` via exact solver).
pub const SUDOKU_PRESETS: [SudokuPreset; 3] = [
    // Easy (40 givens)
    SudokuPreset {
        diff: SudokuDiff::Easy,
        givens: [
            5, 3, 4, 0, 7, 0, 9, 0, 2,
            6, 0, 2, 1, 9, 5, 0, 4, 0,
            0, 9, 8, 3, 0, 0, 0, 6, 7,
            8, 5, 0, 0, 6, 1, 4, 0, 3,
            4, 0, 6, 8, 0, 3, 7, 9, 1,
            7, 1, 0, 9, 2, 0, 0, 5, 6,
            0, 6, 1, 5, 0, 7, 2, 8, 0,
            2, 8, 0, 4, 1, 9, 6, 0, 5,
            3, 0, 5, 0, 8, 6, 0, 7, 9,
        ],
        solution: [
            5, 3, 4, 6, 7, 8, 9, 1, 2,
            6, 7, 2, 1, 9, 5, 3, 4, 8,
            1, 9, 8, 3, 4, 2, 5, 6, 7,
            8, 5, 9, 7, 6, 1, 4, 2, 3,
            4, 2, 6, 8, 5, 3, 7, 9, 1,
            7, 1, 3, 9, 2, 4, 8, 5, 6,
            9, 6, 1, 5, 3, 7, 2, 8, 4,
            2, 8, 7, 4, 1, 9, 6, 3, 5,
            3, 4, 5, 2, 8, 6, 1, 7, 9,
        ],
    },
    // Medium (30 givens — distinct grid)
    SudokuPreset {
        diff: SudokuDiff::Medium,
        givens: [
            0, 0, 0, 2, 6, 0, 7, 0, 1,
            6, 8, 0, 0, 7, 0, 0, 9, 0,
            1, 9, 0, 0, 0, 4, 5, 0, 0,
            8, 2, 0, 1, 0, 0, 0, 4, 0,
            0, 0, 4, 6, 0, 2, 9, 0, 0,
            0, 5, 0, 0, 0, 3, 0, 2, 8,
            0, 0, 9, 3, 0, 0, 0, 7, 4,
            0, 4, 0, 0, 5, 0, 0, 3, 6,
            7, 0, 3, 0, 1, 8, 0, 0, 0,
        ],
        solution: [
            4, 3, 5, 2, 6, 9, 7, 8, 1,
            6, 8, 2, 5, 7, 1, 4, 9, 3,
            1, 9, 7, 8, 3, 4, 5, 6, 2,
            8, 2, 6, 1, 9, 5, 3, 4, 7,
            3, 7, 4, 6, 8, 2, 9, 1, 5,
            9, 5, 1, 7, 4, 3, 6, 2, 8,
            5, 1, 9, 3, 2, 6, 8, 7, 4,
            2, 4, 8, 9, 5, 7, 1, 3, 6,
            7, 6, 3, 4, 1, 8, 2, 5, 9,
        ],
    },
    // Hard (24 givens — distinct challenging grid)
    SudokuPreset {
        diff: SudokuDiff::Hard,
        givens: [
            0, 0, 0, 6, 0, 0, 4, 0, 0,
            7, 0, 0, 0, 0, 3, 6, 0, 0,
            0, 0, 0, 0, 9, 1, 0, 8, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 5, 0, 1, 8, 0, 0, 0, 3,
            0, 0, 0, 3, 0, 6, 0, 4, 5,
            0, 4, 0, 2, 0, 0, 0, 6, 0,
            9, 0, 3, 0, 0, 0, 0, 0, 0,
            0, 2, 0, 0, 0, 0, 1, 0, 0,
        ],
        solution: [
            5, 8, 1, 6, 7, 2, 4, 3, 9,
            7, 9, 2, 8, 4, 3, 6, 5, 1,
            3, 6, 4, 5, 9, 1, 7, 8, 2,
            4, 3, 8, 9, 5, 7, 2, 1, 6,
            2, 5, 6, 1, 8, 4, 9, 7, 3,
            1, 7, 9, 3, 2, 6, 8, 4, 5,
            8, 4, 5, 2, 1, 9, 3, 6, 7,
            9, 1, 3, 7, 6, 8, 5, 2, 4,
            6, 2, 7, 4, 3, 5, 1, 9, 8,
        ],
    },
];

/// Validate a completely filled 9x9 Sudoku solution.
pub fn is_valid_complete_grid(grid: &[u8; SUDO_CELLS]) -> bool {
    const FULL_MASK: u16 = 0b11_1111_1110; // bits 1..=9
    for r in 0..9 {
        let mut rm = 0u16;
        let mut cm = 0u16;
        for c in 0..9 {
            let rv = grid[r * 9 + c];
            let cv = grid[c * 9 + r];
            if rv < 1 || rv > 9 || cv < 1 || cv > 9 {
                return false;
            }
            rm |= 1u16 << rv;
            cm |= 1u16 << cv;
        }
        if rm != FULL_MASK || cm != FULL_MASK {
            return false;
        }
    }
    for br in 0..3 {
        for bc in 0..3 {
            let mut bm = 0u16;
            for dr in 0..3 {
                for dc in 0..3 {
                    let v = grid[(br * 3 + dr) * 9 + (bc * 3 + dc)];
                    bm |= 1u16 << v;
                }
            }
            if bm != FULL_MASK {
                return false;
            }
        }
    }
    true
}

/// Bitmask of digits `1..=9` already used in the row, col, or 3x3 box of `(c, r)` (excluding `(c, r)` itself).
pub fn peer_used_mask(grid: &[u8; SUDO_CELLS], c: usize, r: usize) -> u16 {
    let mut mask = 0u16;
    for k in 0..9 {
        if k != c {
            let v = grid[r * 9 + k];
            if (1..=9).contains(&v) {
                mask |= 1u16 << v;
            }
        }
        if k != r {
            let v = grid[k * 9 + c];
            if (1..=9).contains(&v) {
                mask |= 1u16 << v;
            }
        }
    }
    let br = (r / 3) * 3;
    let bc = (c / 3) * 3;
    for dr in 0..3 {
        for dc in 0..3 {
            let rr = br + dr;
            let cc = bc + dc;
            if rr == r && cc == c {
                continue;
            }
            let v = grid[rr * 9 + cc];
            if (1..=9).contains(&v) {
                mask |= 1u16 << v;
            }
        }
    }
    mask
}

/// Pure-integer MRV backtracking solver counting up to `limit` distinct solutions.
/// Used in unit tests to guarantee every preset has strictly 1 unique solution.
#[cfg(test)]
pub fn count_solutions(initial: &[u8; SUDO_CELLS], limit: u32) -> (u32, Option<[u8; SUDO_CELLS]>) {
    fn dfs(
        grid: &mut [u8; SUDO_CELLS],
        limit: u32,
        found: &mut u32,
        first_sol: &mut Option<[u8; SUDO_CELLS]>,
    ) {
        if *found >= limit {
            return;
        }
        // Minimum Remaining Values heuristic for fast exact search
        let mut best_idx = None;
        let mut best_cands = 0u16;
        let mut best_cnt = 10u32;
        for i in 0..SUDO_CELLS {
            if grid[i] == 0 {
                let c = i % 9;
                let r = i / 9;
                let used = peer_used_mask(grid, c, r);
                let avail = (!used) & 0b11_1111_1110;
                let cnt = avail.count_ones();
                if cnt == 0 {
                    return;
                }
                if cnt < best_cnt {
                    best_cnt = cnt;
                    best_idx = Some(i);
                    best_cands = avail;
                    if cnt == 1 {
                        break;
                    }
                }
            }
        }
        let Some(idx) = best_idx else {
            *found += 1;
            if first_sol.is_none() {
                *first_sol = Some(*grid);
            }
            return;
        };
        for d in 1u8..=9 {
            if (best_cands & (1u16 << d)) != 0 {
                grid[idx] = d;
                dfs(grid, limit, found, first_sol);
                if *found >= limit {
                    grid[idx] = 0;
                    return;
                }
            }
        }
        grid[idx] = 0;
    }

    let mut work = *initial;
    let mut found = 0u32;
    let mut first = None;
    dfs(&mut work, limit, &mut found, &mut first);
    (found, first)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SudokuSnapshot {
    pub values: [u8; SUDO_CELLS],
    pub notes: [u16; SUDO_CELLS],
    pub outcome: PuzzleOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SudokuGame {
    pub diff: SudokuDiff,
    pub givens: [u8; SUDO_CELLS],
    pub solution: [u8; SUDO_CELLS],
    pub values: [u8; SUDO_CELLS],
    /// Bit `d` (`1..=9`) set means pencil-mark note for digit `d` is active in that cell.
    pub notes: [u16; SUDO_CELLS],
    pub pencil_mode: bool,
    pub outcome: PuzzleOutcome,
    pub check_wrong: [bool; SUDO_CELLS],
    pub hint_cell: Option<(usize, usize)>,
    pub moves: u32,
}

impl SudokuGame {
    pub fn new(diff: SudokuDiff) -> Self {
        let p = &SUDOKU_PRESETS[diff as usize];
        Self {
            diff,
            givens: p.givens,
            solution: p.solution,
            values: p.givens,
            notes: [0u16; SUDO_CELLS],
            pencil_mode: false,
            outcome: PuzzleOutcome::Playing,
            check_wrong: [false; SUDO_CELLS],
            hint_cell: None,
            moves: 0,
        }
    }

    pub fn snapshot(&self) -> SudokuSnapshot {
        SudokuSnapshot {
            values: self.values,
            notes: self.notes,
            outcome: self.outcome,
        }
    }

    pub fn restore(&mut self, snap: SudokuSnapshot) {
        self.values = snap.values;
        self.notes = snap.notes;
        self.outcome = snap.outcome;
        self.check_wrong = [false; SUDO_CELLS];
        self.hint_cell = None;
    }

    pub fn is_given(&self, c: usize, r: usize) -> bool {
        c < 9 && r < 9 && self.givens[r * 9 + c] != 0
    }

    pub fn value(&self, c: usize, r: usize) -> u8 {
        if c < 9 && r < 9 {
            self.values[r * 9 + c]
        } else {
            0
        }
    }

    #[cfg(test)]
    pub fn cell_notes(&self, c: usize, r: usize) -> u16 {
        if c < 9 && r < 9 {
            self.notes[r * 9 + c]
        } else {
            0
        }
    }

    /// Real-time conflict map: `true` for any cell whose digit duplicates another cell in its row, col, or 3x3 box.
    pub fn conflicts(&self) -> [bool; SUDO_CELLS] {
        let mut bad = [false; SUDO_CELLS];
        for r in 0..9 {
            for c in 0..9 {
                let idx = r * 9 + c;
                let v = self.values[idx];
                if v == 0 {
                    continue;
                }
                let used = peer_used_mask(&self.values, c, r);
                if (used & (1u16 << v)) != 0 {
                    bad[idx] = true;
                }
            }
        }
        bad
    }

    pub fn conflict_count(&self) -> u32 {
        self.conflicts().iter().filter(|&&b| b).count() as u32
    }

    /// Place a digit `1..=9` directly into `(c, r)` (clears cell's notes & prunes peer notes).
    pub fn set_digit(&mut self, c: usize, r: usize, digit: u8) -> bool {
        if c >= 9 || r >= 9 || digit < 1 || digit > 9 || self.outcome == PuzzleOutcome::Won {
            return false;
        }
        let idx = r * 9 + c;
        if self.givens[idx] != 0 {
            return false;
        }
        if self.values[idx] == digit && self.notes[idx] == 0 {
            return false;
        }
        self.values[idx] = digit;
        self.notes[idx] = 0;
        self.check_wrong[idx] = false;
        self.hint_cell = None;
        self.prune_peer_notes(c, r, digit);
        self.moves = self.moves.saturating_add(1);
        self.check_win();
        true
    }

    fn prune_peer_notes(&mut self, c: usize, r: usize, digit: u8) {
        let bit = !(1u16 << digit);
        for k in 0..9 {
            self.notes[r * 9 + k] &= bit;
            self.notes[k * 9 + c] &= bit;
        }
        let br = (r / 3) * 3;
        let bc = (c / 3) * 3;
        for dr in 0..3 {
            for dc in 0..3 {
                self.notes[(br + dr) * 9 + (bc + dc)] &= bit;
            }
        }
    }

    /// Toggle pencil-mark note for `digit` (`1..=9`) in `(c, r)`.
    pub fn toggle_note(&mut self, c: usize, r: usize, digit: u8) -> bool {
        if c >= 9 || r >= 9 || digit < 1 || digit > 9 || self.outcome == PuzzleOutcome::Won {
            return false;
        }
        let idx = r * 9 + c;
        if self.givens[idx] != 0 {
            return false;
        }
        // If a user digit is currently placed, clear it when adding a pencil note
        if self.values[idx] != 0 {
            self.values[idx] = 0;
            self.check_wrong[idx] = false;
        }
        self.notes[idx] ^= 1u16 << digit;
        self.hint_cell = None;
        self.moves = self.moves.saturating_add(1);
        true
    }

    /// Input digit respecting `pencil_mode`.
    #[cfg(test)]
    pub fn input_digit(&mut self, c: usize, r: usize, digit: u8) -> bool {
        if self.pencil_mode {
            self.toggle_note(c, r, digit)
        } else {
            self.set_digit(c, r, digit)
        }
    }

    /// Erase value and notes in a non-given cell `(c, r)`.
    pub fn erase_cell(&mut self, c: usize, r: usize) -> bool {
        if c >= 9 || r >= 9 || self.outcome == PuzzleOutcome::Won {
            return false;
        }
        let idx = r * 9 + c;
        if self.givens[idx] != 0 {
            return false;
        }
        if self.values[idx] == 0 && self.notes[idx] == 0 {
            return false;
        }
        self.values[idx] = 0;
        self.notes[idx] = 0;
        self.check_wrong[idx] = false;
        self.hint_cell = None;
        self.moves = self.moves.saturating_add(1);
        true
    }

    /// Automatically populate all valid candidate pencil notes for every empty cell.
    pub fn auto_notes(&mut self) -> u32 {
        if self.outcome == PuzzleOutcome::Won {
            return 0;
        }
        let mut filled = 0u32;
        for r in 0..9 {
            for c in 0..9 {
                let idx = r * 9 + c;
                if self.values[idx] == 0 {
                    let used = peer_used_mask(&self.values, c, r);
                    self.notes[idx] = (!used) & 0b11_1111_1110;
                    filled += 1;
                } else {
                    self.notes[idx] = 0;
                }
            }
        }
        filled
    }

    pub fn clear_all_notes(&mut self) -> bool {
        if !self.notes.iter().any(|&m| m != 0) {
            return false;
        }
        self.notes = [0u16; SUDO_CELLS];
        true
    }

    /// Check all non-given entries against the unique solution; highlight mistakes & return count.
    pub fn check_mistakes(&mut self) -> u32 {
        self.check_wrong = [false; SUDO_CELLS];
        let mut wrong = 0u32;
        for i in 0..SUDO_CELLS {
            if self.givens[i] == 0 && self.values[i] != 0 && self.values[i] != self.solution[i] {
                self.check_wrong[i] = true;
                wrong += 1;
            }
        }
        wrong
    }

    /// Fill one empty or incorrect cell with its verified unique solution digit.
    pub fn apply_hint(&mut self, pref_c: usize, pref_r: usize) -> Option<(usize, usize, u8)> {
        if self.outcome == PuzzleOutcome::Won {
            return None;
        }
        if pref_c < 9 && pref_r < 9 {
            let idx = pref_r * 9 + pref_c;
            if self.givens[idx] == 0 && self.values[idx] != self.solution[idx] {
                let d = self.solution[idx];
                self.set_digit(pref_c, pref_r, d);
                self.hint_cell = Some((pref_c, pref_r));
                return Some((pref_c, pref_r, d));
            }
        }
        for r in 0..9 {
            for c in 0..9 {
                let idx = r * 9 + c;
                if self.givens[idx] == 0 && self.values[idx] != self.solution[idx] {
                    let d = self.solution[idx];
                    self.set_digit(c, r, d);
                    self.hint_cell = Some((c, r));
                    return Some((c, r, d));
                }
            }
        }
        None
    }

    fn check_win(&mut self) {
        if is_valid_complete_grid(&self.values) {
            self.outcome = PuzzleOutcome::Won;
            self.check_wrong = [false; SUDO_CELLS];
        }
    }

    pub fn filled_count(&self) -> u32 {
        self.values.iter().filter(|&&v| v != 0).count() as u32
    }

    pub fn digit_count(&self, d: u8) -> u32 {
        self.values.iter().filter(|&&v| v == d).count() as u32
    }

    pub fn progress_pct(&self) -> u32 {
        if self.outcome == PuzzleOutcome::Won {
            return 100;
        }
        let givens_cnt = self.givens.iter().filter(|&&v| v != 0).count() as u32;
        let total_to_fill = (SUDO_CELLS as u32).saturating_sub(givens_cnt);
        if total_to_fill == 0 {
            return 100;
        }
        let user_correct = (0..SUDO_CELLS)
            .filter(|&i| self.givens[i] == 0 && self.values[i] != 0)
            .count() as u32;
        (user_correct * 100) / total_to_fill
    }

    pub fn reset(&mut self) {
        self.values = self.givens;
        self.notes = [0u16; SUDO_CELLS];
        self.check_wrong = [false; SUDO_CELLS];
        self.hint_cell = None;
        self.outcome = PuzzleOutcome::Playing;
        self.moves = 0;
    }
}
