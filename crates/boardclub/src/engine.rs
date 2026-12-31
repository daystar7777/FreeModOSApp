//! Unified BoardClub 4-in-1 document controller coordinating Go, Othello, Checkers,
//! Connect 4, AI turns, hints, undo, history scroll, LLM board commands, and SGF/JSON I/O.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use studio_io::FsBackend;

use crate::checkers::{CheckersGame, CHK_COLS};
use crate::connect4::Connect4Game;
use crate::go::{GoAreaScore, GoGame, GoMove, GO_COLS};
use crate::layout::{MAX_CANDIDATES, VISIBLE_HISTORY_ROWS};
use crate::othello::{format_oth_coord, parse_oth_coord, OthelloGame, OTH_COLS};
use crate::persist::{
    deserialize_board_json, export_go_sgf, import_go_sgf, load_stats_from_fs, save_stats_to_fs,
    serialize_board_json, BOARD_JSON_PATH, SGF_PATH,
};
use crate::types::{
    CandidateMove, ClubStats, Difficulty, FocusField, GameKind, GameStatus, MoveEntry, Player,
};

#[derive(Debug, Clone)]
pub struct BoardClubDoc {
    pub active_game: GameKind,
    pub difficulty: Difficulty,
    pub go: GoGame,
    pub othello: OthelloGame,
    pub checkers: CheckersGame,
    pub connect4: Connect4Game,
    pub stats: ClubStats,
    pub stats_recorded: [bool; 4],
    pub show_coords: bool,
    pub show_guides: bool,
    pub hint: Option<CandidateMove>,
    pub history_scroll: usize,
    pub selected_col_filter: Option<u8>,
    pub command_input: String,
    pub focus: FocusField,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl BoardClubDoc {
    /// Initializes BoardClub on the rich tactical mid-game 9x9 Go (Baduk) showcase position.
    pub fn new() -> Self {
        let go = GoGame::new_showcase();
        let othello = OthelloGame::new();
        let checkers = CheckersGame::new();
        let connect4 = Connect4Game::new();
        let mut sem_log = SemanticLogger::new("boardclub");
        sem_log.record(
            0,
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "boardclub",
            "Go 9x9 showcase ready",
        );
        let mut doc = Self {
            active_game: GameKind::Go,
            difficulty: Difficulty::Normal,
            go,
            othello,
            checkers,
            connect4,
            stats: ClubStats::default(),
            stats_recorded: [false; 4],
            show_coords: true,
            show_guides: true,
            hint: None,
            history_scroll: 0,
            selected_col_filter: None,
            command_input: String::new(),
            focus: FocusField::None,
            status: String::from("Go 9x9 tactical mid-game ready - Black to play (Click or 'play F5')"),
            sem_log,
        };
        doc.scroll_history_to_end();
        doc
    }

    pub fn load_stats(&mut self, fs: &dyn FsBackend) {
        self.stats = load_stats_from_fs(fs);
        self.sem_log.log_file(
            0,
            LogActor::App,
            "stats.load",
            crate::persist::STATS_PATH,
            &self.stats_summary_line(),
        );
    }

    pub fn save_stats(&mut self, fs: &mut dyn FsBackend) {
        match save_stats_to_fs(fs, &self.stats) {
            Ok(()) => {
                self.status = String::from("Club stats saved to /home/.appdata/boardclub/stats.json");
                self.sem_log.log_file(
                    0,
                    LogActor::App,
                    "stats.save",
                    crate::persist::STATS_PATH,
                    &self.stats_summary_line(),
                );
            }
            Err(e) => {
                self.sem_log
                    .log_error(0, 0, "stats.save", crate::persist::STATS_PATH, &e);
                self.status = format!("Stats save failed: {e}");
            }
        }
    }

    pub fn reset_stats(&mut self, fs: &mut dyn FsBackend) {
        self.stats.reset_all();
        if let Err(e) = save_stats_to_fs(fs, &self.stats) {
            self.sem_log
                .log_error(0, 0, "stats.reset", crate::persist::STATS_PATH, &e);
        } else {
            self.sem_log.log_file(
                0,
                LogActor::App,
                "stats.reset",
                crate::persist::STATS_PATH,
                "reset to 0-0-0",
            );
        }
        self.status = String::from("Club win/loss/draw stats reset");
    }

    pub fn active_turn(&self) -> Player {
        match self.active_game {
            GameKind::Go => self.go.turn,
            GameKind::Othello => self.othello.turn,
            GameKind::Checkers => self.checkers.turn,
            GameKind::Connect4 => self.connect4.turn,
        }
    }

    pub fn active_status(&self) -> &GameStatus {
        match self.active_game {
            GameKind::Go => &self.go.status,
            GameKind::Othello => &self.othello.status,
            GameKind::Checkers => &self.checkers.status,
            GameKind::Connect4 => &self.connect4.status,
        }
    }

    pub fn active_history(&self) -> &[MoveEntry] {
        match self.active_game {
            GameKind::Go => &self.go.history,
            GameKind::Othello => &self.othello.history,
            GameKind::Checkers => &self.checkers.history,
            GameKind::Connect4 => &self.connect4.history,
        }
    }

    pub fn can_undo(&self) -> bool {
        match self.active_game {
            GameKind::Go => !self.go.undo_stack.is_empty(),
            GameKind::Othello => !self.othello.undo_stack.is_empty(),
            GameKind::Checkers => !self.checkers.undo_stack.is_empty(),
            GameKind::Connect4 => !self.connect4.undo_stack.is_empty(),
        }
    }

    pub fn switch_game(&mut self, kind: GameKind) {
        self.active_game = kind;
        self.hint = None;
        self.selected_col_filter = None;
        self.focus = FocusField::None;
        self.scroll_history_to_end();
        self.status = format!("Switched to {} ({})", kind.title(), self.difficulty.long_label());
    }

    pub fn set_difficulty(&mut self, diff: Difficulty) {
        self.difficulty = diff;
        self.hint = None;
        self.status = format!("Mode: {} on {}", diff.long_label(), self.active_game.tab_label());
    }

    pub fn new_game(&mut self) {
        match self.active_game {
            GameKind::Go => self.go = GoGame::new_empty(),
            GameKind::Othello => self.othello = OthelloGame::new(),
            GameKind::Checkers => self.checkers = CheckersGame::new(),
            GameKind::Connect4 => self.connect4 = Connect4Game::new(),
        }
        self.stats_recorded[self.active_game.index()] = false;
        self.hint = None;
        self.selected_col_filter = None;
        self.history_scroll = 0;
        self.status = format!("Started new {} match", self.active_game.title());
    }

    pub fn load_showcase_for_active(&mut self) {
        match self.active_game {
            GameKind::Go => self.go = GoGame::new_showcase(),
            GameKind::Othello => self.othello = OthelloGame::new_showcase(),
            GameKind::Checkers => self.checkers = CheckersGame::new_showcase(),
            GameKind::Connect4 => self.connect4 = Connect4Game::new_showcase(),
        }
        self.stats_recorded[self.active_game.index()] = false;
        self.hint = None;
        self.selected_col_filter = None;
        self.scroll_history_to_end();
        self.status = format!("Loaded tactical {} showcase position", self.active_game.tab_label());
    }

    pub fn toggle_coords(&mut self) {
        self.show_coords = !self.show_coords;
        self.status = format!("Board coordinates: {}", if self.show_coords { "ON" } else { "OFF" });
    }

    pub fn toggle_guides(&mut self) {
        self.show_guides = !self.show_guides;
        self.status = format!("Move/territory guides: {}", if self.show_guides { "ON" } else { "OFF" });
    }

    pub fn scroll_history_to_end(&mut self) {
        let len = self.active_history().len();
        self.history_scroll = len.saturating_sub(VISIBLE_HISTORY_ROWS);
    }

    pub fn history_first(&mut self) {
        self.history_scroll = 0;
    }

    pub fn history_prev(&mut self) {
        self.history_scroll = self.history_scroll.saturating_sub(2);
    }

    pub fn history_next(&mut self) {
        let max_s = self.active_history().len().saturating_sub(VISIBLE_HISTORY_ROWS);
        self.history_scroll = (self.history_scroll + 2).min(max_s);
    }

    pub fn history_last(&mut self) {
        self.scroll_history_to_end();
    }

    pub fn max_history_scroll(&self) -> usize {
        self.active_history()
            .len()
            .saturating_sub(VISIBLE_HISTORY_ROWS)
    }

    pub fn set_history_scroll(&mut self, pos: usize) {
        let max_s = self.max_history_scroll();
        self.history_scroll = pos.min(max_s);
    }

    pub fn visible_history_slice(&self) -> &[MoveEntry] {
        let h = self.active_history();
        if h.is_empty() {
            return &[];
        }
        let max_s = h.len().saturating_sub(VISIBLE_HISTORY_ROWS);
        let start = self.history_scroll.min(max_s);
        let end = (start + VISIBLE_HISTORY_ROWS).min(h.len());
        &h[start..end]
    }

    /// Top candidate moves (respecting optional column filter for Go/Othello/Checkers).
    pub fn candidate_moves(&self) -> Vec<CandidateMove> {
        let mut list = match self.active_game {
            GameKind::Go => {
                if let Some(col) = self.selected_col_filter {
                    let mut out = Vec::new();
                    for r in 0..9u8 {
                        if self.go.is_legal_place(col, r) {
                            let lbl = GoMove::format_coord(col, r);
                            out.push(CandidateMove {
                                command: format!("play {lbl}"),
                                label: lbl,
                                cell: Some((col, r)),
                                score: 0,
                            });
                        }
                    }
                    out.push(CandidateMove {
                        label: String::from("Pass"),
                        command: String::from("pass"),
                        cell: None,
                        score: -100,
                    });
                    out
                } else {
                    self.go.top_candidates(MAX_CANDIDATES)
                }
            }
            GameKind::Othello => {
                let all = self.othello.top_candidates(MAX_CANDIDATES);
                if let Some(col) = self.selected_col_filter {
                    let filtered: Vec<CandidateMove> = all
                        .iter()
                        .filter(|m| m.cell.map(|c| c.0 == col).unwrap_or(false))
                        .cloned()
                        .collect();
                    if !filtered.is_empty() { filtered } else { all }
                } else {
                    all
                }
            }
            GameKind::Checkers => {
                let all = self.checkers.top_candidates(MAX_CANDIDATES);
                if let Some(col) = self.selected_col_filter {
                    let filtered: Vec<CandidateMove> = all
                        .iter()
                        .filter(|m| {
                            self.checkers
                                .parse_move(&m.command)
                                .map(|cm| cm.from_sq().0 == col)
                                .unwrap_or(false)
                        })
                        .cloned()
                        .collect();
                    if !filtered.is_empty() { filtered } else { all }
                } else {
                    all
                }
            }
            GameKind::Connect4 => self.connect4.top_candidates(MAX_CANDIDATES),
        };
        list.truncate(MAX_CANDIDATES);
        list
    }

    /// Labels for the 9-button quick strip below the board.
    pub fn quick_strip_labels(&self) -> [&'static str; 9] {
        match self.active_game {
            GameKind::Go => ["A", "B", "C", "D", "E", "F", "G", "H", "J"],
            GameKind::Othello => ["A", "B", "C", "D", "E", "F", "G", "H", "All"],
            GameKind::Checkers => ["A", "B", "C", "D", "E", "F", "G", "H", "All"],
            GameKind::Connect4 => ["Drop 1", "Drop 2", "Drop 3", "Drop 4", "Drop 5", "Drop 6", "Drop 7", "Best", "Hint"],
        }
    }

    pub fn handle_quick_strip(&mut self, idx: usize, fs: &mut dyn FsBackend) {
        match self.active_game {
            GameKind::Go => {
                let col = idx.min(8) as u8;
                if self.selected_col_filter == Some(col) {
                    self.selected_col_filter = None;
                    self.status = String::from("Cleared column filter - showing top tactical moves");
                } else {
                    self.selected_col_filter = Some(col);
                    let ch = GO_COLS[col as usize] as char;
                    self.status = format!("Filtered Go quick moves to file {ch} (click again to clear)");
                }
            }
            GameKind::Othello => {
                if idx >= 8 {
                    self.selected_col_filter = None;
                    self.status = String::from("Showing all legal Othello moves");
                } else {
                    let col = idx as u8;
                    self.selected_col_filter = Some(col);
                    let ch = OTH_COLS[col as usize] as char;
                    self.status = format!("Filtered Othello moves to column {ch}");
                }
            }
            GameKind::Checkers => {
                if idx >= 8 {
                    self.selected_col_filter = None;
                    self.status = String::from("Showing all legal Checkers moves");
                } else {
                    let col = idx as u8;
                    self.selected_col_filter = Some(col);
                    // Also auto-select a movable piece in that column if present!
                    let legal = self.checkers.legal_moves();
                    if let Some(m) = legal.iter().find(|m| m.from_sq().0 == col) {
                        self.checkers.selected = Some(m.from_sq());
                    }
                    let ch = CHK_COLS[col as usize] as char;
                    self.status = format!("Focused Checkers column {ch}");
                }
            }
            GameKind::Connect4 => {
                if idx < 7 {
                    let _ = self.play_connect4_col(idx as u8, fs);
                } else if idx == 7 {
                    self.play_ai_step(fs);
                } else {
                    self.compute_hint();
                }
            }
        }
    }

    fn maybe_record_finish(&mut self, fs: &mut dyn FsBackend) {
        let gi = self.active_game.index();
        if self.stats_recorded[gi] {
            return;
        }
        if let GameStatus::Finished { winner, .. } = self.active_status().clone() {
            self.stats_recorded[gi] = true;
            self.stats.record_outcome(self.active_game, winner);
            let _ = save_stats_to_fs(fs, &self.stats);
        }
    }

    fn maybe_run_ai_reply(&mut self, fs: &mut dyn FsBackend) {
        if !self.difficulty.is_ai() || self.active_status().is_finished() {
            return;
        }
        // In vs-AI mode, AI plays Player::P2. Loop handles Othello auto-pass chains safely (bounded <= 4).
        for _ in 0..4 {
            if self.active_status().is_finished() || self.active_turn() != Player::P2 {
                break;
            }
            if !self.execute_one_ai_move(self.difficulty) {
                break;
            }
        }
        self.scroll_history_to_end();
        self.maybe_record_finish(fs);
    }

    fn execute_one_ai_move(&mut self, diff: Difficulty) -> bool {
        match self.active_game {
            GameKind::Go => {
                let mv = self.go.choose_ai_move(diff);
                match self.go.play(mv) {
                    Ok(msg) => {
                        self.status = format!("AI: {msg}");
                        true
                    }
                    Err(_) => false,
                }
            }
            GameKind::Othello => {
                if let Some((c, r)) = self.othello.choose_ai_move(diff) {
                    match self.othello.play(c, r) {
                        Ok(msg) => {
                            self.status = format!("AI: {msg}");
                            true
                        }
                        Err(_) => false,
                    }
                } else {
                    false
                }
            }
            GameKind::Checkers => {
                if let Some(mv) = self.checkers.choose_ai_move(diff) {
                    match self.checkers.play_move(mv) {
                        Ok(msg) => {
                            self.status = format!("AI: {msg}");
                            true
                        }
                        Err(_) => false,
                    }
                } else {
                    false
                }
            }
            GameKind::Connect4 => {
                if let Some(col) = self.connect4.choose_ai_move(diff) {
                    match self.connect4.drop(col) {
                        Ok(msg) => {
                            self.status = format!("AI: {msg}");
                            true
                        }
                        Err(_) => false,
                    }
                } else {
                    false
                }
            }
        }
    }

    /// Ask the AI engine to play a move right now for whoever's turn it is.
    pub fn play_ai_step(&mut self, fs: &mut dyn FsBackend) {
        if self.active_status().is_finished() {
            self.status = String::from("Match finished - click New Game to start again");
            return;
        }
        self.hint = None;
        let ai_diff = if self.difficulty == Difficulty::TwoPlayer {
            Difficulty::Normal
        } else {
            self.difficulty
        };
        if self.execute_one_ai_move(ai_diff) {
            self.scroll_history_to_end();
            self.maybe_record_finish(fs);
            // If player asked AI to step for P1 in vs-AI mode, let P2 also reply if desired?
            // Keeping single AI step per click lets users step through AI-vs-AI cleanly!
        } else {
            self.status = String::from("No legal AI move available");
        }
    }

    /// Compute and highlight the best recommended move via the pure-integer Hard AI evaluator.
    pub fn compute_hint(&mut self) {
        if self.active_status().is_finished() {
            self.hint = None;
            self.status = String::from("Game is finished - no hint available");
            return;
        }
        let hint = match self.active_game {
            GameKind::Go => {
                let mv = self.go.choose_ai_move(Difficulty::Hard);
                match mv {
                    GoMove::Place(c, r) => {
                        let lbl = GoMove::format_coord(c, r);
                        Some(CandidateMove {
                            command: format!("play {lbl}"),
                            label: lbl,
                            cell: Some((c, r)),
                            score: 0,
                        })
                    }
                    GoMove::Pass => Some(CandidateMove {
                        label: String::from("Pass"),
                        command: String::from("pass"),
                        cell: None,
                        score: 0,
                    }),
                }
            }
            GameKind::Othello => self.othello.choose_ai_move(Difficulty::Hard).map(|(c, r)| {
                let lbl = format_oth_coord(c, r);
                CandidateMove {
                    command: format!("play {lbl}"),
                    label: lbl,
                    cell: Some((c, r)),
                    score: 0,
                }
            }),
            GameKind::Checkers => self.checkers.choose_ai_move(Difficulty::Hard).map(|mv| {
                let note = mv.notation();
                let to = mv.to_sq();
                CandidateMove {
                    label: mv.short_label(),
                    command: format!("move {note}"),
                    cell: Some(to),
                    score: 0,
                }
            }),
            GameKind::Connect4 => self.connect4.choose_ai_move(Difficulty::Hard).map(|col| {
                let row = crate::connect4::drop_row(&self.connect4.board, col).unwrap_or(0);
                CandidateMove {
                    label: format!("Col {}", col + 1),
                    command: format!("drop {}", col + 1),
                    cell: Some((col, row)),
                    score: 0,
                }
            }),
        };

        if let Some(ref h) = hint {
            self.status = format!("Hint ({}): try {}", self.active_game.short_code(), h.label);
        } else {
            self.status = String::from("No legal moves for hint");
        }
        self.hint = hint;
    }

    pub fn undo(&mut self) -> bool {
        self.hint = None;
        self.selected_col_filter = None;
        let ai_mode = self.difficulty.is_ai();
        let mut undone = 0usize;

        let did_one = match self.active_game {
            GameKind::Go => self.go.undo_one(),
            GameKind::Othello => self.othello.undo_one(),
            GameKind::Checkers => self.checkers.undo_one(),
            GameKind::Connect4 => self.connect4.undo_one(),
        };
        if !did_one {
            self.status = String::from("Nothing to undo");
            return false;
        }
        undone += 1;

        // In vs-AI mode, if we landed on AI's turn (P2), pop one more ply back to human (P1)
        if ai_mode && self.active_turn() == Player::P2 {
            let extra = match self.active_game {
                GameKind::Go => self.go.undo_one(),
                GameKind::Othello => self.othello.undo_one(),
                GameKind::Checkers => self.checkers.undo_one(),
                GameKind::Connect4 => self.connect4.undo_one(),
            };
            if extra {
                undone += 1;
            }
        }

        if !self.active_status().is_finished() {
            self.stats_recorded[self.active_game.index()] = false;
        }
        self.scroll_history_to_end();
        self.status = format!("Undid {undone} move(s)");
        true
    }

    pub fn pass_turn(&mut self, fs: &mut dyn FsBackend) {
        self.hint = None;
        match self.active_game {
            GameKind::Go => match self.go.play(GoMove::Pass) {
                Ok(msg) => {
                    self.status = msg;
                    self.scroll_history_to_end();
                    self.maybe_record_finish(fs);
                    self.maybe_run_ai_reply(fs);
                }
                Err(e) => self.status = e,
            },
            _ => {
                self.status = format!("Pass is automatic in {}", self.active_game.tab_label());
            }
        }
    }

    pub fn resign(&mut self, fs: &mut dyn FsBackend) {
        if self.active_status().is_finished() {
            self.status = String::from("Game is already finished");
            return;
        }
        let loser = if self.difficulty.is_ai() {
            Player::P1
        } else {
            self.active_turn()
        };
        match self.active_game {
            GameKind::Go => self.go.resign(loser),
            GameKind::Othello => self.othello.resign(loser),
            GameKind::Checkers => self.checkers.resign(loser),
            GameKind::Connect4 => self.connect4.resign(loser),
        }
        self.maybe_record_finish(fs);
        if let GameStatus::Finished { reason, .. } = self.active_status().clone() {
            self.status = reason;
        }
    }

    pub fn click_board_cell(&mut self, c: u8, r: u8, fs: &mut dyn FsBackend) -> bool {
        self.hint = None;
        self.focus = FocusField::None;
        match self.active_game {
            GameKind::Go => match self.go.play(GoMove::Place(c, r)) {
                Ok(msg) => {
                    self.selected_col_filter = None;
                    self.status = msg;
                    self.scroll_history_to_end();
                    self.maybe_record_finish(fs);
                    self.maybe_run_ai_reply(fs);
                    true
                }
                Err(e) => {
                    self.status = e;
                    true
                }
            },
            GameKind::Othello => match self.othello.play(c, r) {
                Ok(msg) => {
                    self.selected_col_filter = None;
                    self.status = msg;
                    self.scroll_history_to_end();
                    self.maybe_record_finish(fs);
                    self.maybe_run_ai_reply(fs);
                    true
                }
                Err(e) => {
                    self.status = e;
                    true
                }
            },
            GameKind::Checkers => match self.checkers.click_square(c, r) {
                Ok((finished_turn, msg)) => {
                    self.status = msg;
                    if finished_turn {
                        self.selected_col_filter = None;
                        self.scroll_history_to_end();
                        self.maybe_record_finish(fs);
                        self.maybe_run_ai_reply(fs);
                    }
                    true
                }
                Err(e) => {
                    self.status = e;
                    true
                }
            },
            GameKind::Connect4 => self.play_connect4_col(c, fs),
        }
    }

    pub fn play_connect4_col(&mut self, col: u8, fs: &mut dyn FsBackend) -> bool {
        self.hint = None;
        match self.connect4.drop(col) {
            Ok(msg) => {
                self.status = msg;
                self.scroll_history_to_end();
                self.maybe_record_finish(fs);
                self.maybe_run_ai_reply(fs);
                true
            }
            Err(e) => {
                self.status = e;
                true
            }
        }
    }

    pub fn invoke_candidate(&mut self, idx: usize, fs: &mut dyn FsBackend) -> bool {
        let cands = self.candidate_moves();
        let Some(c) = cands.get(idx) else {
            return false;
        };
        let cmd = c.command.clone();
        self.exec_board_command(&cmd, fs).is_ok()
    }

    // ========================================================================
    // SGF & `.board.json` File I/O
    // ========================================================================

    pub fn export_sgf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let sgf = export_go_sgf(&self.go, self.difficulty);
        if let Err(e) = fs.write_file(SGF_PATH, sgf.as_bytes()) {
            self.sem_log.log_error(0, 0, "sgf.export", SGF_PATH, &e);
            return Err(e);
        }
        let detail = format!("{} moves ({}B)", self.go.raw_moves.len(), sgf.len());
        self.sem_log
            .log_file(0, LogActor::App, "sgf.export", SGF_PATH, &detail);
        self.status = format!("Exported Go SGF ({} moves) -> {SGF_PATH}", self.go.raw_moves.len());
        Ok(())
    }

