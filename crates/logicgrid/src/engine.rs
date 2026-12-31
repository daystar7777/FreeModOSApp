//! Unified LogicGrid 3-in-1 document controller, 24-level undo stacks, command router,
//! and pure-integer JSON persistence (`/home/.appdata/logicgrid/records.json` + `.logicgrid.json`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::minesweeper::{
    CellCover, MineDensity, MinesweeperGame, MinesweeperSnapshot, MINE_CELLS, MINE_COLS, MINE_ROWS,
};
use crate::nonogram::{
    NonoCell, NonogramGame, NonogramSnapshot, NONO_CELLS, NONO_PRESETS, NONO_PUZZLE_COUNT,
    NONO_SIZE,
};
use crate::sudoku::{SudokuDiff, SudokuGame, SudokuSnapshot, SUDO_CELLS, SUDO_SIZE};
use crate::types::{
    json_bool, json_str, json_u16_array, json_u32, json_u64, FocusField, GameKind, PuzzleOutcome,
    PuzzleRecords, MAX_UNDO, RECORDS_PATH, SESSION_PATH,
};

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

pub struct LogicGridDoc {
    pub active_game: GameKind,
    pub nono: NonogramGame,
    pub sudo: SudokuGame,
    pub mines: MinesweeperGame,
    pub nono_undo: Vec<NonogramSnapshot>,
    pub sudo_undo: Vec<SudokuSnapshot>,
    pub mines_undo: Vec<MinesweeperSnapshot>,
    pub cursors: [(usize, usize); 3],
    pub focus: FocusField,
    pub command_input: String,
    pub records: PuzzleRecords,
    pub win_recorded: [bool; 3],
    pub status: String,
    pub hint_info: String,
    pub drag_paint: Option<NonoCell>,
    pub drag_pushed_undo: bool,
    pub sem_log: SemanticLogger,
}

