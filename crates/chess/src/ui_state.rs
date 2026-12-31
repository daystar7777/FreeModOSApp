//! Cross-target UI state and pure interaction controller for FreeModOS Chess.
//! Compiled on both host (`cargo test`) and bare-metal `target_os = "none"` so
//! all pointer, keyboard, move-input, and Semantic UI logic can be unit-tested.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use app_semantic::SemanticLogger;

use crate::engine::{
    board_theme_name, format_eval_cp, ChessGame, ChessMove, GameOutcome, OpponentMode, PresetKind,
    Square,
};
use crate::layout::{self, Hit, InspectorTab};

pub const MOVE_INPUT_MAX: usize = 92;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Board,
    MoveInput,
    Inspector,
}

#[derive(Debug, Clone)]
pub struct UiState {
    pub game: ChessGame,
    pub selected: Option<Square>,
    pub legal_targets: Vec<ChessMove>,
    pub hint: Option<ChessMove>,
    pub cursor: Option<Square>,
    pub pending_promo: Option<(Square, Square)>,
    pub tab: InspectorTab,
    pub move_scroll: usize,
    pub preset_cursor: usize,
    pub focus: FocusArea,
    pub move_input: String,
    pub status_msg: String,
    pub dirty: bool,
    pub pending_export_pgn: bool,
    pub pending_save: bool,
    pub pending_ai_reply: bool,
    pub sem_log: SemanticLogger,
}

impl UiState {
    pub fn from_game(game: ChessGame, status_msg: String) -> Self {
        let preset_cursor = PresetKind::ALL
            .iter()
            .position(|&p| p == game.preset)
            .unwrap_or(0);
        let mut ui = Self {
            game,
            selected: None,
            legal_targets: Vec::new(),
            hint: None,
            cursor: None,
            pending_promo: None,
            tab: InspectorTab::Moves,
            move_scroll: 0,
            preset_cursor,
            focus: FocusArea::Board,
            move_input: String::new(),
            status_msg,
            dirty: false,
            pending_export_pgn: false,
            pending_save: false,
            pending_ai_reply: false,
            sem_log: SemanticLogger::new("chess"),
        };
        ui.scroll_moves_to_end();
        ui
    }

    pub fn new_default() -> Self {
        Self::from_game(
            ChessGame::from_preset(PresetKind::Italian),
            String::from("Italian Game ready — click a piece, type a move, or press AI Move"),
        )
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.legal_targets.clear();
        self.pending_promo = None;
    }

    pub fn max_move_scroll(&self) -> usize {
        self.game
            .move_row_count()
            .saturating_sub(layout::MOVE_ROWS_VISIBLE)
    }

    pub fn scroll_moves_to_end(&mut self) {
        self.move_scroll = self.max_move_scroll();
    }

    pub fn scroll_up(&mut self, delta: usize) {
        self.move_scroll = self.move_scroll.saturating_sub(delta);
    }

    pub fn scroll_down(&mut self, delta: usize) {
        self.move_scroll = (self.move_scroll + delta).min(self.max_move_scroll());
    }

    pub fn needs_ai_reply(&self) -> bool {
        !self.game.outcome().is_over()
            && self.game.mode.is_ai_side(self.game.position.side_to_move)
    }

    pub fn take_pending_ai_reply(&mut self) -> bool {
        let flag = self.pending_ai_reply;
        self.pending_ai_reply = false;
        flag && self.needs_ai_reply()
    }

