//! Game 1 — Nonogram / Picross (10x10) pure-integer puzzle engine.
//!
//! Features:
//! - 6 hand-crafted 10x10 pixel-art puzzles (`Rocket`, `Heart`, `Cat`, `Crown`, `Anchor`, `Mushroom`)
//!   with victory pixel-art RGB color reveal.
//! - Custom Nonogram Mode (toggle Edit Solution -> Play your own puzzle).
//! - Exact automatic row/column run-length clue generator & real-time clue satisfaction matching.
//! - Half-solved "Pixel Rocket" showcase state on launch.
//! - LMB fill / RMB `X` mark, Hint, Check Mistakes, and completion detection.

use alloc::{string::String, vec::Vec};

use crate::types::PuzzleOutcome;

pub const NONO_SIZE: usize = 10;
pub const NONO_CELLS: usize = NONO_SIZE * NONO_SIZE;
pub const NONO_PUZZLE_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum NonoCell {
    Empty = 0,
    Filled = 1,
    Cross = 2,
}

impl NonoCell {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => NonoCell::Filled,
            2 => NonoCell::Cross,
            _ => NonoCell::Empty,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClueRun {
    pub len: u8,
    pub satisfied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineClueStatus {
    pub runs: Vec<ClueRun>,
    pub line_satisfied: bool,
    pub over_filled: bool,
}

pub struct NonoPreset {
    pub short_name: &'static str,
    pub title: &'static str,
    /// 10 strings of 10 ASCII chars: '.' = empty, any other letter maps to a victory reveal RGB color.
    pub art: [&'static str; NONO_SIZE],
}

pub const NONO_PRESETS: [NonoPreset; NONO_PUZZLE_COUNT] = [
    NonoPreset {
        short_name: "Rocket",
        title: "Pixel Rocket",
        art: [
            "....RR....",
            "...RRRR...",
            "..WWWWWW..",
            "..WW..WW..",
            "..WW..WW..",
            "..WBBBBW..",
            ".BWWWWWWB.",
            "BB.GGGG.BB",
            "B...GG...B",
            "...OYYO...",
        ],
    },
    NonoPreset {
        short_name: "Heart",
        title: "Ruby Heart",
        art: [
            ".RR....RR.",
            "RRRR..RRRR",
            "RP.RRRRRRR",
            "RP.RRRRRRR",
            "RRRRRRRRRR",
            ".RRRRRRRR.",
            ".RRRRRRDD.",
            "..RRRRDD..",
            "...RRDD...",
            "....DD....",
        ],
    },
    NonoPreset {
        short_name: "Cat",
        title: "Night Cat",
        art: [
            "NN......NN",
            "NPN....NPN",
            "NNNNNNNNNN",
            "NNNNNNNNNN",
            "NN.NNNN.NN",
            "NNNNPPNNNN",
            ".NNN..NNN.",
            "..NNNNNN..",
            ".CBBBBBBC.",
            ".NN.NN.NN.",
        ],
    },
    NonoPreset {
        short_name: "Crown",
        title: "Royal Crown",
        art: [
            "....YY....",
            "Y...YY...Y",
            "YY.YYYY.YY",
            "YYYYYYYYYY",
            "YY.YRRYY.Y",
            "YYYYYYYYYY",
            ".YYYYYYYY.",
            ".Y.BYYB.Y.",
            ".OOOOOOOO.",
            "..OOOOOO..",
        ],
    },
    NonoPreset {
        short_name: "Anchor",
        title: "Sea Anchor",
        art: [
            "....CC....",
            "...C..C...",
            "....CC....",
            "..CCCCCC..",
            "....SS....",
            "....SS....",
            "SS..SS..SS",
            "SS..SS..SS",
            ".SSSSSSSS.",
            "...BBBB...",
        ],
    },
    NonoPreset {
        short_name: "Shroom",
        title: "Pixel Shroom",
        art: [
            "...RRRR...",
            "..RRRRRR..",
            ".RR.RR.RR.",
            "RRRRRRRRRR",
            "R.RRRRRR.R",
            "RRRRRRRRRR",
            "...WWWW...",
            "...W.WW...",
            "...WWWW...",
            "..WWWWWW..",
        ],
    },
];

/// Map a pixel-art color legend character to a vivid 0x00RRGGBB color for victory reveal.
pub const fn art_char_color(ch: u8) -> u32 {
    match ch {
        b'R' => 0xEF4444, // Vivid crimson / coral red
        b'P' => 0xF472B6, // Highlight pink
        b'D' => 0xBE123C, // Deep ruby shade
        b'W' => 0xE2E8F0, // Crisp hull silver-white
        b'B' => 0x38BDF8, // Electric sky cobalt
        b'C' => 0x22D3EE, // Bright cyan steel
        b'G' => 0x94A3B8, // Gunmetal engine slate
        b'O' => 0xF97316, // Thruster orange / amber gold
        b'Y' => 0xFACC15, // Sun yellow / gold
        b'N' => 0x818CF8, // Midnight indigo cat
        b'S' => 0x60A5FA, // Maritime steel blue
        _ => 0x38BDF8,
    }
}

/// Extract the binary solution grid and victory RGB color grid for preset `idx`.
pub fn preset_solution_and_colors(idx: usize) -> ([bool; NONO_CELLS], [u32; NONO_CELLS]) {
    let p = &NONO_PRESETS[idx % NONO_PUZZLE_COUNT];
    let mut sol = [false; NONO_CELLS];
    let mut colors = [0x38BDF8u32; NONO_CELLS];
    for (r, row_str) in p.art.iter().enumerate() {
        let bytes = row_str.as_bytes();
        for c in 0..NONO_SIZE {
            let b = bytes.get(c).copied().unwrap_or(b'.');
            let i = r * NONO_SIZE + c;
            if b != b'.' {
                sol[i] = true;
                colors[i] = art_char_color(b);
            }
        }
    }
    (sol, colors)
}

/// Compute exact run-length clues for a 10-cell boolean line. Empty line returns `[0]`.
pub fn compute_line_clues(line: &[bool; NONO_SIZE]) -> Vec<u8> {
    let mut runs = Vec::new();
    let mut cur = 0u8;
    for &cell in line {
        if cell {
            cur += 1;
        } else if cur > 0 {
            runs.push(cur);
            cur = 0;
        }
    }
    if cur > 0 {
        runs.push(cur);
    }
    if runs.is_empty() {
        runs.push(0);
    }
    runs
}

/// Evaluate real-time clue satisfaction for a 10-cell player line against its target clues.
///
/// Rules:
/// - If the player's filled runs exactly match `target_clues`, all runs are marked satisfied
///   and `line_satisfied = true`.
/// - Otherwise, we match anchored runs from the start (prefix) and from the end (suffix)
///   provided each matched run is delimited by the board edge or an explicit `Cross` (`×`) mark,
///   giving responsive Picross feedback as the player solves parts of a line.
pub fn evaluate_line_clues(
    target_clues: &[u8],
    player_line: &[NonoCell; NONO_SIZE],
) -> LineClueStatus {
    let mut filled_bool = [false; NONO_SIZE];
    for i in 0..NONO_SIZE {
        filled_bool[i] = player_line[i] == NonoCell::Filled;
    }
    let player_runs = compute_line_clues(&filled_bool);
    let target_total: usize = target_clues.iter().map(|&x| x as usize).sum();
    let player_total: usize = filled_bool.iter().filter(|&&b| b).count();

    if player_runs.as_slice() == target_clues {
        let runs = target_clues
            .iter()
            .map(|&len| ClueRun {
                len,
                satisfied: true,
            })
            .collect();
        return LineClueStatus {
            runs,
            line_satisfied: true,
            over_filled: false,
        };
    }

    let mut runs: Vec<ClueRun> = target_clues
        .iter()
        .map(|&len| ClueRun {
            len,
            satisfied: false,
        })
        .collect();

    if target_clues == [0] {
        // An all-empty target line is satisfied if player hasn't filled anything (already caught above).
        return LineClueStatus {
            runs,
            line_satisfied: false,
            over_filled: player_total > 0,
        };
    }

    // Prefix scan: walk from index 0 while cells are Cross or bounded Filled runs matching clues.
    let mut ci = 0usize;
    let mut idx = 0usize;
    while idx < NONO_SIZE && ci < runs.len() {
        match player_line[idx] {
            NonoCell::Cross => idx += 1,
            NonoCell::Empty => break,
            NonoCell::Filled => {
                let start = idx;
                while idx < NONO_SIZE && player_line[idx] == NonoCell::Filled {
                    idx += 1;
                }
                let run_len = (idx - start) as u8;
                let bounded_right = idx == NONO_SIZE || player_line[idx] == NonoCell::Cross;
                if bounded_right && run_len == runs[ci].len {
                    runs[ci].satisfied = true;
                    ci += 1;
                } else {
                    break;
                }
            }
        }
    }

    // Suffix scan: walk from index NONO_SIZE-1 backward for unsatisfied clues.
    let mut rci = runs.len();
    let mut ridx = NONO_SIZE;
    while ridx > 0 && rci > ci {
        match player_line[ridx - 1] {
            NonoCell::Cross => ridx -= 1,
            NonoCell::Empty => break,
            NonoCell::Filled => {
                let end = ridx;
                while ridx > 0 && player_line[ridx - 1] == NonoCell::Filled {
                    ridx -= 1;
                }
                let run_len = (end - ridx) as u8;
                let bounded_left = ridx == 0 || player_line[ridx - 1] == NonoCell::Cross;
                if bounded_left && run_len == runs[rci - 1].len {
                    runs[rci - 1].satisfied = true;
                    rci -= 1;
                } else {
                    break;
                }
            }
        }
    }

    let max_target = target_clues.iter().copied().max().unwrap_or(0);
    let max_player = player_runs.iter().copied().max().unwrap_or(0);
    let over_filled = player_total > target_total || max_player > max_target;

    LineClueStatus {
        runs,
        line_satisfied: false,
        over_filled,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonogramSnapshot {
    pub grid: [NonoCell; NONO_CELLS],
    pub solution: [bool; NONO_CELLS],
    pub custom_mode: bool,
    pub editing_solution: bool,
    pub outcome: PuzzleOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonogramGame {
    pub puzzle_idx: usize,
    pub custom_mode: bool,
    pub editing_solution: bool,
    pub solution: [bool; NONO_CELLS],
    pub colors: [u32; NONO_CELLS],
    pub grid: [NonoCell; NONO_CELLS],
    pub mark_x_mode: bool,
    pub outcome: PuzzleOutcome,
    pub mistakes: [bool; NONO_CELLS],
    pub hint_cell: Option<(usize, usize)>,
    pub moves: u32,
}

impl NonogramGame {
    /// Initialize with the signature half-solved "Pixel Rocket" showcase!
    pub fn new_showcase() -> Self {
        let mut g = Self::new_preset(0);
        // Apply a crisp, 100%-mistake-free half-solved Rocket showcase (~58% solved)
        // Rows 0, 1, 2, 5 are completely solved (with X marks); cols 0, 1, 2 completely solved.
        let showcase_rows: [&str; NONO_SIZE] = [
            "xxxx##xxxx",
            "xxx####xxx",
            "xx######xx",
            "xx##xx....",
            "xx##xx....",
            "xx######xx",
            "x####.....",
            "##x.......",
            "#x........",
            "..........",
        ];
        for (r, line) in showcase_rows.iter().enumerate() {
            for (c, b) in line.bytes().enumerate() {
                let cell = match b {
                    b'#' => NonoCell::Filled,
                    b'x' => NonoCell::Cross,
                    _ => NonoCell::Empty,
                };
                g.grid[r * NONO_SIZE + c] = cell;
            }
        }
        g.outcome = PuzzleOutcome::Playing;
        g.moves = 0;
        g
    }

    pub fn new_preset(idx: usize) -> Self {
        let pid = idx % NONO_PUZZLE_COUNT;
        let (solution, colors) = preset_solution_and_colors(pid);
        Self {
            puzzle_idx: pid,
            custom_mode: false,
            editing_solution: false,
            solution,
            colors,
            grid: [NonoCell::Empty; NONO_CELLS],
            mark_x_mode: false,
            outcome: PuzzleOutcome::Playing,
            mistakes: [false; NONO_CELLS],
            hint_cell: None,
            moves: 0,
        }
    }

    pub fn snapshot(&self) -> NonogramSnapshot {
        NonogramSnapshot {
            grid: self.grid,
            solution: self.solution,
            custom_mode: self.custom_mode,
            editing_solution: self.editing_solution,
            outcome: self.outcome,
        }
    }

    pub fn restore(&mut self, snap: NonogramSnapshot) {
        self.grid = snap.grid;
        self.solution = snap.solution;
        self.custom_mode = snap.custom_mode;
        self.editing_solution = snap.editing_solution;
        self.outcome = snap.outcome;
        self.mistakes = [false; NONO_CELLS];
        self.hint_cell = None;
    }

    pub fn title(&self) -> String {
        if self.custom_mode {
            if self.editing_solution {
                String::from("Custom Editor (Draw Solution)")
            } else {
                String::from("Custom Nonogram")
            }
        } else {
            String::from(NONO_PRESETS[self.puzzle_idx % NONO_PUZZLE_COUNT].title)
        }
    }

    #[cfg(test)]
    pub fn get(&self, c: usize, r: usize) -> NonoCell {
        if c < NONO_SIZE && r < NONO_SIZE {
            self.grid[r * NONO_SIZE + c]
        } else {
            NonoCell::Empty
        }
    }

    #[cfg(test)]
    pub fn target(&self, c: usize, r: usize) -> bool {
        if c < NONO_SIZE && r < NONO_SIZE {
            self.solution[r * NONO_SIZE + c]
        } else {
            false
        }
    }

    pub fn row_clues(&self, r: usize) -> Vec<u8> {
        let mut line = [false; NONO_SIZE];
        for c in 0..NONO_SIZE {
            line[c] = self.solution[r * NONO_SIZE + c];
        }
        compute_line_clues(&line)
    }

    pub fn col_clues(&self, c: usize) -> Vec<u8> {
        let mut line = [false; NONO_SIZE];
        for r in 0..NONO_SIZE {
            line[r] = self.solution[r * NONO_SIZE + c];
        }
        compute_line_clues(&line)
    }

    pub fn row_status(&self, r: usize) -> LineClueStatus {
        let clues = self.row_clues(r);
        let mut line = [NonoCell::Empty; NONO_SIZE];
        for c in 0..NONO_SIZE {
            line[c] = if self.editing_solution {
                if self.solution[r * NONO_SIZE + c] {
                    NonoCell::Filled
                } else {
                    NonoCell::Empty
                }
            } else {
                self.grid[r * NONO_SIZE + c]
            };
        }
        evaluate_line_clues(&clues, &line)
    }

    pub fn col_status(&self, c: usize) -> LineClueStatus {
        let clues = self.col_clues(c);
        let mut line = [NonoCell::Empty; NONO_SIZE];
        for r in 0..NONO_SIZE {
            line[r] = if self.editing_solution {
                if self.solution[r * NONO_SIZE + c] {
                    NonoCell::Filled
                } else {
                    NonoCell::Empty
                }
            } else {
                self.grid[r * NONO_SIZE + c]
            };
        }
        evaluate_line_clues(&clues, &line)
    }

    /// Toggle Custom Nonogram Edit Solution mode <-> Play your custom puzzle!
    pub fn toggle_custom_edit(&mut self) -> &'static str {
        self.mistakes = [false; NONO_CELLS];
        self.hint_cell = None;
        if !self.editing_solution {
            // Enter Edit Solution mode. If coming from a preset, keep current pattern as editable template
            // or start fresh if user prefers — keeping current solution lets user tweak OR clear it!
            // If coming from a preset, let's give a clean diamond starter if solution was untouched, or copy current!
            // Actually copying current solution (or starting a custom pattern) is immediately intuitive:
            // let's start Custom Edit with a clean 10x10 canvas only if not already in custom_mode,
            // wait: if someone toggles Custom Edit -> draws cells -> toggles back to Play, starting blank on first entry is cleanest!
            if !self.custom_mode {
                self.solution = [false; NONO_CELLS];
                self.colors = [0x38BDF8; NONO_CELLS];
            }
            self.custom_mode = true;
            self.editing_solution = true;
            self.outcome = PuzzleOutcome::Playing;
            "Custom Edit ON: Click cells to paint your target solution, then toggle off to play!"
        } else {
            // Switch from Edit Solution to Play Custom Puzzle
            if !self.solution.iter().any(|&b| b) {
                // Ensure custom puzzle has at least a small default cross if user left it completely blank
                for i in 3..7 {
                    self.solution[4 * NONO_SIZE + i] = true;
                    self.solution[i * NONO_SIZE + 4] = true;
                }
            }
            self.editing_solution = false;
            self.grid = [NonoCell::Empty; NONO_CELLS];
            self.outcome = PuzzleOutcome::Playing;
            self.moves = 0;
            "Playing your Custom 10x10 Nonogram! Clues updated from your design."
        }
    }

    /// Set a cell explicitly (returns true if state changed).
    pub fn set_cell(&mut self, c: usize, r: usize, val: NonoCell) -> bool {
        if c >= NONO_SIZE || r >= NONO_SIZE {
            return false;
        }
        let idx = r * NONO_SIZE + c;
        if self.editing_solution {
            let want = val == NonoCell::Filled;
            if self.solution[idx] == want {
                return false;
            }
            self.solution[idx] = want;
            self.colors[idx] = 0x38BDF8;
            return true;
        }
        if self.outcome == PuzzleOutcome::Won {
            return false;
        }
        if self.grid[idx] == val {
            return false;
        }
        self.grid[idx] = val;
        self.mistakes[idx] = false;
        self.hint_cell = None;
        self.moves = self.moves.saturating_add(1);
        self.check_win();
        true
    }

    /// Toggle cell as Fill (LMB) or Cross (RMB). Returns `(changed, new_state)`.
    pub fn toggle_cell(&mut self, c: usize, r: usize, is_cross_action: bool) -> (bool, NonoCell) {
        if c >= NONO_SIZE || r >= NONO_SIZE {
            return (false, NonoCell::Empty);
        }
        let idx = r * NONO_SIZE + c;
        if self.editing_solution {
            let next_b = if is_cross_action { false } else { !self.solution[idx] };
            let next_c = if next_b { NonoCell::Filled } else { NonoCell::Empty };
            let changed = self.set_cell(c, r, next_c);
            return (changed, next_c);
        }
        let cur = self.grid[idx];
        let next = if is_cross_action {
            if cur == NonoCell::Cross {
                NonoCell::Empty
            } else {
                NonoCell::Cross
            }
        } else if cur == NonoCell::Filled {
            NonoCell::Empty
        } else {
            NonoCell::Filled
        };
        let changed = self.set_cell(c, r, next);
        (changed, next)
    }

    /// Verify if all 10 rows and all 10 columns satisfy their target run-length clues!
    pub fn is_solved(&self) -> bool {
        if self.editing_solution {
            return false;
        }
        for r in 0..NONO_SIZE {
            if !self.row_status(r).line_satisfied {
                return false;
            }
        }
        for c in 0..NONO_SIZE {
            if !self.col_status(c).line_satisfied {
                return false;
            }
        }
        true
    }

    fn check_win(&mut self) {
        if self.is_solved() {
            self.outcome = PuzzleOutcome::Won;
            self.mistakes = [false; NONO_CELLS];
        }
    }

    /// Integer completion percentage `0..=100` (pure integer).
    pub fn progress_pct(&self) -> u32 {
        if self.editing_solution {
            let cnt = self.solution.iter().filter(|&&b| b).count() as u32;
            return cnt; // out of 100 cells
        }
        if self.outcome == PuzzleOutcome::Won {
            return 100;
        }
        let total = self.solution.iter().filter(|&&b| b).count() as u32;
        if total == 0 {
            return 0;
        }
        let mut correct = 0u32;
        for i in 0..NONO_CELLS {
            if self.solution[i] && self.grid[i] == NonoCell::Filled {
                correct += 1;
            }
        }
        (correct * 100) / total
    }

    pub fn filled_counts(&self) -> (u32, u32) {
        let total = self.solution.iter().filter(|&&b| b).count() as u32;
        let filled = self
            .grid
            .iter()
            .filter(|&&c| c == NonoCell::Filled)
            .count() as u32;
        (filled, total)
    }

    /// Highlight any mistakes against the solution and return the total mistake count.
    pub fn check_mistakes(&mut self) -> u32 {
        self.mistakes = [false; NONO_CELLS];
        if self.editing_solution {
            return 0;
        }
        let mut count = 0u32;
        for i in 0..NONO_CELLS {
            let wrong_fill = self.grid[i] == NonoCell::Filled && !self.solution[i];
            let wrong_cross = self.grid[i] == NonoCell::Cross && self.solution[i];
            if wrong_fill || wrong_cross {
                self.mistakes[i] = true;
                count += 1;
            }
        }
        count
    }

    pub fn active_mistake_count(&self) -> u32 {
        self.mistakes.iter().filter(|&&m| m).count() as u32
    }

    /// Reveal one guaranteed unrevealed/incorrect cell. Returns `Some((c, r, revealed_cell))`.
    pub fn apply_hint(&mut self, pref_c: usize, pref_r: usize) -> Option<(usize, usize, NonoCell)> {
        if self.editing_solution || self.outcome == PuzzleOutcome::Won {
            return None;
        }
        // 1. Prefer fixing the cursor cell if it is wrong or an unrevealed solution pixel.
        if pref_c < NONO_SIZE && pref_r < NONO_SIZE {
            let idx = pref_r * NONO_SIZE + pref_c;
            let want = if self.solution[idx] {
                NonoCell::Filled
            } else {
                NonoCell::Cross
            };
            if (self.solution[idx] && self.grid[idx] != NonoCell::Filled)
                || (!self.solution[idx] && self.grid[idx] == NonoCell::Filled)
            {
                self.set_cell(pref_c, pref_r, want);
                self.hint_cell = Some((pref_c, pref_r));
                return Some((pref_c, pref_r, want));
            }
        }
        // 2. Fix any wrongly filled cell first.
        for r in 0..NONO_SIZE {
            for c in 0..NONO_SIZE {
                let idx = r * NONO_SIZE + c;
                if !self.solution[idx] && self.grid[idx] == NonoCell::Filled {
                    self.set_cell(c, r, NonoCell::Cross);
                    self.hint_cell = Some((c, r));
                    return Some((c, r, NonoCell::Cross));
                }
            }
        }
        // 3. Reveal the first unrevealed target filled cell.
        for r in 0..NONO_SIZE {
            for c in 0..NONO_SIZE {
                let idx = r * NONO_SIZE + c;
                if self.solution[idx] && self.grid[idx] != NonoCell::Filled {
                    self.set_cell(c, r, NonoCell::Filled);
                    self.hint_cell = Some((c, r));
                    return Some((c, r, NonoCell::Filled));
                }
            }
        }
        None
    }

    pub fn reset(&mut self) {
        self.grid = [NonoCell::Empty; NONO_CELLS];
        self.mistakes = [false; NONO_CELLS];
        self.hint_cell = None;
        self.outcome = PuzzleOutcome::Playing;
        self.moves = 0;
    }
}