    pub fn import_sgf_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let bytes = match fs.read_file(SGF_PATH, 65_536) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(0, 0, "sgf.import", SGF_PATH, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 SGF");
                self.sem_log.log_error(0, 0, "sgf.import", SGF_PATH, &err);
                return Err(err);
            }
        };
        let loaded = match import_go_sgf(text) {
            Ok(g) => g,
            Err(e) => {
                self.sem_log.log_error(0, 0, "sgf.import", SGF_PATH, &e);
                return Err(e);
            }
        };
        let mv_cnt = loaded.raw_moves.len();
        self.go = loaded;
        self.active_game = GameKind::Go;
        self.stats_recorded[GameKind::Go.index()] = self.go.status.is_finished();
        self.hint = None;
        self.selected_col_filter = None;
        self.scroll_history_to_end();
        let detail = format!("{mv_cnt} moves");
        self.sem_log
            .log_file(0, LogActor::App, "sgf.import", SGF_PATH, &detail);
        self.status = format!("Imported Go SGF ({mv_cnt} moves) <- {SGF_PATH}");
        Ok(())
    }

    pub fn save_board_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let json = serialize_board_json(
            self.active_game,
            self.difficulty,
            &self.go,
            &self.othello,
            &self.checkers,
            &self.connect4,
        );
        if let Err(e) = fs.write_file(BOARD_JSON_PATH, json.as_bytes()) {
            self.sem_log
                .log_error(0, 0, "board.save", BOARD_JSON_PATH, &e);
            return Err(e);
        }
        let detail = format!("{}B", json.len());
        self.sem_log
            .log_file(0, LogActor::App, "board.save", BOARD_JSON_PATH, &detail);
        self.status = format!("Saved all 4 boards -> {BOARD_JSON_PATH}");
        Ok(())
    }

    pub fn load_board_json_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let bytes = match fs.read_file(BOARD_JSON_PATH, 131_072) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log
                    .log_error(0, 0, "board.load", BOARD_JSON_PATH, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 JSON");
                self.sem_log
                    .log_error(0, 0, "board.load", BOARD_JSON_PATH, &err);
                return Err(err);
            }
        };
        let payload = match deserialize_board_json(text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log
                    .log_error(0, 0, "board.load", BOARD_JSON_PATH, &e);
                return Err(e);
            }
        };
        self.active_game = payload.active_game;
        self.difficulty = payload.difficulty;
        self.go = payload.go;
        self.othello = payload.othello;
        self.checkers = payload.checkers;
        self.connect4 = payload.connect4;
        self.stats_recorded = [
            self.go.status.is_finished(),
            self.othello.status.is_finished(),
            self.checkers.status.is_finished(),
            self.connect4.status.is_finished(),
        ];
        self.hint = None;
        self.selected_col_filter = None;
        self.scroll_history_to_end();
        self.sem_log.log_file(
            0,
            LogActor::App,
            "board.load",
            BOARD_JSON_PATH,
            self.active_game.tab_label(),
        );
        self.status = format!("Loaded boardclub state <- {BOARD_JSON_PATH}");
        Ok(())
    }

    // ========================================================================
    // Direct Board & Agent Command Parser (LLM / Semantic `SetValue` / Input)
    // ========================================================================

    /// Parses and executes text commands such as:
    /// - `"play D5"`, `"D5"`, `"pass"` (Go / Othello)
    /// - `"drop 3"`, `"col 4"`, `"4"` (Connect 4)
    /// - `"move B3 C4"`, `"B3-C4"`, `"B3xD5"` (Checkers)
    /// - `"hint"`, `"undo"`, `"new"`, `"demo"`, `"ai"`, `"resign"`
    /// - `"switch go|othello|checkers|connect4"`, `"diff easy|normal|hard|2p"`
    /// - `"export sgf"`, `"import sgf"`, `"save"`, `"load"`
    pub fn exec_board_command(&mut self, raw: &str, fs: &mut dyn FsBackend) -> Result<String, String> {
        let cmd = raw.trim();
        if cmd.is_empty() {
            return Err(String::from("Empty command"));
        }
        let lower = cmd.to_ascii_lowercase();

        // Global commands
        if lower == "hint" {
            self.compute_hint();
            return Ok(self.status.clone());
        }
        if lower == "undo" {
            self.undo();
            return Ok(self.status.clone());
        }
        if lower == "new" || lower == "new game" || lower == "reset" {
            self.new_game();
            return Ok(self.status.clone());
        }
        if lower == "demo" || lower == "showcase" {
            self.load_showcase_for_active();
            return Ok(self.status.clone());
        }
        if lower == "ai" || lower == "ai step" || lower == "ai move" {
            self.play_ai_step(fs);
            return Ok(self.status.clone());
        }
        if lower == "resign" {
            self.resign(fs);
            return Ok(self.status.clone());
        }
        if lower == "pass" || lower == "p" {
            self.pass_turn(fs);
            return Ok(self.status.clone());
        }
        if lower == "export sgf" || lower == "sgf" {
            self.export_sgf_to_fs(fs)?;
            return Ok(self.status.clone());
        }
        if lower == "import sgf" {
            self.import_sgf_from_fs(fs)?;
            return Ok(self.status.clone());
        }
        if lower == "save" || lower == "save json" {
            self.save_board_json_to_fs(fs)?;
            return Ok(self.status.clone());
        }
        if lower == "load" || lower == "load json" {
            self.load_board_json_from_fs(fs)?;
            return Ok(self.status.clone());
        }
        if let Some(rest) = lower.strip_prefix("switch ").or_else(|| lower.strip_prefix("game ")) {
            if let Some(kind) = GameKind::from_id(rest) {
                self.switch_game(kind);
                return Ok(self.status.clone());
            }
            return Err(format!("Unknown game '{rest}'"));
        }
        if let Some(rest) = lower.strip_prefix("diff ").or_else(|| lower.strip_prefix("mode ")) {
            if let Some(d) = Difficulty::from_id(rest) {
                self.set_difficulty(d);
                return Ok(self.status.clone());
            }
            return Err(format!("Unknown difficulty '{rest}'"));
        }

        // Game-specific move commands
        match self.active_game {
            GameKind::Go => {
                let arg = lower.strip_prefix("play ").unwrap_or(&lower).trim();
                let mv = GoMove::parse(arg)
                    .ok_or_else(|| format!("Invalid Go move '{cmd}' (use e.g. 'play D5' or 'pass')"))?;
                self.hint = None;
                let msg = self.go.play(mv)?;
                self.selected_col_filter = None;
                self.status = msg;
                self.scroll_history_to_end();
                self.maybe_record_finish(fs);
                self.maybe_run_ai_reply(fs);
                Ok(self.status.clone())
            }
            GameKind::Othello => {
                let arg = lower.strip_prefix("play ").unwrap_or(&lower).trim();
                let (c, r) = parse_oth_coord(arg)
                    .ok_or_else(|| format!("Invalid Othello move '{cmd}' (use e.g. 'play D3')"))?;
                self.hint = None;
                let msg = self.othello.play(c, r)?;
                self.selected_col_filter = None;
                self.status = msg;
                self.scroll_history_to_end();
                self.maybe_record_finish(fs);
                self.maybe_run_ai_reply(fs);
                Ok(self.status.clone())
            }
            GameKind::Checkers => {
                let mv = self
                    .checkers
                    .parse_move(cmd)
                    .ok_or_else(|| format!("Illegal Checkers move '{cmd}' (use e.g. 'move C3 D4')"))?;
                self.hint = None;
                let msg = self.checkers.play_move(mv)?;
                self.selected_col_filter = None;
                self.status = msg;
                self.scroll_history_to_end();
                self.maybe_record_finish(fs);
                self.maybe_run_ai_reply(fs);
                Ok(self.status.clone())
            }
            GameKind::Connect4 => {
                let arg = lower
                    .strip_prefix("drop ")
                    .or_else(|| lower.strip_prefix("col "))
                    .or_else(|| lower.strip_prefix("play "))
                    .unwrap_or(&lower)
                    .trim();
                let col1 = arg
                    .bytes()
                    .next()
                    .and_then(|b| if arg.len() == 1 && (b'1'..=b'7').contains(&b) { Some(b - b'1') } else { None })
                    .ok_or_else(|| format!("Invalid Connect 4 column '{cmd}' (use 'drop 1'..'drop 7')"))?;
                self.hint = None;
                let msg = self.connect4.drop(col1)?;
                self.status = msg;
                self.scroll_history_to_end();
                self.maybe_record_finish(fs);
                self.maybe_run_ai_reply(fs);
                Ok(self.status.clone())
            }
        }
    }

    pub fn board_summary_value(&self) -> String {
        let turn_name = match self.active_turn() {
            Player::P1 => self.active_game.p1_name(),
            Player::P2 => self.active_game.p2_name(),
        };
        let state_str = match self.active_status() {
            GameStatus::InProgress => format!("{turn_name} to move"),
            GameStatus::Finished { reason, .. } => reason.clone(),
        };
        match self.active_game {
            GameKind::Go => {
                let sc = self.go.area_score();
                format!(
                    "Go 9x9 | {} | B:{} W:{} (Cap {}/{}) | {}m",
                    state_str,
                    GoAreaScore::format_half(sc.black_half),
                    GoAreaScore::format_half(sc.white_half),
                    self.go.black_captures,
                    self.go.white_captures,
                    self.go.history.len()
                )
            }
            GameKind::Othello => {
                let (b, w) = self.othello.counts();
                format!(
                    "Othello 8x8 | {} | B:{b} W:{w} | {} legal",
                    state_str,
                    self.othello.legal_moves().len()
                )
            }
            GameKind::Checkers => {
                let (p1, k1, p2, k2) = self.checkers.counts();
                format!(
                    "Checkers 8x8 | {} | R:{p1}({k1}K) S:{p2}({k2}K)",
                    state_str
                )
            }
            GameKind::Connect4 => {
                let (r, y) = self.connect4.disc_counts();
                format!("Connect 4 7x6 | {} | R:{r} Y:{y}", state_str)
            }
        }
    }

    pub fn stats_summary_line(&self) -> String {
        let g = self.stats.get(GameKind::Go);
        let o = self.stats.get(GameKind::Othello);
        let c = self.stats.get(GameKind::Checkers);
        let f = self.stats.get(GameKind::Connect4);
        format!(
            "Go {}-{}-{}  Oth {}-{}-{}  Chk {}-{}-{}  C4 {}-{}-{}",
            g.wins, g.losses, g.draws,
            o.wins, o.losses, o.draws,
            c.wins, c.losses, c.draws,
            f.wins, f.losses, f.draws,
        )
    }
}