    pub fn cycle_focus(&mut self, reverse: bool) {
        self.focus = match (self.focus, reverse) {
            (FocusArea::Board, false) | (FocusArea::Inspector, true) => FocusArea::MoveInput,
            (FocusArea::MoveInput, false) | (FocusArea::Board, true) => FocusArea::Inspector,
            (FocusArea::Inspector, false) | (FocusArea::MoveInput, true) => FocusArea::Board,
        };
        match self.focus {
            FocusArea::Board => {
                if self.cursor.is_none() {
                    self.cursor = self
                        .selected
                        .or_else(|| Square::from_algebraic("e4"))
                        .or(Some(Square(28)));
                }
                if let Some(sq) = self.cursor {
                    self.describe_cursor_square(sq);
                }
            }
            FocusArea::MoveInput => {
                self.status_msg =
                    String::from("Move Input focused — type SAN (d4, Nf3, O-O), UCI (e2e4), or FEN");
            }
            FocusArea::Inspector => {
                self.status_msg = match self.tab {
                    InspectorTab::Moves => {
                        String::from("Inspector: Moves (Left/Right tabs, Up/Down scroll)")
                    }
                    InspectorTab::Openings => {
                        String::from("Inspector: Openings (Up/Down select, Enter load)")
                    }
                    InspectorTab::Pgn => {
                        String::from("Inspector: PGN / FEN (Enter to export PGN)")
                    }
                };
            }
        }
    }

    pub fn describe_cursor_square(&mut self, sq: Square) {
        let alg = sq.to_string_alg();
        if let Some(piece) = self.game.position.piece_at(sq) {
            let moves_n = if piece.side == self.game.position.side_to_move {
                self.game.legal_moves_from(sq).len()
            } else {
                0
            };
            if moves_n > 0 {
                self.status_msg = format!(
                    "Board {alg}: {} {} ({moves_n} legal) — Enter to select",
                    piece.side.name(),
                    piece.kind.name()
                );
            } else {
                self.status_msg = format!(
                    "Board {alg}: {} {}",
                    piece.side.name(),
                    piece.kind.name()
                );
            }
        } else if self.legal_targets.iter().any(|m| m.to == sq) {
            self.status_msg = format!("Board {alg}: Legal destination — Enter to move");
        } else {
            self.status_msg = format!("Board {alg}: Empty square");
        }
    }

    pub fn focus_square(&mut self, sq: Square) {
        self.focus = FocusArea::Board;
        self.cursor = Some(sq);
        self.describe_cursor_square(sq);
    }

    pub fn move_cursor(&mut self, df: i32, dr: i32) {
        self.focus = FocusArea::Board;
        let cur = self.cursor.unwrap_or_else(|| {
            self.selected
                .unwrap_or_else(|| Square::from_algebraic("e4").unwrap_or(Square(28)))
        });
        let (adj_df, adj_dr) = if self.game.flipped { (-df, -dr) } else { (df, dr) };
        let nf = (cur.file() as i32 + adj_df).clamp(0, 7) as u8;
        let nr = (cur.rank() as i32 + adj_dr).clamp(0, 7) as u8;
        if let Some(sq) = Square::from_coords(nf, nr) {
            self.cursor = Some(sq);
            self.describe_cursor_square(sq);
        }
    }

    pub fn select_square(&mut self, sq: Square) {
        if self.game.outcome().is_over() {
            self.clear_selection();
            return;
        }
        if let Some(piece) = self.game.position.piece_at(sq) {
            if piece.side == self.game.position.side_to_move {
                let targets = self.game.legal_moves_from(sq);
                if !targets.is_empty() {
                    self.selected = Some(sq);
                    self.legal_targets = targets;
                    self.status_msg = format!(
                        "Selected {} {} on {} ({} legal moves)",
                        piece.side.name(),
                        piece.kind.name(),
                        sq.to_string_alg(),
                        self.legal_targets.len()
                    );
                    return;
                }
            }
        }
        self.clear_selection();
    }

    /// Attempts a human move or square selection. Returns `true` if a move was committed.
    pub fn click_square(&mut self, sq: Square) -> bool {
        if self.game.outcome().is_over() {
            self.status_msg = String::from("Game over — press New or pick an Opening");
            return false;
        }

        if let Some(from) = self.selected {
            if from == sq {
                self.clear_selection();
                self.status_msg = String::from("Selection cleared");
                return false;
            }
            let matching: Vec<ChessMove> = self
                .legal_targets
                .iter()
                .copied()
                .filter(|m| m.to == sq)
                .collect();
            if matching.len() > 1 && matching[0].promotion.is_some() {
                self.pending_promo = Some((from, sq));
                self.status_msg = String::from("Choose promotion piece (Q / R / B / N)");
                return false;
            } else if let Some(&mv) = matching.first() {
                return self.commit_move(mv, "Played");
            }
        }

        self.select_square(sq);
        false
    }