impl LogicGridDoc {
    pub fn new() -> Self {
        let nono = NonogramGame::new_showcase();
        let sudo = SudokuGame::new(SudokuDiff::Easy);
        let mines = MinesweeperGame::new(MineDensity::Mines20, 0x4C4F_4749_4347_5244);

        // Place initial Sudoku cursor on the first empty cell
        let mut sudo_cursor = (0, 0);
        for r in 0..SUDO_SIZE {
            for c in 0..SUDO_SIZE {
                if !sudo.is_given(c, r) {
                    sudo_cursor = (c, r);
                    break;
                }
            }
            if !sudo.is_given(sudo_cursor.0, sudo_cursor.1) {
                break;
            }
        }

        let pct = nono.progress_pct();
        let mut sem_log = SemanticLogger::new("logicgrid");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "logicgrid",
            &format!("Nonogram Pixel Rocket ({pct}%)"),
        );
        Self {
            active_game: GameKind::Nonogram,
            nono,
            sudo,
            mines,
            nono_undo: Vec::with_capacity(MAX_UNDO),
            sudo_undo: Vec::with_capacity(MAX_UNDO),
            mines_undo: Vec::with_capacity(MAX_UNDO),
            cursors: [(4, 3), sudo_cursor, (5, 4)],
            focus: FocusField::None,
            command_input: String::new(),
            records: PuzzleRecords::default(),
            win_recorded: [false; 3],
            status: format!(
                "Nonogram: Pixel Rocket ({pct}% solved) — LMB fill, RMB X mark, switch tabs anytime"
            ),
            hint_info: String::from("Tip: Emerald clues are satisfied. Press H for Hint, V to Verify."),
            drag_paint: None,
            drag_pushed_undo: false,
            sem_log,
        }
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.cursors[self.active_game.index()]
    }

    pub fn set_cursor(&mut self, c: usize, r: usize) {
        let (w, h) = self.active_game.grid_dims();
        self.cursors[self.active_game.index()] = (c.min(w - 1), r.min(h - 1));
    }

    pub fn move_cursor(&mut self, dc: i32, dr: i32) {
        let (w, h) = self.active_game.grid_dims();
        let (c, r) = self.cursor();
        let nc = (c as i32 + dc).clamp(0, w as i32 - 1) as usize;
        let nr = (r as i32 + dr).clamp(0, h as i32 - 1) as usize;
        self.cursors[self.active_game.index()] = (nc, nr);
    }

    pub fn switch_game(&mut self, kind: GameKind) {
        self.active_game = kind;
        self.focus = FocusField::None;
        self.drag_paint = None;
        self.drag_pushed_undo = false;
        self.status = match kind {
            GameKind::Nonogram => format!(
                "Nonogram: {} — {}% complete (LMB Fill, RMB X)",
                self.nono.title(),
                self.nono.progress_pct()
            ),
            GameKind::Sudoku => format!(
                "Sudoku ({}) — {}/81 filled, Notes: {}",
                self.sudo.diff.label(),
                self.sudo.filled_count(),
                if self.sudo.pencil_mode { "ON" } else { "OFF" }
            ),
            GameKind::Minesweeper => format!(
                "Minesweeper Pro ({}) — Mines: {}, Clear: {}%",
                self.mines.density.label(),
                self.mines.remaining_mines(),
                self.mines.clear_pct()
            ),
        };
    }

    pub fn active_outcome(&self) -> PuzzleOutcome {
        match self.active_game {
            GameKind::Nonogram => self.nono.outcome,
            GameKind::Sudoku => self.sudo.outcome,
            GameKind::Minesweeper => self.mines.outcome,
        }
    }

    pub fn active_progress_pct(&self) -> u32 {
        match self.active_game {
            GameKind::Nonogram => self.nono.progress_pct(),
            GameKind::Sudoku => self.sudo.progress_pct(),
            GameKind::Minesweeper => self.mines.clear_pct(),
        }
    }

    pub fn can_undo(&self) -> bool {
        match self.active_game {
            GameKind::Nonogram => !self.nono_undo.is_empty(),
            GameKind::Sudoku => !self.sudo_undo.is_empty(),
            GameKind::Minesweeper => !self.mines_undo.is_empty(),
        }
    }

    #[cfg(test)]
    pub fn undo_depth(&self) -> usize {
        match self.active_game {
            GameKind::Nonogram => self.nono_undo.len(),
            GameKind::Sudoku => self.sudo_undo.len(),
            GameKind::Minesweeper => self.mines_undo.len(),
        }
    }

    fn push_nono_undo(&mut self) {
        if self.nono_undo.len() >= MAX_UNDO {
            self.nono_undo.remove(0);
        }
        self.nono_undo.push(self.nono.snapshot());
    }

    fn push_sudo_undo(&mut self) {
        if self.sudo_undo.len() >= MAX_UNDO {
            self.sudo_undo.remove(0);
        }
        self.sudo_undo.push(self.sudo.snapshot());
    }

    fn push_mines_undo(&mut self) {
        if self.mines_undo.len() >= MAX_UNDO {
            self.mines_undo.remove(0);
        }
        self.mines_undo.push(self.mines.snapshot());
    }

    pub fn undo(&mut self) -> bool {
        match self.active_game {
            GameKind::Nonogram => {
                if let Some(snap) = self.nono_undo.pop() {
                    self.nono.restore(snap);
                    if self.nono.outcome != PuzzleOutcome::Won {
                        self.win_recorded[0] = false;
                    }
                    self.status = format!("Undo Nonogram ({} left)", self.nono_undo.len());
                    true
                } else {
                    self.status = String::from("Nothing to undo in Nonogram");
                    false
                }
            }
            GameKind::Sudoku => {
                if let Some(snap) = self.sudo_undo.pop() {
                    self.sudo.restore(snap);
                    if self.sudo.outcome != PuzzleOutcome::Won {
                        self.win_recorded[1] = false;
                    }
                    self.status = format!("Undo Sudoku ({} left)", self.sudo_undo.len());
                    true
                } else {
                    self.status = String::from("Nothing to undo in Sudoku");
                    false
                }
            }
            GameKind::Minesweeper => {
                if let Some(snap) = self.mines_undo.pop() {
                    self.mines.restore(snap);
                    if !self.mines.outcome.is_finished() {
                        self.win_recorded[2] = false;
                    }
                    self.status = format!("Undo Minesweeper ({} left)", self.mines_undo.len());
                    true
                } else {
                    self.status = String::from("Nothing to undo in Minesweeper");
                    false
                }
            }
        }
    }

    fn record_completion_if_new(&mut self, fs: &mut dyn FsBackend) {
        match self.active_game {
            GameKind::Nonogram => {
                if self.nono.outcome == PuzzleOutcome::Won && !self.win_recorded[0] {
                    self.win_recorded[0] = true;
                    self.records.nonogram_solved = self.records.nonogram_solved.saturating_add(1);
                    if !self.nono.custom_mode && self.nono.puzzle_idx < NONO_PUZZLE_COUNT {
                        self.records.nonogram_mask |= 1u32 << self.nono.puzzle_idx;
                    }
                    let _ = self.save_records_silent(fs);
                    self.status = format!(
                        "VICTORY! {} revealed in full color!",
                        self.nono.title()
                    );
                    self.hint_info = String::from("Puzzle complete! Pick another puzzle or design Custom.");
                }
            }
            GameKind::Sudoku => {
                if self.sudo.outcome == PuzzleOutcome::Won && !self.win_recorded[1] {
                    self.win_recorded[1] = true;
                    self.records.sudoku_solved = self.records.sudoku_solved.saturating_add(1);
                    match self.sudo.diff {
                        SudokuDiff::Easy => {
                            self.records.sudoku_easy_solved =
                                self.records.sudoku_easy_solved.saturating_add(1);
                        }
                        SudokuDiff::Medium => {
                            self.records.sudoku_med_solved =
                                self.records.sudoku_med_solved.saturating_add(1);
                        }
                        SudokuDiff::Hard => {
                            self.records.sudoku_hard_solved =
                                self.records.sudoku_hard_solved.saturating_add(1);
                        }
                    }
                    let _ = self.save_records_silent(fs);
                    self.status = format!(
                        "VICTORY! Sudoku ({}) solved cleanly!",
                        self.sudo.diff.label()
                    );
                    self.hint_info = String::from("All rows, columns, and 3x3 boxes valid!");
                }
            }
            GameKind::Minesweeper => {
                if self.mines.outcome.is_finished() && !self.win_recorded[2] {
                    self.win_recorded[2] = true;
                    if self.mines.outcome == PuzzleOutcome::Won {
                        self.records.mines_solved = self.records.mines_solved.saturating_add(1);
                        self.status = format!(
                            "VICTORY! Cleared all {} safe tiles ({} mines)!",
                            MINE_CELLS - self.mines.mine_count(),
                            self.mines.mine_count()
                        );
                        self.hint_info = String::from("Field cleared! Try higher mine density or Reset.");
                    } else {
                        self.records.mines_lost = self.records.mines_lost.saturating_add(1);
                        self.status = String::from(
                            "BOOM! Hit a mine — press Ctrl+Z to Undo or Reset for a fresh field",
                        );
                        self.hint_info = String::from("Red X marks misplaced flags; orange marks exploded mine.");
                    }
                    let _ = self.save_records_silent(fs);
                }
            }
        }
    }

    // =========================================================================
    // Nonogram Actions
    // =========================================================================

    pub fn select_nono_preset(&mut self, idx: usize) {
        let pid = idx % NONO_PUZZLE_COUNT;
        self.nono = NonogramGame::new_preset(pid);
        self.nono_undo.clear();
        self.win_recorded[0] = false;
        self.active_game = GameKind::Nonogram;
        self.status = format!(
            "Loaded Nonogram #{}: {}",
            pid + 1,
            NONO_PRESETS[pid].title
        );
        self.hint_info = String::from("LMB fills pixels, RMB marks X. Satisfied clues turn emerald.");
    }

    pub fn toggle_nono_custom_edit(&mut self) {
        self.push_nono_undo();
        let msg = self.nono.toggle_custom_edit();
        self.win_recorded[0] = false;
        self.status = String::from(msg);
        self.hint_info = if self.nono.editing_solution {
            String::from("Edit Solution: LMB toggles target pixel, RMB erases. Click Custom Edit again to play.")
        } else {
            String::from("Playing Custom Nonogram! Clues auto-generated from your art.")
        };
    }

    pub fn begin_nono_click(
        &mut self,
        c: usize,
        r: usize,
        secondary: bool,
        fs: &mut dyn FsBackend,
    ) -> bool {
        self.set_cursor(c, r);
        let cross_action = secondary || (!self.nono.editing_solution && self.nono.mark_x_mode);
        let snap = self.nono.snapshot();
        let (changed, next_val) = self.nono.toggle_cell(c, r, cross_action);
        if changed {
            if self.nono_undo.len() >= MAX_UNDO {
                self.nono_undo.remove(0);
            }
            self.nono_undo.push(snap);
            self.drag_paint = Some(next_val);
            self.drag_pushed_undo = true;
            self.record_completion_if_new(fs);
            if self.nono.outcome != PuzzleOutcome::Won {
                self.status = format!(
                    "Nonogram ({c},{r}) -> {} ({}%)",
                    match next_val {
                        NonoCell::Filled => "Fill",
                        NonoCell::Cross => "X",
                        NonoCell::Empty => "Clear",
                    },
                    self.nono.progress_pct()
                );
            }
            true
        } else {
            self.drag_paint = None;
            false
        }
    }

    pub fn drag_nono_cell(&mut self, c: usize, r: usize, fs: &mut dyn FsBackend) -> bool {
        let Some(paint_val) = self.drag_paint else {
            return false;
        };
        self.set_cursor(c, r);
        if self.nono.set_cell(c, r, paint_val) {
            self.record_completion_if_new(fs);
            if self.nono.outcome != PuzzleOutcome::Won {
                self.status = format!(
                    "Nonogram ({c},{r}) ({}%)",
                    self.nono.progress_pct()
                );
            }
            true
        } else {
            false
        }
    }

    pub fn end_drag(&mut self) {
        self.drag_paint = None;
        self.drag_pushed_undo = false;
    }

    pub fn nono_set(&mut self, c: usize, r: usize, val: NonoCell, fs: &mut dyn FsBackend) -> bool {
        if c >= NONO_SIZE || r >= NONO_SIZE {
            return false;
        }
        self.set_cursor(c, r);
        let snap = self.nono.snapshot();
        if self.nono.set_cell(c, r, val) {
            if self.nono_undo.len() >= MAX_UNDO {
                self.nono_undo.remove(0);
            }
            self.nono_undo.push(snap);
            self.record_completion_if_new(fs);
            if self.nono.outcome != PuzzleOutcome::Won {
                self.status = format!(
                    "Nonogram ({c},{r}) -> {} ({}%)",
                    match val {
                        NonoCell::Filled => "Filled",
                        NonoCell::Cross => "X Mark",
                        NonoCell::Empty => "Cleared",
                    },
                    self.nono.progress_pct()
                );
            }
            true
        } else {
            false
        }
    }

    // =========================================================================
    // Sudoku Actions
    // =========================================================================

    pub fn select_sudoku_diff(&mut self, diff: SudokuDiff) {
        self.sudo = SudokuGame::new(diff);
        self.sudo_undo.clear();
        self.win_recorded[1] = false;
        self.active_game = GameKind::Sudoku;
        for r in 0..SUDO_SIZE {
            for c in 0..SUDO_SIZE {
                if !self.sudo.is_given(c, r) {
                    self.cursors[1] = (c, r);
                    break;
                }
            }
            let (cc, rr) = self.cursors[1];
            if !self.sudo.is_given(cc, rr) {
                break;
            }
        }
        self.status = format!(
            "Loaded Sudoku {} ({}/81 givens)",
            diff.label(),
            self.sudo.filled_count()
        );
        self.hint_info = String::from("Press 1-9 to place, N for Pencil Notes, A for Auto-Notes.");
    }

    pub fn sudo_input_digit(
        &mut self,
        c: usize,
        r: usize,
        digit: u8,
        force_note: Option<bool>,
        fs: &mut dyn FsBackend,
    ) -> bool {
        if c >= SUDO_SIZE || r >= SUDO_SIZE || digit < 1 || digit > 9 {
            return false;
        }
        self.set_cursor(c, r);
        if self.sudo.is_given(c, r) {
            self.status = format!("Cell ({c},{r}) is a fixed given clue");
            return false;
        }
        let snap = self.sudo.snapshot();
        let use_note = force_note.unwrap_or(self.sudo.pencil_mode);
        let changed = if use_note {
            self.sudo.toggle_note(c, r, digit)
        } else {
            self.sudo.set_digit(c, r, digit)
        };
        if changed {
            if self.sudo_undo.len() >= MAX_UNDO {
                self.sudo_undo.remove(0);
            }
            self.sudo_undo.push(snap);
            self.record_completion_if_new(fs);
            if self.sudo.outcome != PuzzleOutcome::Won {
                let conf = self.sudo.conflict_count();
                self.status = if use_note {
                    format!("Sudoku note {digit} toggled at ({c},{r})")
                } else if conf > 0 {
                    format!("Placed {digit} at ({c},{r}) — {conf} conflict(s) highlighted!")
                } else {
                    format!(
                        "Placed {digit} at ({c},{r}) — {}/81 filled",
                        self.sudo.filled_count()
                    )
                };
            }
            true
        } else {
            false
        }
    }

    pub fn sudo_erase(&mut self, c: usize, r: usize) -> bool {
        if c >= SUDO_SIZE || r >= SUDO_SIZE {
            return false;
        }
        self.set_cursor(c, r);
        if self.sudo.is_given(c, r) {
            self.status = format!("Cannot erase given clue at ({c},{r})");
            return false;
        }
        let snap = self.sudo.snapshot();
        if self.sudo.erase_cell(c, r) {
            if self.sudo_undo.len() >= MAX_UNDO {
                self.sudo_undo.remove(0);
            }
            self.sudo_undo.push(snap);
            self.status = format!("Erased cell ({c},{r})");
            true
        } else {
            false
        }
    }

    pub fn sudo_auto_notes(&mut self) -> bool {
        let snap = self.sudo.snapshot();
        let n = self.sudo.auto_notes();
        if n > 0 {
            if self.sudo_undo.len() >= MAX_UNDO {
                self.sudo_undo.remove(0);
            }
            self.sudo_undo.push(snap);
            self.status = format!("Auto-Notes populated candidates for {n} empty cells");
            true
        } else {
            self.status = String::from("No empty cells to populate notes");
            false
        }
    }

    pub fn sudo_clear_notes(&mut self) -> bool {
        let snap = self.sudo.snapshot();
        if self.sudo.clear_all_notes() {
            if self.sudo_undo.len() >= MAX_UNDO {
                self.sudo_undo.remove(0);
            }
            self.sudo_undo.push(snap);
            self.status = String::from("Cleared all Sudoku pencil notes");
            true
        } else {
            self.status = String::from("No pencil notes to clear");
            false
        }
    }

    // =========================================================================
    // Minesweeper Actions
    // =========================================================================

    pub fn select_mine_density(&mut self, density: MineDensity) {
        let next_seed = self.mines.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        self.mines = MinesweeperGame::new(density, next_seed);
        self.mines_undo.clear();
        self.win_recorded[2] = false;
        self.active_game = GameKind::Minesweeper;
        self.status = format!(
            "Minesweeper Pro ({}) — First click is guaranteed safe!",
            density.label()
        );
        self.hint_info = String::from("LMB reveals/chords, RMB flags (F). Zero cells flood-open.");
    }

    pub fn mines_reveal(&mut self, c: usize, r: usize, fs: &mut dyn FsBackend) -> bool {
        if c >= MINE_COLS || r >= MINE_ROWS {
            return false;
        }
        self.set_cursor(c, r);
        let snap = self.mines.snapshot();
        if self.mines.reveal(c, r) {
            if self.mines_undo.len() >= MAX_UNDO {
                self.mines_undo.remove(0);
            }
            self.mines_undo.push(snap);
            self.record_completion_if_new(fs);
            if !self.mines.outcome.is_finished() {
                self.status = format!(
                    "Revealed ({c},{r}) — Mines left: {}, Clear: {}%",
                    self.mines.remaining_mines(),
                    self.mines.clear_pct()
                );
            }
            true
        } else {
            false
        }
    }

    pub fn mines_flag(&mut self, c: usize, r: usize) -> bool {
        if c >= MINE_COLS || r >= MINE_ROWS {
            return false;
        }
        self.set_cursor(c, r);
        let snap = self.mines.snapshot();
        if self.mines.toggle_flag(c, r) {
            if self.mines_undo.len() >= MAX_UNDO {
                self.mines_undo.remove(0);
            }
            self.mines_undo.push(snap);
            let st = if self.mines.cover[MinesweeperGame::idx(c, r)] == CellCover::Flagged {
                "Flagged"
            } else {
                "Unflagged"
            };
            self.status = format!(
                "{st} ({c},{r}) — Mines left: {}",
                self.mines.remaining_mines()
            );
            true
        } else {
            false
        }
    }

    pub fn mines_chord(&mut self, c: usize, r: usize, fs: &mut dyn FsBackend) -> bool {
        if c >= MINE_COLS || r >= MINE_ROWS {
            return false;
        }
        self.set_cursor(c, r);
        let snap = self.mines.snapshot();
        if self.mines.chord(c, r) {
            if self.mines_undo.len() >= MAX_UNDO {
                self.mines_undo.remove(0);
            }
            self.mines_undo.push(snap);
            self.record_completion_if_new(fs);
            if !self.mines.outcome.is_finished() {
                self.status = format!(
                    "Chorded ({c},{r}) — Clear: {}%",
                    self.mines.clear_pct()
                );
            }
            true
        } else {
            self.status = format!("Cannot chord ({c},{r}) — adjacent flags must match cell number");
            false
        }
    }

    // =========================================================================
    // Shared Controls (Hint, Check/Verify, Reset, Stage Toggles, Digit Pad, Cursor Act)
    // =========================================================================

    pub fn apply_hint(&mut self, fs: &mut dyn FsBackend) -> bool {
        let (cc, cr) = self.cursor();
        match self.active_game {
            GameKind::Nonogram => {
                let snap = self.nono.snapshot();
                if let Some((hc, hr, cell)) = self.nono.apply_hint(cc, cr) {
                    if self.nono_undo.len() >= MAX_UNDO {
                        self.nono_undo.remove(0);
                    }
                    self.nono_undo.push(snap);
                    self.set_cursor(hc, hr);
                    self.records.hints_used = self.records.hints_used.saturating_add(1);
                    let kind = if cell == NonoCell::Filled { "Fill" } else { "X" };
                    self.hint_info = format!("Hint: Nonogram ({hc},{hr}) -> {kind}");
                    self.record_completion_if_new(fs);
                    if self.nono.outcome != PuzzleOutcome::Won {
                        self.status = format!("Hint applied at ({hc},{hr}) -> {kind}");
                    }
                    true
                } else {
                    self.status = String::from("No hint available (exit Custom Edit or puzzle solved)");
                    false
                }
            }
            GameKind::Sudoku => {
                let snap = self.sudo.snapshot();
                if let Some((hc, hr, d)) = self.sudo.apply_hint(cc, cr) {
                    if self.sudo_undo.len() >= MAX_UNDO {
                        self.sudo_undo.remove(0);
                    }
                    self.sudo_undo.push(snap);
                    self.set_cursor(hc, hr);
                    self.records.hints_used = self.records.hints_used.saturating_add(1);
                    self.hint_info = format!("Hint: Sudoku ({hc},{hr}) = {d}");
                    self.record_completion_if_new(fs);
                    if self.sudo.outcome != PuzzleOutcome::Won {
                        self.status = format!("Hint filled {d} at ({hc},{hr})");
                    }
                    true
                } else {
                    self.status = String::from("Sudoku already solved!");
                    false
                }
            }
            GameKind::Minesweeper => {
                let snap = self.mines.snapshot();
                if let Some((hc, hr)) = self.mines.apply_hint() {
                    if self.mines_undo.len() >= MAX_UNDO {
                        self.mines_undo.remove(0);
                    }
                    self.mines_undo.push(snap);
                    self.set_cursor(hc, hr);
                    self.records.hints_used = self.records.hints_used.saturating_add(1);
                    self.hint_info = format!("Hint: Safe tile opened at ({hc},{hr})");
                    self.record_completion_if_new(fs);
                    if !self.mines.outcome.is_finished() {
                        self.status = format!(
                            "Hint safely opened ({hc},{hr}) — Clear: {}%",
                            self.mines.clear_pct()
                        );
                    }
                    true
                } else {
                    self.status = String::from("No hint available on finished minefield");
                    false
                }
            }
        }
    }

    pub fn verify_board(&mut self) {
        match self.active_game {
            GameKind::Nonogram => {
                let m = self.nono.check_mistakes();
                if m == 0 {
                    self.status = format!(
                        "Verify Nonogram: 0 mistakes! ({}% solved)",
                        self.nono.progress_pct()
                    );
                    self.hint_info = String::from("All current fills and X marks match the solution.");
                } else {
                    self.status = format!("Verify Nonogram: {m} mistake(s) highlighted in red!");
                    self.hint_info = format!("Found {m} incorrect cell(s) — click or Undo to fix.");
                }
            }
            GameKind::Sudoku => {
                let m = self.sudo.check_mistakes();
                let conf = self.sudo.conflict_count();
                if m == 0 && conf == 0 {
                    self.status = format!(
                        "Verify Sudoku: 0 mistakes! ({}/81 filled)",
                        self.sudo.filled_count()
                    );
                    self.hint_info = String::from("All placed digits match the unique solution.");
                } else {
                    self.status = format!(
                        "Verify Sudoku: {m} wrong entry(s), {conf} rule conflict(s)!"
                    );
                    self.hint_info = String::from("Red cells violate solution or row/col/box uniqueness.");
                }
            }
            GameKind::Minesweeper => {
                let (ok, wrong) = self.mines.check_flags();
                if !self.mines.mines_placed {
                    self.status = String::from("Minesweeper ready — click any tile for a safe first opening");
                } else if wrong == 0 {
                    self.status = format!(
                        "Verify Flags: all {ok} flag(s) correct! Clear: {}%",
                        self.mines.clear_pct()
                    );
                    self.hint_info = String::from("No misplaced flags detected.");
                } else {
                    self.status = format!(
                        "Verify Flags: {wrong} misplaced flag(s) highlighted ({ok} correct)!"
                    );
                    self.hint_info = String::from("Unflag highlighted red flags before chording.");
                }
            }
        }
    }

    pub fn reset_active(&mut self) {
        match self.active_game {
            GameKind::Nonogram => {
                self.push_nono_undo();
                self.nono.reset();
                self.win_recorded[0] = false;
                self.status = format!("Reset Nonogram: {}", self.nono.title());
            }
            GameKind::Sudoku => {
                self.push_sudo_undo();
                self.sudo.reset();
                self.win_recorded[1] = false;
                self.status = format!("Reset Sudoku ({})", self.sudo.diff.label());
            }
            GameKind::Minesweeper => {
                self.push_mines_undo();
                self.mines.reset(0);
                self.win_recorded[2] = false;
                self.status = format!(
                    "Fresh Minesweeper field ({}) — First click safe!",
                    self.mines.density.label()
                );
            }
        }
    }

    pub fn toggle_stage_a(&mut self) {
        match self.active_game {
            GameKind::Nonogram => {
                self.nono.mark_x_mode = !self.nono.mark_x_mode;
                self.status = format!(
                    "Nonogram LMB mode: {}",
                    if self.nono.mark_x_mode { "Mark X" } else { "Fill Pixel" }
                );
            }
            GameKind::Sudoku => {
                self.sudo.pencil_mode = !self.sudo.pencil_mode;
                self.status = format!(
                    "Sudoku Pencil Notes: {}",
                    if self.sudo.pencil_mode { "ON" } else { "OFF" }
                );
            }
            GameKind::Minesweeper => {
                self.mines.flag_mode = !self.mines.flag_mode;
                self.status = format!(
                    "Minesweeper LMB mode: {}",
                    if self.mines.flag_mode { "Toggle Flag" } else { "Reveal / Chord" }
                );
            }
        }
    }

    pub fn trigger_stage_b(&mut self, fs: &mut dyn FsBackend) {
        match self.active_game {
            GameKind::Nonogram => self.toggle_nono_custom_edit(),
            GameKind::Sudoku => {
                self.sudo_auto_notes();
            }
            GameKind::Minesweeper => {
                let (c, r) = self.cursor();
                self.mines_chord(c, r, fs);
            }
        }
    }

    /// Primary cursor action (`DPAD_ACT` / `Space` / `Enter`).
    pub fn act_on_cursor(&mut self, secondary: bool, fs: &mut dyn FsBackend) -> bool {
        let (c, r) = self.cursor();
        match self.active_game {
            GameKind::Nonogram => self.begin_nono_click(c, r, secondary, fs),
            GameKind::Sudoku => {
                if secondary {
                    self.sudo_erase(c, r)
                } else {
                    self.sudo.pencil_mode = !self.sudo.pencil_mode;
                    self.status = format!(
                        "Sudoku Pencil Notes: {}",
                        if self.sudo.pencil_mode { "ON" } else { "OFF" }
                    );
                    true
                }
            }
            GameKind::Minesweeper => {
                if secondary || self.mines.flag_mode {
                    self.mines_flag(c, r)
                } else {
                    self.mines_reveal(c, r, fs)
                }
            }
        }
    }

    /// Handle Digit Pad `1..=9` (`digit = 1..=9`) or `Erase` (`digit = 0`).
    pub fn press_digit_pad(&mut self, digit: u8, fs: &mut dyn FsBackend) -> bool {
        let (c, r) = self.cursor();
        match self.active_game {
            GameKind::Sudoku => {
                if digit == 0 {
                    self.sudo_erase(c, r)
                } else {
                    self.sudo_input_digit(c, r, digit, None, fs)
                }
            }
            GameKind::Nonogram => {
                if digit == 0 {
                    self.nono_set(c, r, NonoCell::Empty, fs)
                } else {
                    let target_c = (digit as usize).saturating_sub(1).min(NONO_SIZE - 1);
                    self.set_cursor(target_c, r);
                    self.status = format!("Nonogram cursor -> ({target_c},{r})");
                    true
                }
            }
            GameKind::Minesweeper => {
                if digit == 0 {
                    self.mines_flag(c, r)
                } else {
                    let target_c = (digit as usize).saturating_sub(1).min(MINE_COLS - 1);
                    self.set_cursor(target_c, r);
                    self.status = format!("Minesweeper cursor -> ({target_c},{r})");
                    true
                }
            }
        }
    }

    pub fn trigger_preset_slot(&mut self, idx: usize, fs: &mut dyn FsBackend) {
        match self.active_game {
            GameKind::Nonogram => self.select_nono_preset(idx),
            GameKind::Sudoku => match idx {
                0 => self.select_sudoku_diff(SudokuDiff::Easy),
                1 => self.select_sudoku_diff(SudokuDiff::Medium),
                2 => self.select_sudoku_diff(SudokuDiff::Hard),
                3 => {
                    self.sudo_auto_notes();
                }
                4 => {
                    self.sudo_clear_notes();
                }
                _ => self.reset_active(),
            },
            GameKind::Minesweeper => match idx {
                0 => self.select_mine_density(MineDensity::Mines15),
                1 => self.select_mine_density(MineDensity::Mines20),
                2 => self.select_mine_density(MineDensity::Mines26),
                3 => {
                    self.apply_hint(fs);
                }
                4 => {
                    let (c, r) = self.cursor();
                    self.mines_chord(c, r, fs);
                }
                _ => self.reset_active(),
            },
        }
    }

    pub fn trigger_card2_action(&mut self, slot: usize, fs: &mut dyn FsBackend) {
        let (c, r) = self.cursor();
        match self.active_game {
            GameKind::Nonogram => match slot {
                0 => {
                    self.nono_set(c, r, NonoCell::Filled, fs);
                }
                1 => {
                    self.nono_set(c, r, NonoCell::Cross, fs);
                }
                _ => {
                    self.nono_set(c, r, NonoCell::Empty, fs);
                }
            },
            GameKind::Sudoku => match slot {
                0 => {
                    self.sudo_erase(c, r);
                }
                1 => {
                    self.sudo_auto_notes();
                }
                _ => self.verify_board(),
            },
            GameKind::Minesweeper => match slot {
                0 => {
                    self.mines_reveal(c, r, fs);
                }
                1 => {
                    self.mines_flag(c, r);
                }
                _ => {
                    self.mines_chord(c, r, fs);
                }
            },
        }
    }

    // =========================================================================
    // Direct Board Move Command Engine (`fill 3 4`, `mark 3 4`, `set 0 1 7`, `reveal 5 5`, `flag 2 3`)
    // =========================================================================

    pub fn exec_command(
        &mut self,
        raw: &str,
        fs: &mut dyn FsBackend,
    ) -> Result<String, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(String::from("Empty command"));
        }
        let tokens: Vec<&str> = trimmed
            .split(|ch: char| ch.is_ascii_whitespace() || ch == ',' || ch == ':')
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return Err(String::from("Empty command"));
        }
        let verb = tokens[0].to_ascii_lowercase();
        let parse_usize = |idx: usize, name: &str| -> Result<usize, String> {
            let s = tokens
                .get(idx)
                .ok_or_else(|| format!("Missing {name} argument"))?;
            s.parse::<usize>()
                .map_err(|_| format!("Invalid {name}: '{s}'"))
        };

        match verb.as_str() {
            "fill" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                if c >= NONO_SIZE || r >= NONO_SIZE {
                    return Err(format!("Nonogram coords out of range (0..9): ({c},{r})"));
                }
                self.active_game = GameKind::Nonogram;
                self.nono_set(c, r, NonoCell::Filled, fs);
                Ok(self.status.clone())
            }
            "mark" | "cross" | "x" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                if c >= NONO_SIZE || r >= NONO_SIZE {
                    return Err(format!("Nonogram coords out of range (0..9): ({c},{r})"));
                }
                self.active_game = GameKind::Nonogram;
                self.nono_set(c, r, NonoCell::Cross, fs);
                Ok(self.status.clone())
            }
            "clear" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                if c >= NONO_SIZE || r >= NONO_SIZE {
                    return Err(format!("Nonogram coords out of range (0..9): ({c},{r})"));
                }
                self.active_game = GameKind::Nonogram;
                self.nono_set(c, r, NonoCell::Empty, fs);
                Ok(self.status.clone())
            }
            "set" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                let d = parse_usize(3, "digit")?;
                if c >= SUDO_SIZE || r >= SUDO_SIZE || d > 9 {
                    return Err(format!("Sudoku set expects col(0..8) row(0..8) digit(0..9)"));
                }
                self.active_game = GameKind::Sudoku;
                if d == 0 {
                    self.sudo_erase(c, r);
                } else {
                    self.sudo_input_digit(c, r, d as u8, Some(false), fs);
                }
                Ok(self.status.clone())
            }
            "note" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                let d = parse_usize(3, "digit")?;
                if c >= SUDO_SIZE || r >= SUDO_SIZE || d < 1 || d > 9 {
                    return Err(format!("Sudoku note expects col(0..8) row(0..8) digit(1..9)"));
                }
                self.active_game = GameKind::Sudoku;
                self.sudo_input_digit(c, r, d as u8, Some(true), fs);
                Ok(self.status.clone())
            }
            "erase" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                if c >= SUDO_SIZE || r >= SUDO_SIZE {
                    return Err(format!("Sudoku erase expects col(0..8) row(0..8)"));
                }
                self.active_game = GameKind::Sudoku;
                self.sudo_erase(c, r);
                Ok(self.status.clone())
            }
            "reveal" | "open" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                if c >= MINE_COLS || r >= MINE_ROWS {
                    return Err(format!("Minesweeper coords out of range (0..11, 0..9)"));
                }
                self.active_game = GameKind::Minesweeper;
                self.mines_reveal(c, r, fs);
                Ok(self.status.clone())
            }
            "flag" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                if c >= MINE_COLS || r >= MINE_ROWS {
                    return Err(format!("Minesweeper coords out of range (0..11, 0..9)"));
                }
                self.active_game = GameKind::Minesweeper;
                self.mines_flag(c, r);
                Ok(self.status.clone())
            }
            "chord" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                if c >= MINE_COLS || r >= MINE_ROWS {
                    return Err(format!("Minesweeper coords out of range (0..11, 0..9)"));
                }
                self.active_game = GameKind::Minesweeper;
                self.mines_chord(c, r, fs);
                Ok(self.status.clone())
            }
            "hint" => {
                self.apply_hint(fs);
                Ok(self.status.clone())
            }
            "check" | "verify" => {
                self.verify_board();
                Ok(self.status.clone())
            }
            "undo" => {
                self.undo();
                Ok(self.status.clone())
            }
            "reset" => {
                self.reset_active();
                Ok(self.status.clone())
            }
            "notes" => {
                self.active_game = GameKind::Sudoku;
                self.sudo.pencil_mode = !self.sudo.pencil_mode;
                self.status = format!(
                    "Sudoku Pencil Notes: {}",
                    if self.sudo.pencil_mode { "ON" } else { "OFF" }
                );
                Ok(self.status.clone())
            }
            "autonotes" => {
                self.active_game = GameKind::Sudoku;
                self.sudo_auto_notes();
                Ok(self.status.clone())
            }
            "custom" => {
                self.active_game = GameKind::Nonogram;
                self.toggle_nono_custom_edit();
                Ok(self.status.clone())
            }
            "cursor" => {
                let c = parse_usize(1, "col")?;
                let r = parse_usize(2, "row")?;
                self.set_cursor(c, r);
                let (cc, rr) = self.cursor();
                self.status = format!("Cursor moved to ({cc},{rr})");
                Ok(self.status.clone())
            }
            "game" => {
                let target = tokens
                    .get(1)
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                match target.as_str() {
                    "nonogram" | "picross" | "nono" | "1" => self.switch_game(GameKind::Nonogram),
                    "sudoku" | "sudo" | "2" => self.switch_game(GameKind::Sudoku),
                    "mines" | "minesweeper" | "mine" | "3" => {
                        self.switch_game(GameKind::Minesweeper)
                    }
                    _ => return Err(String::from("Usage: game nonogram|sudoku|mines")),
                }
                Ok(self.status.clone())
            }
            _ => Err(format!(
                "Unknown command '{verb}'. Try: fill 3 4 | mark 3 4 | set 0 1 7 | reveal 5 5 | flag 2 3"
            )),
        }
    }

    // =========================================================================
    // Persistent Records & `.logicgrid.json` Save/Load
    // =========================================================================

    pub fn load_records(&mut self, fs: &dyn FsBackend) {
        if let Ok(bytes) = fs.read_file(RECORDS_PATH, 16 * 1024) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                if let Ok(rec) = PuzzleRecords::from_json(text) {
                    self.records = rec;
                    self.sem_log.log_file(
                        now_ms(),
                        LogActor::App,
                        "records.load",
                        RECORDS_PATH,
                        &self.records.summary_line(),
                    );
                }
            }
        }
    }

    fn save_records_silent(&self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let json = self.records.to_json();
        fs.write_file(RECORDS_PATH, json.as_bytes())
    }

    pub fn save_records(&mut self, fs: &mut dyn FsBackend) {
        match self.save_records_silent(fs) {
            Ok(()) => {
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "records.save",
                    RECORDS_PATH,
                    &self.records.summary_line(),
                );
                self.status = format!("Saved records to {RECORDS_PATH}");
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "records.save", RECORDS_PATH, &e);
                self.status = format!("Save records failed: {e}");
            }
        }
    }

    pub fn reset_records(&mut self, fs: &mut dyn FsBackend) {
        self.records = PuzzleRecords::default();
        self.win_recorded = [false; 3];
        let _ = self.save_records_silent(fs);
        self.sem_log
            .log_file(now_ms(), LogActor::App, "records.reset", RECORDS_PATH, "cleared");
        self.status = String::from("Reset all LogicGrid puzzle records");
    }

    pub fn serialize_session_json(&self) -> String {
        let mut nono_sol = String::with_capacity(NONO_CELLS);
        let mut nono_grid = String::with_capacity(NONO_CELLS);
        for i in 0..NONO_CELLS {
            nono_sol.push(if self.nono.solution[i] { '1' } else { '0' });
            nono_grid.push(match self.nono.grid[i] {
                NonoCell::Empty => '0',
                NonoCell::Filled => '1',
                NonoCell::Cross => '2',
            });
        }

        let mut sudo_vals = String::with_capacity(SUDO_CELLS);
        let mut sudo_notes = String::with_capacity(SUDO_CELLS * 4);
        for i in 0..SUDO_CELLS {
            sudo_vals.push((b'0' + self.sudo.values[i].min(9)) as char);
            if i > 0 {
                sudo_notes.push(',');
            }
            sudo_notes.push_str(&format!("{}", self.sudo.notes[i]));
        }

        let mut mine_bits = String::with_capacity(MINE_CELLS);
        let mut mine_cov = String::with_capacity(MINE_CELLS);
        for i in 0..MINE_CELLS {
            mine_bits.push(if self.mines.mines[i] { '1' } else { '0' });
            mine_cov.push(match self.mines.cover[i] {
                CellCover::Hidden => '0',
                CellCover::Revealed => '1',
                CellCover::Flagged => '2',
            });
        }

        format!(
            concat!(
                "{{\n",
                "  \"schema\": \"logicgrid-session-v1\",\n",
                "  \"active_game\": {},\n",
                "  \"nono_idx\": {},\n",
                "  \"nono_custom\": {},\n",
                "  \"nono_editing\": {},\n",
                "  \"nono_mark_x\": {},\n",
                "  \"nono_sol\": \"{}\",\n",
                "  \"nono_grid\": \"{}\",\n",
                "  \"sudo_diff\": {},\n",
                "  \"sudo_pencil\": {},\n",
                "  \"sudo_vals\": \"{}\",\n",
                "  \"sudo_notes\": [{}],\n",
                "  \"mines_density\": {},\n",
                "  \"mines_placed\": {},\n",
                "  \"mines_flag_mode\": {},\n",
                "  \"mines_seed\": {},\n",
                "  \"mines_bits\": \"{}\",\n",
                "  \"mines_cov\": \"{}\",\n",
                "  \"mines_outcome\": {},\n",
                "  \"rec_nono\": {},\n",
                "  \"rec_nono_mask\": {},\n",
                "  \"rec_sudo\": {},\n",
                "  \"rec_mines\": {},\n",
                "  \"rec_mines_lost\": {},\n",
                "  \"rec_hints\": {}\n",
                "}}\n"
            ),
            self.active_game.index(),
            self.nono.puzzle_idx,
            self.nono.custom_mode,
            self.nono.editing_solution,
            self.nono.mark_x_mode,
            nono_sol,
            nono_grid,
            self.sudo.diff as usize,
            self.sudo.pencil_mode,
            sudo_vals,
            sudo_notes,
            self.mines.density as usize,
            self.mines.mines_placed,
            self.mines.flag_mode,
            self.mines.seed,
            mine_bits,
            mine_cov,
            match self.mines.outcome {
                PuzzleOutcome::Playing => 0,
                PuzzleOutcome::Won => 1,
                PuzzleOutcome::Lost => 2,
            },
            self.records.nonogram_solved,
            self.records.nonogram_mask,
            self.records.sudoku_solved,
            self.records.mines_solved,
            self.records.mines_lost,
            self.records.hints_used,
        )
    }

    pub fn deserialize_session_json(&mut self, text: &str) -> Result<(), String> {
        if !text.contains("logicgrid-session-v1") {
            return Err(String::from("Not a valid .logicgrid.json session file"));
        }
        let active = GameKind::from_index(json_u32(text, "active_game").unwrap_or(0) as usize);

        // 1. Restore Nonogram
        let nono_idx = (json_u32(text, "nono_idx").unwrap_or(0) as usize) % NONO_PUZZLE_COUNT;
        let mut nono = NonogramGame::new_preset(nono_idx);
        nono.custom_mode = json_bool(text, "nono_custom").unwrap_or(false);
        nono.editing_solution = json_bool(text, "nono_editing").unwrap_or(false);
        nono.mark_x_mode = json_bool(text, "nono_mark_x").unwrap_or(false);
        if let Some(sol_s) = json_str(text, "nono_sol") {
            if sol_s.len() == NONO_CELLS {
                for (i, b) in sol_s.bytes().enumerate() {
                    nono.solution[i] = b == b'1';
                }
            }
        }
        if let Some(grid_s) = json_str(text, "nono_grid") {
            if grid_s.len() == NONO_CELLS {
                for (i, b) in grid_s.bytes().enumerate() {
                    nono.grid[i] = NonoCell::from_u8(b.saturating_sub(b'0'));
                }
            }
        }
        if nono.is_solved() {
            nono.outcome = PuzzleOutcome::Won;
        }

        // 2. Restore Sudoku
        let diff = SudokuDiff::from_index(json_u32(text, "sudo_diff").unwrap_or(0) as usize);
        let mut sudo = SudokuGame::new(diff);
        sudo.pencil_mode = json_bool(text, "sudo_pencil").unwrap_or(false);
        if let Some(vals_s) = json_str(text, "sudo_vals") {
            if vals_s.len() == SUDO_CELLS {
                for (i, b) in vals_s.bytes().enumerate() {
                    let v = b.saturating_sub(b'0').min(9);
                    sudo.values[i] = if sudo.givens[i] != 0 {
                        sudo.givens[i]
                    } else {
                        v
                    };
                }
            }
        }
        if let Some(notes_v) = json_u16_array(text, "sudo_notes") {
            if notes_v.len() == SUDO_CELLS {
                for i in 0..SUDO_CELLS {
                    sudo.notes[i] = notes_v[i] & 0b11_1111_1110;
                }
            }
        }
        if crate::sudoku::is_valid_complete_grid(&sudo.values) {
            sudo.outcome = PuzzleOutcome::Won;
        }

        // 3. Restore Minesweeper
        let density =
            MineDensity::from_index(json_u32(text, "mines_density").unwrap_or(1) as usize);
        let seed = json_u64(text, "mines_seed").unwrap_or(0x4C4F_4749_4347_5244);
        let mut mines = MinesweeperGame::new(density, seed);
        mines.mines_placed = json_bool(text, "mines_placed").unwrap_or(false);
        mines.flag_mode = json_bool(text, "mines_flag_mode").unwrap_or(false);
        if let Some(bits_s) = json_str(text, "mines_bits") {
            if bits_s.len() == MINE_CELLS {
                for (i, b) in bits_s.bytes().enumerate() {
                    mines.mines[i] = b == b'1';
                }
            }
        }
        if let Some(cov_s) = json_str(text, "mines_cov") {
            if cov_s.len() == MINE_CELLS {
                for (i, b) in cov_s.bytes().enumerate() {
                    mines.cover[i] = CellCover::from_u8(b.saturating_sub(b'0'));
                }
            }
        }
        if mines.mines_placed {
            mines.recompute_adjacent();
        }
        mines.outcome = match json_u32(text, "mines_outcome").unwrap_or(0) {
            1 => PuzzleOutcome::Won,
            2 => PuzzleOutcome::Lost,
            _ => PuzzleOutcome::Playing,
        };

        // 4. Restore Records
        if let Some(v) = json_u32(text, "rec_nono") {
            self.records.nonogram_solved = v;
        }
        if let Some(v) = json_u32(text, "rec_nono_mask") {
            self.records.nonogram_mask = v;
        }
        if let Some(v) = json_u32(text, "rec_sudo") {
            self.records.sudoku_solved = v;
        }
        if let Some(v) = json_u32(text, "rec_mines") {
            self.records.mines_solved = v;
        }
        if let Some(v) = json_u32(text, "rec_mines_lost") {
            self.records.mines_lost = v;
        }
        if let Some(v) = json_u32(text, "rec_hints") {
            self.records.hints_used = v;
        }

        self.active_game = active;
        self.nono = nono;
        self.sudo = sudo;
        self.mines = mines;
        self.nono_undo.clear();
        self.sudo_undo.clear();
        self.mines_undo.clear();
        self.win_recorded = [
            self.nono.outcome == PuzzleOutcome::Won,
            self.sudo.outcome == PuzzleOutcome::Won,
            self.mines.outcome.is_finished(),
        ];
        Ok(())
    }

    pub fn save_session(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let json = self.serialize_session_json();
        if let Err(e) = fs.write_file(SESSION_PATH, json.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), 0, "session.save", SESSION_PATH, &e);
            return Err(e);
        }
        let _ = self.save_records_silent(fs);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "session.save",
            SESSION_PATH,
            &format!("{} B", json.len()),
        );
        self.status = format!("Saved session -> {SESSION_PATH}");
        Ok(())
    }

    pub fn load_session(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let bytes = match fs.read_file(SESSION_PATH, 64 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "session.load", SESSION_PATH, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 in session file");
                self.sem_log
                    .log_error(now_ms(), 0, "session.load", SESSION_PATH, &err);
                return Err(err);
            }
        };
        if let Err(e) = self.deserialize_session_json(text) {
            self.sem_log
                .log_error(now_ms(), 0, "session.load", SESSION_PATH, &e);
            return Err(e);
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "session.load",
            SESSION_PATH,
            &format!("{} B", bytes.len()),
        );
        self.status = format!("Loaded session <- {SESSION_PATH}");
        Ok(())
    }

    pub fn board_summary_value(&self) -> String {
        let (c, r) = self.cursor();
        match self.active_game {
            GameKind::Nonogram => {
                let (f, t) = self.nono.filled_counts();
                let st = if self.nono.outcome == PuzzleOutcome::Won {
                    "WON"
                } else if self.nono.editing_solution {
                    "EDIT"
                } else {
                    "PLAY"
                };
                format!(
                    "{} | {}% ({f}/{t}) | Cur({c},{r}) | {st}",
                    self.nono.title(),
                    self.nono.progress_pct()
                )
            }
            GameKind::Sudoku => {
                let st = if self.sudo.outcome == PuzzleOutcome::Won {
                    "WON"
                } else if self.sudo.pencil_mode {
                    "NOTES"
                } else {
                    "PLACE"
                };
                format!(
                    "Sudoku {} | {}/81 | Conf:{} | Cur({c},{r}) | {st}",
                    self.sudo.diff.label(),
                    self.sudo.filled_count(),
                    self.sudo.conflict_count()
                )
            }
            GameKind::Minesweeper => {
                let st = match self.mines.outcome {
                    PuzzleOutcome::Playing => "PLAY",
                    PuzzleOutcome::Won => "WON",
                    PuzzleOutcome::Lost => "BOOM",
                };
                format!(
                    "Mines {} | Rem:{} | Clear:{}% | Cur({c},{r}) | {st}",
                    self.mines.density.label(),
                    self.mines.remaining_mines(),
                    self.mines.clear_pct()
                )
            }
        }
    }

    pub fn metric_summary(&self) -> String {
        match self.active_game {
            GameKind::Nonogram => {
                let (f, t) = self.nono.filled_counts();
                format!(
                    "Fill: {f}/{t} ({}%) | Err: {} | Undo: {}",
                    self.nono.progress_pct(),
                    self.nono.active_mistake_count(),
                    self.nono_undo.len()
                )
            }
            GameKind::Sudoku => format!(
                "Fill: {}/81 | Conf: {} | Notes: {} | Undo: {}",
                self.sudo.filled_count(),
                self.sudo.conflict_count(),
                if self.sudo.pencil_mode { "ON" } else { "OFF" },
                self.sudo_undo.len()
            ),
            GameKind::Minesweeper => format!(
                "Mines: {} | Flags: {} | Clear: {}% | Undo: {}",
                self.mines.remaining_mines(),
                self.mines.flag_count(),
                self.mines.clear_pct(),
                self.mines_undo.len()
            ),
        }
    }
}