    pub fn commit_move(&mut self, mv: ChessMove, prefix: &str) -> bool {
        match self.game.play_move(mv) {
            Ok(san) => {
                self.clear_selection();
                self.hint = None;
                self.scroll_moves_to_end();
                self.dirty = true;
                self.status_msg = match self.game.outcome() {
                    GameOutcome::Checkmate(w) => {
                        format!("{prefix} {san} — Checkmate! {} wins", w.name())
                    }
                    GameOutcome::DrawStalemate => format!("{prefix} {san} — Stalemate"),
                    GameOutcome::DrawFiftyMove => format!("{prefix} {san} — Draw (50-move rule)"),
                    GameOutcome::DrawRepetition => {
                        format!("{prefix} {san} — Draw (3x repetition)")
                    }
                    GameOutcome::DrawInsufficientMaterial => {
                        format!("{prefix} {san} — Draw (insufficient material)")
                    }
                    GameOutcome::Ongoing => format!(
                        "{prefix} {san}  •  Eval {}",
                        format_eval_cp(self.game.last_eval_cp)
                    ),
                };
                true
            }
            Err(e) => {
                self.status_msg = e.to_string();
                false
            }
        }
    }

    pub fn perform_ai_move(&mut self, label: &str) -> bool {
        if self.game.outcome().is_over() {
            self.status_msg = String::from("Game is already over — press New");
            return false;
        }
        let res = self.game.run_ai_search();
        if let Some(mv) = res.best_move {
            if self.commit_move(mv, label) {
                if !self.game.outcome().is_over() {
                    if let Some(last) = self.game.history.last() {
                        self.status_msg = format!(
                            "{label} {} (D{}, {} nodes, Eval {})",
                            last.san,
                            res.depth,
                            res.nodes,
                            format_eval_cp(res.white_cp)
                        );
                    }
                }
                return true;
            }
        }
        false
    }

    pub fn compute_hint(&mut self) {
        if self.game.outcome().is_over() {
            self.status_msg = String::from("Game over — no hints available");
            return;
        }
        let res = self.game.run_ai_search();
        if let Some(mv) = res.best_move {
            let legal = self.game.position.legal_moves();
            let san = self.game.position.move_to_san(mv, &legal);
            self.hint = Some(mv);
            self.status_msg = format!(
                "Hint: {} ({} -> {}, Eval {})",
                san,
                mv.from.to_string_alg(),
                mv.to.to_string_alg(),
                format_eval_cp(res.white_cp)
            );
        }
    }

    pub fn toggle_hint(&mut self) {
        if self.hint.is_some() {
            self.hint = None;
            self.status_msg = String::from("Hint cleared");
        } else {
            self.compute_hint();
        }
    }

    pub fn push_move_input_char(&mut self, ch: char) {
        if self.move_input.len() >= MOVE_INPUT_MAX {
            return;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '=' | '+' | '#' | '/' | ' ') {
            self.move_input.push(ch);
        }
    }

    pub fn pop_move_input_char(&mut self) -> bool {
        self.move_input.pop().is_some()
    }

    /// Submits the current `move_input` text as either a FEN position or a SAN/UCI chess move.
    /// Returns `true` if a board move or position change occurred.
    pub fn submit_move_input(&mut self) -> bool {
        let raw = self.move_input.trim().to_string();
        if raw.is_empty() {
            self.status_msg =
                String::from("Enter a move (e.g. d4, Nf3, e2e4, O-O) or FEN string");
            return false;
        }
        if raw.contains('/') {
            if self.game.load_custom_fen(&raw) {
                self.clear_selection();
                self.hint = None;
                self.move_input.clear();
                self.scroll_moves_to_end();
                self.dirty = true;
                self.status_msg = format!(
                    "Loaded custom FEN — {} to move",
                    self.game.position.side_to_move.name()
                );
                return true;
            }
            self.status_msg = String::from("Invalid FEN (need 8 ranks and both kings)");
            return false;
        }
        if self.game.outcome().is_over() {
            self.status_msg = String::from("Game over — press New or pick an Opening");
            return false;
        }
        if let Some(mv) = self.game.position.find_move_from_input(&raw) {
            self.move_input.clear();
            return self.commit_move(mv, "Played");
        }
        self.status_msg = format!(
            "Illegal move '{}' — try SAN (d4, Nf3, O-O) or UCI (e2e4)",
            raw
        );
        false
    }

    /// Directly sets `move_input` (from `SemanticAction::SetValue`) and immediately executes
    /// valid SAN/UCI moves or valid FEN positions. Returns `true` if board state changed.
    pub fn set_move_input_and_eval(&mut self, text: &str) -> bool {
        let clean = app_semantic::sanitize_utf8(text.trim(), MOVE_INPUT_MAX);
        if clean.is_empty() {
            self.move_input.clear();
            self.focus = FocusArea::MoveInput;
            self.status_msg = String::from("Move input cleared");
            return false;
        }
        if clean.contains('/') && self.game.load_custom_fen(&clean) {
            self.clear_selection();
            self.hint = None;
            self.move_input.clear();
            self.scroll_moves_to_end();
            self.dirty = true;
            self.pending_ai_reply = true;
            self.status_msg = format!(
                "Loaded custom FEN — {} to move",
                self.game.position.side_to_move.name()
            );
            return true;
        }
        if !self.game.outcome().is_over() {
            if let Some(mv) = self.game.position.find_move_from_input(&clean) {
                self.move_input.clear();
                let ok = self.commit_move(mv, "Played");
                if ok {
                    self.pending_ai_reply = true;
                }
                return ok;
            }
        }
        self.move_input = clean;
        self.focus = FocusArea::MoveInput;
        self.status_msg = format!(
            "Move input '{}' — press Play or Enter valid SAN/UCI",
            self.move_input
        );
        false
    }

    /// Applies any UI hit action. Returns `true` if the board/mode changed such that
    /// an AI reply should be checked.
    pub fn apply_hit(&mut self, hit: Hit) -> bool {
        let should_ai = self.apply_hit_inner(hit);
        if should_ai {
            self.pending_ai_reply = true;
        }
        should_ai
    }

    fn apply_hit_inner(&mut self, hit: Hit) -> bool {
        match hit {
            Hit::PromoteChoice(kind) => {
                if let Some((from, to)) = self.pending_promo.take() {
                    let mv = ChessMove {
                        from,
                        to,
                        promotion: Some(kind),
                        is_en_passant: false,
                        is_castle: false,
                    };
                    return self.commit_move(mv, "Promoted");
                }
                false
            }
            Hit::PromoteCancel => {
                self.pending_promo = None;
                self.status_msg = String::from("Promotion cancelled");
                false
            }
            Hit::Square(sq) => {
                self.focus = FocusArea::Board;
                self.cursor = None;
                self.click_square(sq)
            }
            Hit::ModeAiBlack => {
                self.game.mode = OpponentMode::AiPlaysBlack;
                self.game.flipped = false;
                self.clear_selection();
                self.dirty = true;
                self.status_msg = String::from("Mode: You play White vs Minimax AI");
                true
            }
            Hit::ModeAiWhite => {
                self.game.mode = OpponentMode::AiPlaysWhite;
                self.game.flipped = true;
                self.clear_selection();
                self.dirty = true;
                self.status_msg = String::from("Mode: You play Black vs Minimax AI");
                true
            }
            Hit::ModeTwoPlayer => {
                self.game.mode = OpponentMode::TwoPlayer;
                self.clear_selection();
                self.dirty = true;
                self.status_msg = String::from("Mode: Local 2-Player pass & play");
                false
            }
            Hit::Depth(d) => {
                self.game.ai_depth = d.clamp(1, 3);
                self.dirty = true;
                self.status_msg = format!("AI search depth set to Depth {}", self.game.ai_depth);
                false
            }
            Hit::Tab(tab) => {
                self.tab = tab;
                self.focus = FocusArea::Inspector;
                self.status_msg = match tab {
                    InspectorTab::Moves => String::from("Viewing Move History"),
                    InspectorTab::Openings => {
                        String::from("Viewing Openings & Puzzles — click or press Enter to load")
                    }
                    InspectorTab::Pgn => String::from("Viewing PGN & FEN Inspector"),
                };
                false
            }
            Hit::ScrollUp => {
                let prev = self.move_scroll;
                self.scroll_up(2);
                self.status_msg = if self.move_scroll != prev {
                    format!("Scrolled move history to row {}", self.move_scroll + 1)
                } else {
                    String::from("At top of move history")
                };
                false
            }
            Hit::ScrollDown => {
                let prev = self.move_scroll;
                self.scroll_down(2);
                self.status_msg = if self.move_scroll != prev {
                    format!("Scrolled move history to row {}", self.move_scroll + 1)
                } else {
                    String::from("At latest move")
                };
                false
            }
            Hit::Preset(preset) => {
                self.game.load_preset(preset);
                self.clear_selection();
                self.hint = None;
                self.move_input.clear();
                self.scroll_moves_to_end();
                self.tab = InspectorTab::Moves;
                self.preset_cursor = PresetKind::ALL
                    .iter()
                    .position(|&p| p == preset)
                    .unwrap_or(0);
                self.dirty = true;
                self.status_msg = format!("Loaded: {}", preset.title());
                true
            }
            Hit::MoveInput => {
                self.focus = FocusArea::MoveInput;
                self.status_msg =
                    String::from("Move Input focused — type SAN (d4, Nf3, O-O), UCI (e2e4), or FEN");
                false
            }
            Hit::BtnPlayMove => self.submit_move_input(),
            Hit::BtnNew => {
                self.game.load_preset(PresetKind::Standard);
                self.clear_selection();
                self.hint = None;
                self.move_input.clear();
                self.scroll_moves_to_end();
                self.preset_cursor = 0;
                self.dirty = true;
                self.status_msg = String::from("Started new standard chess game");
                true
            }
            Hit::BtnUndo => {
                let n = self.game.undo_turn();
                self.clear_selection();
                self.hint = None;
                self.scroll_moves_to_end();
                if n > 0 {
                    self.dirty = true;
                    self.status_msg = format!("Undid {n} ply(s)");
                } else {
                    self.status_msg = String::from("No moves to undo");
                }
                false
            }
            Hit::BtnHint => {
                self.compute_hint();
                false
            }
            Hit::BtnFlip => {
                self.game.flipped = !self.game.flipped;
                self.dirty = true;
                self.status_msg = if self.game.flipped {
                    String::from("Board flipped — Black at bottom")
                } else {
                    String::from("Board flipped — White at bottom")
                };
                false
            }
            Hit::BtnAiMove => self.perform_ai_move("AI played"),
            Hit::BtnPgn => {
                self.tab = InspectorTab::Pgn;
                self.pending_export_pgn = true;
                self.status_msg = String::from("PGN ready in Inspector panel");
                false
            }
            Hit::BtnSave => {
                self.pending_save = true;
                self.dirty = true;
                self.status_msg = String::from("Saved game to /home/.appdata/chess/state.txt");
                false
            }
            Hit::BtnTheme => {
                self.game.board_theme = (self.game.board_theme + 1) % 3;
                self.dirty = true;
                self.status_msg = format!(
                    "Board theme: {}",
                    board_theme_name(self.game.board_theme)
                );
                false
            }
        }
    }
}
