//! Unified CardTable 4-in-1 document engine: owns all 4 classic card games,
//! 24-level undo stack, click-to-select & click-to-place, double-click auto-foundation,
//! smart move execution, text command parser, hints, career stats, and save/load persistence.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{
    parse_adjust_delta, verb_eq, LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL,
};
use studio_io::FsBackend;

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

use crate::blackjack::{format_hand_val, BjPhase, BlackjackState};
use crate::cards::{
    CareerStats, FocusField, GameKind, HintSuggestion, MoveLogEntry, PileRef, SmartAction,
    SmartMove,
};
use crate::freecell::{FreeCellState, FC_CASCADES, FC_CELLS};
use crate::klondike::{KlondikeDraw, KlondikeState, KL_COLS, KL_FOUNDATIONS};
use crate::persist::{
    load_game_from_fs, load_stats_from_fs, save_game_to_fs, save_stats_to_fs, SaveBundle,
    SAVE_PATH, STATS_PATH,
};
use crate::spider::{SpiderMode, SpiderState, SP_COLS};

pub const MAX_UNDO: usize = 24;
pub const MAX_LOG: usize = 32;

#[derive(Debug, Clone)]
pub enum UndoEntry {
    Klondike(KlondikeState),
    FreeCell(FreeCellState),
    Spider(SpiderState),
    Blackjack(BlackjackState, CareerStats),
}

pub struct CardTableDoc {
    pub active_game: GameKind,
    pub seed_counter: u64,
    pub klondike: KlondikeState,
    pub freecell: FreeCellState,
    pub spider: SpiderState,
    pub blackjack: BlackjackState,
    pub selected: Option<PileRef>,
    pub hint: Option<HintSuggestion>,
    pub undo_stack: Vec<Box<UndoEntry>>,
    pub move_log: Vec<MoveLogEntry>,
    pub log_seq: u32,
    pub stats: CareerStats,
    pub focus: FocusField,
    pub command_input: String,
    pub status: String,
    pub log_scroll: usize,
    pub smart_scroll: usize,
    pub sem_log: SemanticLogger,
}

impl CardTableDoc {
    pub fn new() -> Self {
        let stats = CareerStats::default();
        let klondike = KlondikeState::new_opening_showcase();
        let freecell = FreeCellState::new_deal(3001);
        let spider = SpiderState::new_deal(4001, SpiderMode::OneSuit);
        let blackjack = BlackjackState::new_table(5001, stats.bj_bankroll);

        let mut sem_log = SemanticLogger::new("cardtable");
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
            "cardtable",
            "game=klondike deal=#2026",
        );

        let mut doc = Self {
            active_game: GameKind::Klondike,
            seed_counter: 2027,
            klondike,
            freecell,
            spider,
            blackjack,
            selected: None,
            hint: None,
            undo_stack: Vec::new(),
            move_log: Vec::new(),
            log_seq: 0,
            stats,
            focus: FocusField::None,
            command_input: String::new(),
            status: String::from(
                "Klondike Deal #2026 live (AS, 2S, AH on foundations) — Click cards, Hint (H), or Auto (A)",
            ),
            log_scroll: 0,
            smart_scroll: 0,
            sem_log,
        };
        doc.push_log(GameKind::Klondike, String::from("Opening deal #2026 ready (4 moves played)"));
        doc.push_log(GameKind::Klondike, String::from("Try: 6C -> 7H, KD -> Col 1, or QS -> KD"));
        doc
    }

    pub fn load_stats<F: FsBackend>(&mut self, fs: &F) {
        if let Ok(loaded) = load_stats_from_fs(fs) {
            self.stats = loaded;
            if self.blackjack.phase != BjPhase::PlayerTurn {
                self.blackjack.bankroll = self.stats.bj_bankroll;
            }
            self.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "stats.load",
                STATS_PATH,
                &format!("bj_bank=${}", self.stats.bj_bankroll),
            );
        }
    }

    pub fn save_stats<F: FsBackend>(&mut self, fs: &mut F) {
        self.stats.bj_bankroll = self.blackjack.bankroll;
        self.stats.bj_best_bankroll = self.stats.bj_best_bankroll.max(self.blackjack.bankroll);
        match save_stats_to_fs(fs, &self.stats) {
            Ok(()) => {
                self.status = format!("Saved stats to {STATS_PATH}");
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "stats.save",
                    STATS_PATH,
                    &format!("bj_bank=${}", self.stats.bj_bankroll),
                );
            }
            Err(e) => {
                self.status = format!("Stats save failed: {e}");
                self.sem_log
                    .log_error(now_ms(), 0, "stats.save", STATS_PATH, &e);
            }
        }
    }

    pub fn reset_stats<F: FsBackend>(&mut self, fs: &mut F) {
        self.stats = CareerStats::default();
        self.blackjack.bankroll = self.stats.bj_bankroll;
        let _ = save_stats_to_fs(fs, &self.stats);
        self.status = String::from("Career stats & bankroll reset ($1,000)");
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "stats.reset",
            STATS_PATH,
            "bankroll=$1000",
        );
    }

    pub fn save_game<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let bundle = SaveBundle {
            active_game: self.active_game,
            seed_counter: self.seed_counter,
            klondike: self.klondike.clone(),
            freecell: self.freecell.clone(),
            spider: self.spider.clone(),
            blackjack: self.blackjack.clone(),
        };
        if let Err(e) = save_game_to_fs(fs, &bundle) {
            self.sem_log
                .log_error(now_ms(), 0, "game.save", SAVE_PATH, &e);
            return Err(e);
        }
        let _ = save_stats_to_fs(fs, &self.stats);
        self.status = format!("Saved active table to {SAVE_PATH}");
        self.push_log(self.active_game, String::from("Saved game snapshot"));
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "game.save",
            SAVE_PATH,
            self.active_game.tab_label(),
        );
        Ok(())
    }

    pub fn load_game<F: FsBackend>(&mut self, fs: &F) -> Result<(), String> {
        let bundle = match load_game_from_fs(fs) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 0, "game.load", SAVE_PATH, &e);
                return Err(e);
            }
        };
        self.active_game = bundle.active_game;
        self.seed_counter = bundle.seed_counter;
        self.klondike = bundle.klondike;
        self.freecell = bundle.freecell;
        self.spider = bundle.spider;
        self.blackjack = bundle.blackjack;
        self.stats.bj_bankroll = self.blackjack.bankroll;
        self.selected = None;
        self.hint = None;
        self.log_scroll = 0;
        self.smart_scroll = 0;
        self.undo_stack.clear();
        self.status = format!(
            "Loaded {} from {SAVE_PATH}",
            self.active_game.title()
        );
        self.push_log(self.active_game, String::from("Loaded saved game snapshot"));
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "game.load",
            SAVE_PATH,
            self.active_game.tab_label(),
        );
        Ok(())
    }

    fn push_log(&mut self, game: GameKind, text: String) {
        self.log_seq += 1;
        self.move_log.push(MoveLogEntry {
            seq: self.log_seq,
            game,
            text,
        });
        if self.move_log.len() > MAX_LOG {
            let excess = self.move_log.len() - MAX_LOG;
            self.move_log.drain(0..excess);
        }
        let max_scroll = self.move_log.len().saturating_sub(2);
        if self.log_scroll > max_scroll {
            self.log_scroll = max_scroll;
        }
    }

    pub fn recent_logs(&self) -> Vec<MoveLogEntry> {
        let n = self.move_log.len();
        if n == 0 {
            return Vec::new();
        }
        let max_scroll = n.saturating_sub(2);
        let offset = self.log_scroll.min(max_scroll);
        let end = n.saturating_sub(offset);
        let start = end.saturating_sub(2);
        self.move_log[start..end].iter().rev().cloned().collect()
    }

    pub fn visible_smart_moves(&self) -> Vec<SmartMove> {
        let all = self.smart_moves();
        let max_scroll = all.len().saturating_sub(crate::layout::MAX_SMART_MOVES);
        let offset = self.smart_scroll.min(max_scroll);
        all.into_iter()
            .skip(offset)
            .take(crate::layout::MAX_SMART_MOVES)
            .collect()
    }

    pub fn scroll_log(&mut self, raw: &str) -> bool {
        let s = raw.trim();
        if s.is_empty() {
            return false;
        }
        let max_scroll = self.move_log.len().saturating_sub(2);
        if verb_eq(s, "up") || verb_eq(s, "older") {
            self.log_scroll = (self.log_scroll + 1).min(max_scroll);
        } else if verb_eq(s, "down") || verb_eq(s, "newer") {
            self.log_scroll = self.log_scroll.saturating_sub(1);
        } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
            self.log_scroll = (self.log_scroll + 2).min(max_scroll);
        } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
            self.log_scroll = self.log_scroll.saturating_sub(2);
        } else if verb_eq(s, "top") || verb_eq(s, "home") {
            self.log_scroll = 0;
        } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
            self.log_scroll = max_scroll;
        } else if let Some(v) = parse_adjust_delta(s, self.log_scroll as i32, 1, 0, max_scroll as i32) {
            self.log_scroll = v.max(0) as usize;
        } else {
            return false;
        }
        self.status = format!("Move log offset {}/{}", self.log_scroll, max_scroll);
        true
    }

    pub fn scroll_smart(&mut self, raw: &str) -> bool {
        let s = raw.trim();
        if s.is_empty() {
            return false;
        }
        let total = self.smart_moves().len();
        let max_scroll = total.saturating_sub(crate::layout::MAX_SMART_MOVES);
        if verb_eq(s, "up") {
            self.smart_scroll = self.smart_scroll.saturating_sub(1);
        } else if verb_eq(s, "down") {
            self.smart_scroll = (self.smart_scroll + 1).min(max_scroll);
        } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
            self.smart_scroll = self.smart_scroll.saturating_sub(crate::layout::MAX_SMART_MOVES);
        } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
            self.smart_scroll = (self.smart_scroll + crate::layout::MAX_SMART_MOVES).min(max_scroll);
        } else if verb_eq(s, "top") || verb_eq(s, "home") {
            self.smart_scroll = 0;
        } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
            self.smart_scroll = max_scroll;
        } else if let Some(v) = parse_adjust_delta(s, self.smart_scroll as i32, 1, 0, max_scroll as i32) {
            self.smart_scroll = v.max(0) as usize;
        } else {
            return false;
        }
        self.status = format!("Smart moves scroll {}/{}", self.smart_scroll, max_scroll);
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn push_undo(&mut self) {
        let entry = match self.active_game {
            GameKind::Klondike => UndoEntry::Klondike(self.klondike.clone()),
            GameKind::FreeCell => UndoEntry::FreeCell(self.freecell.clone()),
            GameKind::Spider => UndoEntry::Spider(self.spider.clone()),
            GameKind::Blackjack => UndoEntry::Blackjack(self.blackjack.clone(), self.stats.clone()),
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Box::new(entry));
    }

    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        match *entry {
            UndoEntry::Klondike(st) => {
                self.active_game = GameKind::Klondike;
                self.klondike = st;
            }
            UndoEntry::FreeCell(st) => {
                self.active_game = GameKind::FreeCell;
                self.freecell = st;
            }
            UndoEntry::Spider(st) => {
                self.active_game = GameKind::Spider;
                self.spider = st;
            }
            UndoEntry::Blackjack(st, prev_stats) => {
                self.active_game = GameKind::Blackjack;
                self.blackjack = st;
                self.stats = prev_stats;
            }
        }
        self.selected = None;
        self.hint = None;
        self.status = format!("Undid last move ({} left in stack)", self.undo_stack.len());
        true
    }

    pub fn switch_game(&mut self, game: GameKind) {
        if self.active_game != game {
            self.active_game = game;
            self.selected = None;
            self.hint = None;
            self.focus = FocusField::None;
            self.smart_scroll = 0;
            self.status = format!("Switched to {}", game.title());
        }
    }

    fn next_seed(&mut self) -> u64 {
        let s = self.seed_counter;
        self.seed_counter = self.seed_counter.wrapping_add(1);
        s
    }

    pub fn new_deal<F: FsBackend>(&mut self, fs: &mut F) {
        let seed = self.next_seed();
        self.new_deal_with_seed(seed, fs);
    }

    pub fn new_deal_with_seed<F: FsBackend>(&mut self, seed: u64, fs: &mut F) {
        self.selected = None;
        self.hint = None;
        self.smart_scroll = 0;
        match self.active_game {
            GameKind::Klondike => {
                if self.klondike.moves >= 6 && !self.klondike.won {
                    self.stats.klondike.losses += 1;
                    let _ = save_stats_to_fs(fs, &self.stats);
                }
                let draw = self.klondike.draw_mode;
                self.klondike = KlondikeState::new_deal(seed, draw);
                self.undo_stack.clear();
                self.status = format!("New Klondike ({}) deal #{seed}", draw.label());
                self.push_log(GameKind::Klondike, format!("New deal #{seed} ({})", draw.label()));
            }
            GameKind::FreeCell => {
                if self.freecell.moves >= 6 && !self.freecell.won {
                    self.stats.freecell.losses += 1;
                    let _ = save_stats_to_fs(fs, &self.stats);
                }
                let safe = self.freecell.safe_auto;
                self.freecell = FreeCellState::new_deal(seed);
                self.freecell.safe_auto = safe;
                self.undo_stack.clear();
                self.status = format!("New FreeCell deal #{seed} (Supermove x{})", self.freecell.display_supermove_capacity());
                self.push_log(GameKind::FreeCell, format!("New FreeCell deal #{seed}"));
            }
            GameKind::Spider => {
                if self.spider.moves >= 6 && !self.spider.won {
                    self.stats.spider.losses += 1;
                    let _ = save_stats_to_fs(fs, &self.stats);
                }
                let mode = self.spider.mode;
                self.spider = SpiderState::new_deal(seed, mode);
                self.undo_stack.clear();
                self.status = format!("New Spider ({}) deal #{seed}", mode.label());
                self.push_log(GameKind::Spider, format!("New Spider {} #{seed}", mode.label()));
            }
            GameKind::Blackjack => {
                let bank = self.blackjack.bankroll.max(if self.blackjack.bankroll < 25 { 1000 } else { self.blackjack.bankroll });
                self.blackjack = BlackjackState::new_table(seed, bank);
                self.sync_blackjack_stats(false, fs);
                self.undo_stack.clear();
                self.status = format!("Fresh 6-deck Blackjack shoe #{seed} — Bank ${}", self.blackjack.bankroll);
                self.push_log(GameKind::Blackjack, format!("New shoe #{seed}"));
            }
        }
    }

    pub fn set_mode<F: FsBackend>(&mut self, idx: usize, fs: &mut F) {
        self.selected = None;
        self.hint = None;
        match self.active_game {
            GameKind::Klondike => {
                let mode = if idx == 0 { KlondikeDraw::One } else { KlondikeDraw::Three };
                self.klondike.draw_mode = mode;
                self.status = format!("Klondike mode: {}", mode.label());
                self.push_log(GameKind::Klondike, format!("Switched to {}", mode.label()));
            }
            GameKind::FreeCell => {
                self.freecell.safe_auto = idx == 0;
                let lbl = if self.freecell.safe_auto { "Safe Auto" } else { "Fast Auto" };
                self.status = format!("FreeCell auto-foundation: {lbl}");
            }
            GameKind::Spider => {
                let mode = if idx == 0 { SpiderMode::OneSuit } else { SpiderMode::TwoSuit };
                if self.spider.mode != mode {
                    let seed = self.next_seed();
                    self.spider = SpiderState::new_deal(seed, mode);
                    self.undo_stack.clear();
                    self.status = format!("Spider switched to {} (Deal #{seed})", mode.label());
                    self.push_log(GameKind::Spider, format!("Spider {} deal #{seed}", mode.label()));
                } else {
                    self.status = format!("Spider already in {} mode", mode.label());
                }
            }
            GameKind::Blackjack => {
                let delta = if idx == 0 { -25 } else { 25 };
                match self.blackjack.adjust_bet(delta) {
                    Ok(msg) => self.status = msg,
                    Err(e) => self.status = String::from(e),
                }
                let _ = fs;
            }
        }
    }

    pub fn compute_hint(&mut self) {
        let hint = match self.active_game {
            GameKind::Klondike => self.klondike.compute_hint(),
            GameKind::FreeCell => self.freecell.compute_hint(),
            GameKind::Spider => self.spider.compute_hint(),
            GameKind::Blackjack => self.blackjack.compute_hint(),
        };
        match hint {
            Some(h) => {
                self.status = h.description.clone();
                self.hint = Some(h);
            }
            None => {
                self.hint = None;
                self.status = String::from("No legal hints available — try Undo (U) or New Deal (N)");
            }
        }
    }

    fn record_solitaire_win_if_new<F: FsBackend>(&mut self, game: GameKind, was_won: bool, now_won: bool, score: i32, fs: &mut F) {
        if !was_won && now_won {
            let rec = self.stats.record_mut(game);
            rec.wins += 1;
            if score > rec.best_score {
                rec.best_score = score;
            }
            let _ = save_stats_to_fs(fs, &self.stats);
            self.status = format!("VICTORY! {} won with score {}!", game.title(), score);
            self.push_log(game, format!("WON {} (score {score})", game.tab_label()));
        } else if now_won {
            let rec = self.stats.record_mut(game);
            if score > rec.best_score {
                rec.best_score = score;
            }
        }
    }

    fn sync_blackjack_stats<F: FsBackend>(&mut self, round_just_settled: bool, fs: &mut F) {
        self.stats.bj_bankroll = self.blackjack.bankroll;
        if self.blackjack.bankroll > self.stats.bj_best_bankroll {
            self.stats.bj_best_bankroll = self.blackjack.bankroll;
        }
        if self.blackjack.bankroll > self.stats.blackjack.best_score {
            self.stats.blackjack.best_score = self.blackjack.bankroll;
        }
        if round_just_settled {
            match self.blackjack.outcome {
                crate::blackjack::BjOutcome::PlayerBlackjack => {
                    self.stats.blackjack.wins += 1;
                    self.stats.bj_blackjacks += 1;
                }
                crate::blackjack::BjOutcome::PlayerWin | crate::blackjack::BjOutcome::DealerBust => {
                    self.stats.blackjack.wins += 1;
                }
                crate::blackjack::BjOutcome::Push => {
                    self.stats.bj_pushes += 1;
                }
                crate::blackjack::BjOutcome::DealerWin
                | crate::blackjack::BjOutcome::DealerBlackjack
                | crate::blackjack::BjOutcome::PlayerBust => {
                    self.stats.blackjack.losses += 1;
                }
                crate::blackjack::BjOutcome::None => {}
            }
            let _ = save_stats_to_fs(fs, &self.stats);
        }
    }

    /// Auto-Foundation (`A`) or Auto-Best action for the active game.
    pub fn auto_foundation<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.selected = None;
        self.hint = None;
        match self.active_game {
            GameKind::Klondike => {
                if self.klondike.can_auto_complete() {
                    return self.auto_complete(fs);
                }
                let was_won = self.klondike.won;
                self.push_undo();
                if let Some(msg) = self.klondike.auto_foundation_step() {
                    let now_won = self.klondike.won;
                    let score = self.klondike.score;
                    self.status = format!("Auto: {msg}");
                    self.push_log(GameKind::Klondike, msg);
                    self.record_solitaire_win_if_new(GameKind::Klondike, was_won, now_won, score, fs);
                    true
                } else {
                    self.undo_stack.pop();
                    self.status = String::from("No card ready for Foundation");
                    false
                }
            }
            GameKind::FreeCell => {
                if self.freecell.can_auto_complete() {
                    return self.auto_complete(fs);
                }
                let was_won = self.freecell.won;
                self.push_undo();
                let safe = self.freecell.safe_auto;
                let res = self
                    .freecell
                    .auto_foundation_step(safe)
                    .or_else(|| self.freecell.auto_foundation_step(false));
                if let Some(msg) = res {
                    let now_won = self.freecell.won;
                    let score = self.freecell.score;
                    self.status = format!("Auto: {msg}");
                    self.push_log(GameKind::FreeCell, msg);
                    self.record_solitaire_win_if_new(GameKind::FreeCell, was_won, now_won, score, fs);
                    true
                } else {
                    self.undo_stack.pop();
                    self.status = String::from("No card ready for Foundation");
                    false
                }
            }
            GameKind::Spider => {
                let moves = self.spider.smart_moves();
                if let Some(best) = moves.first() {
                    self.execute_smart_action(best.action, fs)
                } else {
                    self.status = String::from("No automatic Spider move available");
                    false
                }
            }
            GameKind::Blackjack => {
                self.compute_hint();
                true
            }
        }
    }

    pub fn auto_complete<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.selected = None;
        self.hint = None;
        match self.active_game {
            GameKind::Klondike => {
                if !self.klondike.can_auto_complete() {
                    self.status = String::from("Reveal all tableau cards & clear stock for Auto-Complete");
                    return false;
                }
                let was_won = self.klondike.won;
                self.push_undo();
                let moved = self.klondike.auto_complete_all();
                if moved > 0 {
                    let now_won = self.klondike.won;
                    let score = self.klondike.score;
                    self.status = format!("Auto-Complete swept {moved} cards to Foundations!");
                    self.push_log(GameKind::Klondike, format!("Auto-Complete ({moved} cards)"));
                    self.record_solitaire_win_if_new(GameKind::Klondike, was_won, now_won, score, fs);
                    true
                } else {
                    self.undo_stack.pop();
                    false
                }
            }
            GameKind::FreeCell => {
                if !self.freecell.can_auto_complete() {
                    self.status = String::from("Cascades must be ordered to Auto-Complete");
                    return false;
                }
                let was_won = self.freecell.won;
                self.push_undo();
                let moved = self.freecell.auto_complete_all();
                if moved > 0 {
                    let now_won = self.freecell.won;
                    let score = self.freecell.score;
                    self.status = format!("Auto-Complete swept {moved} cards to Foundations!");
                    self.push_log(GameKind::FreeCell, format!("Auto-Complete ({moved} cards)"));
                    self.record_solitaire_win_if_new(GameKind::FreeCell, was_won, now_won, score, fs);
                    true
                } else {
                    self.undo_stack.pop();
                    false
                }
            }
            _ => self.auto_foundation(fs),
        }
    }

    pub fn smart_moves(&self) -> Vec<SmartMove> {
        match self.active_game {
            GameKind::Klondike => self.klondike.smart_moves(),
            GameKind::FreeCell => self.freecell.smart_moves(),
            GameKind::Spider => self.spider.smart_moves(),
            GameKind::Blackjack => self.blackjack.smart_moves(),
        }
    }

    pub fn invoke_smart_move<F: FsBackend>(&mut self, idx: usize, fs: &mut F) -> bool {
        let moves = self.visible_smart_moves();
        let Some(m) = moves.get(idx) else {
            return false;
        };
        self.execute_smart_action(m.action, fs)
    }

    pub fn execute_smart_action<F: FsBackend>(&mut self, action: SmartAction, fs: &mut F) -> bool {
        self.selected = None;
        self.hint = None;
        match action {
            SmartAction::KlDraw => {
                self.push_undo();
                match self.klondike.draw_stock() {
                    Ok(msg) => {
                        self.status = msg.clone();
                        self.push_log(GameKind::Klondike, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::KlWasteToFnd(f) => {
                let was_won = self.klondike.won;
                self.push_undo();
                match self.klondike.move_waste_to_foundation(f) {
                    Ok(msg) => {
                        let (now_won, score) = (self.klondike.won, self.klondike.score);
                        self.status = msg.clone();
                        self.push_log(GameKind::Klondike, msg);
                        self.record_solitaire_win_if_new(GameKind::Klondike, was_won, now_won, score, fs);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::KlWasteToCol(d) => {
                self.push_undo();
                match self.klondike.move_waste_to_col(d) {
                    Ok(msg) => {
                        self.status = msg.clone();
                        self.push_log(GameKind::Klondike, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::KlColToFnd(c, f) => {
                let was_won = self.klondike.won;
                self.push_undo();
                match self.klondike.move_col_to_foundation(c, f) {
                    Ok(msg) => {
                        let (now_won, score) = (self.klondike.won, self.klondike.score);
                        self.status = msg.clone();
                        self.push_log(GameKind::Klondike, msg);
                        self.record_solitaire_win_if_new(GameKind::Klondike, was_won, now_won, score, fs);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::KlColToCol(s, idx, d) => {
                self.push_undo();
                match self.klondike.move_col_to_col(s, idx, d) {
                    Ok(msg) => {
                        self.status = msg.clone();
                        self.push_log(GameKind::Klondike, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::KlAutoComplete => self.auto_complete(fs),
            SmartAction::FcFreeToFnd(c, f) => {
                let was_won = self.freecell.won;
                self.push_undo();
                match self.freecell.move_freecell_to_foundation(c, f) {
                    Ok(msg) => {
                        let (now_won, score) = (self.freecell.won, self.freecell.score);
                        self.status = msg.clone();
                        self.push_log(GameKind::FreeCell, msg);
                        self.record_solitaire_win_if_new(GameKind::FreeCell, was_won, now_won, score, fs);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::FcColToFnd(c, f) => {
                let was_won = self.freecell.won;
                self.push_undo();
                match self.freecell.move_col_to_foundation(c, f) {
                    Ok(msg) => {
                        let (now_won, score) = (self.freecell.won, self.freecell.score);
                        self.status = msg.clone();
                        self.push_log(GameKind::FreeCell, msg);
                        self.record_solitaire_win_if_new(GameKind::FreeCell, was_won, now_won, score, fs);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::FcFreeToCol(c, d) => {
                self.push_undo();
                match self.freecell.move_freecell_to_col(c, d) {
                    Ok(msg) => {
                        self.status = msg.clone();
                        self.push_log(GameKind::FreeCell, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::FcColToCol(s, idx, d) => {
                self.push_undo();
                match self.freecell.move_col_to_col(s, idx, d) {
                    Ok(msg) => {
                        self.status = msg.clone();
                        self.push_log(GameKind::FreeCell, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::FcColToFree(s, c) => {
                self.push_undo();
                match self.freecell.move_col_to_freecell(s, c) {
                    Ok(msg) => {
                        self.status = msg.clone();
                        self.push_log(GameKind::FreeCell, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::FcAutoComplete => self.auto_complete(fs),
            SmartAction::SpColToCol(s, idx, d) => {
                let was_won = self.spider.won;
                self.push_undo();
                match self.spider.move_col_to_col(s, idx, d) {
                    Ok(msg) => {
                        let (now_won, score) = (self.spider.won, self.spider.score);
                        self.status = msg.clone();
                        self.push_log(GameKind::Spider, msg);
                        self.record_solitaire_win_if_new(GameKind::Spider, was_won, now_won, score, fs);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::SpDealRow => {
                let was_won = self.spider.won;
                self.push_undo();
                match self.spider.deal_row() {
                    Ok(msg) => {
                        let (now_won, score) = (self.spider.won, self.spider.score);
                        self.status = msg.clone();
                        self.push_log(GameKind::Spider, msg);
                        self.record_solitaire_win_if_new(GameKind::Spider, was_won, now_won, score, fs);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::BjDeal => {
                self.push_undo();
                match self.blackjack.deal_hand() {
                    Ok(msg) => {
                        let settled = self.blackjack.phase == BjPhase::RoundOver;
                        self.sync_blackjack_stats(settled, fs);
                        self.status = msg.clone();
                        self.push_log(GameKind::Blackjack, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::BjHit => {
                self.push_undo();
                match self.blackjack.hit() {
                    Ok(msg) => {
                        let settled = self.blackjack.phase == BjPhase::RoundOver;
                        self.sync_blackjack_stats(settled, fs);
                        self.status = msg.clone();
                        self.push_log(GameKind::Blackjack, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::BjStand => {
                self.push_undo();
                match self.blackjack.stand() {
                    Ok(msg) => {
                        self.sync_blackjack_stats(true, fs);
                        self.status = msg.clone();
                        self.push_log(GameKind::Blackjack, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::BjDouble => {
                self.push_undo();
                match self.blackjack.double_down() {
                    Ok(msg) => {
                        self.sync_blackjack_stats(true, fs);
                        self.status = msg.clone();
                        self.push_log(GameKind::Blackjack, msg);
                        true
                    }
                    Err(e) => {
                        self.undo_stack.pop();
                        self.status = String::from(e);
                        false
                    }
                }
            }
            SmartAction::BjSetBet(amt) => match self.blackjack.set_bet(amt) {
                Ok(msg) => {
                    self.status = msg;
                    true
                }
                Err(e) => {
                    self.status = String::from(e);
                    false
                }
            },
            SmartAction::BjAdjustBet(delta) => match self.blackjack.adjust_bet(delta) {
                Ok(msg) => {
                    self.status = msg;
                    true
                }
                Err(e) => {
                    self.status = String::from(e);
                    false
                }
            },
            SmartAction::BjRebuy => {
                let msg = self.blackjack.rebuy_chips();
                self.sync_blackjack_stats(false, fs);
                self.status = msg.clone();
                self.push_log(GameKind::Blackjack, msg);
                true
            }
        }
    }

    // ========================================================================
    // Direct Pile Click / Select / Place + Double-Click Auto-Foundation
    // ========================================================================

    pub fn click_pile<F: FsBackend>(&mut self, pile: PileRef, fs: &mut F) -> bool {
        self.hint = None;
        match self.active_game {
            GameKind::Klondike => self.click_klondike_pile(pile, fs),
            GameKind::FreeCell => self.click_freecell_pile(pile, fs),
            GameKind::Spider => self.click_spider_pile(pile, fs),
            GameKind::Blackjack => self.click_blackjack_action(pile, fs),
        }
    }

    fn click_klondike_pile<F: FsBackend>(&mut self, pile: PileRef, fs: &mut F) -> bool {
        if pile == PileRef::Stock {
            return self.execute_smart_action(SmartAction::KlDraw, fs);
        }
        if let Some(sel) = self.selected {
            // Clicking same pile deselects
            if sel == pile {
                self.selected = None;
                self.status = String::from("Selection cleared");
                return true;
            }
            // Attempt move from `sel` -> `pile`
            match (sel, pile) {
                (PileRef::Waste, PileRef::Foundation(f)) => {
                    if self.execute_smart_action(SmartAction::KlWasteToFnd(f), fs) {
                        return true;
                    }
                }
                (PileRef::Waste, PileRef::Column(d)) | (PileRef::Waste, PileRef::ColumnCard(d, _)) => {
                    if self.execute_smart_action(SmartAction::KlWasteToCol(d), fs) {
                        return true;
                    }
                }
                (PileRef::ColumnCard(s, idx), PileRef::Foundation(f)) => {
                    if idx + 1 == self.klondike.tableau[s].len()
                        && self.execute_smart_action(SmartAction::KlColToFnd(s, f), fs)
                    {
                        return true;
                    }
                }
                (PileRef::Column(s), PileRef::Foundation(f)) => {
                    if self.execute_smart_action(SmartAction::KlColToFnd(s, f), fs) {
                        return true;
                    }
                }
                (PileRef::ColumnCard(s, idx), PileRef::Column(d))
                | (PileRef::ColumnCard(s, idx), PileRef::ColumnCard(d, _))
                    if s != d =>
                {
                    if self.execute_smart_action(SmartAction::KlColToCol(s, idx, d), fs) {
                        return true;
                    }
                }
                (PileRef::Column(s), PileRef::Column(d))
                | (PileRef::Column(s), PileRef::ColumnCard(d, _))
                    if s != d =>
                {
                    // Find any legal face-up sub-stack in `s` that fits `d`
                    for idx in 0..self.klondike.tableau[s].len() {
                        if self.klondike.tableau[s][idx].face_up
                            && self.klondike.can_place_on_tableau(self.klondike.tableau[s][idx], d)
                        {
                            if self.execute_smart_action(SmartAction::KlColToCol(s, idx, d), fs) {
                                return true;
                            }
                        }
                    }
                }
                (PileRef::Foundation(f), PileRef::Column(d))
                | (PileRef::Foundation(f), PileRef::ColumnCard(d, _)) => {
                    self.push_undo();
                    match self.klondike.move_foundation_to_col(f, d) {
                        Ok(msg) => {
                            self.selected = None;
                            self.status = msg.clone();
                            self.push_log(GameKind::Klondike, msg);
                            return true;
                        }
                        Err(_) => {
                            self.undo_stack.pop();
                        }
                    }
                }
                _ => {}
            }
        }
        // Select the newly clicked source
        match pile {
            PileRef::Waste => {
                if let Some(&c) = self.klondike.waste.last() {
                    self.selected = Some(PileRef::Waste);
                    self.status = format!("Selected Waste {} — click destination column or foundation", c.code());
                    return true;
                }
                self.selected = None;
                self.status = String::from("Waste pile is empty");
                true
            }
            PileRef::Foundation(f) if f < KL_FOUNDATIONS => {
                if let Some(&c) = self.klondike.foundations[f].last() {
                    self.selected = Some(PileRef::Foundation(f));
                    self.status = format!("Selected Foundation {} ({})", f + 1, c.code());
                    return true;
                }
                self.selected = None;
                self.status = format!("Foundation {} is empty (place Ace)", f + 1);
                true
            }
            PileRef::ColumnCard(c, idx) if c < KL_COLS && idx < self.klondike.tableau[c].len() => {
                let card = self.klondike.tableau[c][idx];
                if card.face_up {
                    self.selected = Some(PileRef::ColumnCard(c, idx));
                    let cnt = self.klondike.tableau[c].len() - idx;
                    self.status = format!("Selected Col {} {} ({} card(s))", c + 1, card.code(), cnt);
                } else {
                    self.selected = None;
                    self.status = String::from("Face-down card cannot be moved yet");
                }
                true
            }
            PileRef::Column(c) if c < KL_COLS => {
                if let Some(first_up) = self.klondike.tableau[c].iter().position(|cd| cd.face_up) {
                    let card = self.klondike.tableau[c][first_up];
                    self.selected = Some(PileRef::Column(c));
                    self.status = format!("Selected Col {} ({}..) — click destination", c + 1, card.code());
                } else {
                    self.selected = None;
                    self.status = format!("Col {} is empty (place a King)", c + 1);
                }
                true
            }
            _ => {
                self.selected = None;
                true
            }
        }
    }

    fn click_freecell_pile<F: FsBackend>(&mut self, pile: PileRef, fs: &mut F) -> bool {
        if let Some(sel) = self.selected {
            if sel == pile {
                self.selected = None;
                self.status = String::from("Selection cleared");
                return true;
            }
            match (sel, pile) {
                (PileRef::FreeCell(cell), PileRef::Foundation(f)) => {
                    if self.execute_smart_action(SmartAction::FcFreeToFnd(cell, f), fs) {
                        return true;
                    }
                }
                (PileRef::FreeCell(cell), PileRef::Column(d))
                | (PileRef::FreeCell(cell), PileRef::ColumnCard(d, _)) => {
                    if self.execute_smart_action(SmartAction::FcFreeToCol(cell, d), fs) {
                        return true;
                    }
                }
                (PileRef::ColumnCard(s, idx), PileRef::FreeCell(cell)) => {
                    if idx + 1 == self.freecell.cascades[s].len()
                        && self.execute_smart_action(SmartAction::FcColToFree(s, cell), fs)
                    {
                        return true;
                    }
                }
                (PileRef::Column(s), PileRef::FreeCell(cell)) => {
                    if self.execute_smart_action(SmartAction::FcColToFree(s, cell), fs) {
                        return true;
                    }
                }
                (PileRef::ColumnCard(s, idx), PileRef::Foundation(f)) => {
                    if idx + 1 == self.freecell.cascades[s].len()
                        && self.execute_smart_action(SmartAction::FcColToFnd(s, f), fs)
                    {
                        return true;
                    }
                }
                (PileRef::Column(s), PileRef::Foundation(f)) => {
                    if self.execute_smart_action(SmartAction::FcColToFnd(s, f), fs) {
                        return true;
                    }
                }
                (PileRef::ColumnCard(s, idx), PileRef::Column(d))
                | (PileRef::ColumnCard(s, idx), PileRef::ColumnCard(d, _))
                    if s != d =>
                {
                    if self.execute_smart_action(SmartAction::FcColToCol(s, idx, d), fs) {
                        return true;
                    }
                }
                (PileRef::Column(s), PileRef::Column(d))
                | (PileRef::Column(s), PileRef::ColumnCard(d, _))
                    if s != d =>
                {
                    if let Some(tail_start) = self.freecell.movable_tail_start(s) {
                        let len = self.freecell.cascades[s].len();
                        let cap = self.freecell.max_supermove_to(d);
                        let earliest = len.saturating_sub(cap).max(tail_start);
                        for idx in earliest..len {
                            if self.freecell.can_place_on_cascade(self.freecell.cascades[s][idx], d) {
                                if self.execute_smart_action(SmartAction::FcColToCol(s, idx, d), fs) {
                                    return true;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Otherwise select clicked source
        match pile {
            PileRef::FreeCell(cell) if cell < FC_CELLS => {
                if let Some(c) = self.freecell.freecells[cell] {
                    self.selected = Some(PileRef::FreeCell(cell));
                    self.status = format!("Selected Free Cell {} ({})", cell + 1, c.code());
                } else {
                    self.selected = None;
                    self.status = format!("Free Cell {} is empty", cell + 1);
                }
                true
            }
            PileRef::ColumnCard(c, idx) if c < FC_CASCADES && idx < self.freecell.cascades[c].len() => {
                if FreeCellState::is_valid_alternating_tail(&self.freecell.cascades[c], idx) {
                    let card = self.freecell.cascades[c][idx];
                    let cnt = self.freecell.cascades[c].len() - idx;
                    self.selected = Some(PileRef::ColumnCard(c, idx));
                    self.status = format!("Selected C{} {} (x{})", c + 1, card.code(), cnt);
                } else {
                    // Fall back to selecting the top card of this cascade
                    let top = self.freecell.cascades[c].len() - 1;
                    let card = self.freecell.cascades[c][top];
                    self.selected = Some(PileRef::ColumnCard(c, top));
                    self.status = format!("Selected C{} top {}", c + 1, card.code());
                }
                true
            }
            PileRef::Column(c) if c < FC_CASCADES => {
                if let Some(&top) = self.freecell.cascades[c].last() {
                    self.selected = Some(PileRef::Column(c));
                    self.status = format!("Selected C{} (top {}) — click destination", c + 1, top.code());
                } else {
                    self.selected = None;
                    self.status = format!("Cascade {} is empty", c + 1);
                }
                true
            }
            _ => {
                self.selected = None;
                true
            }
        }
    }

    fn click_spider_pile<F: FsBackend>(&mut self, pile: PileRef, fs: &mut F) -> bool {
        if pile == PileRef::Stock {
            return self.execute_smart_action(SmartAction::SpDealRow, fs);
        }
        if let Some(sel) = self.selected {
            if sel == pile {
                self.selected = None;
                self.status = String::from("Selection cleared");
                return true;
            }
            match (sel, pile) {
                (PileRef::ColumnCard(s, idx), PileRef::Column(d))
                | (PileRef::ColumnCard(s, idx), PileRef::ColumnCard(d, _))
                    if s != d =>
                {
                    if self.execute_smart_action(SmartAction::SpColToCol(s, idx, d), fs) {
                        return true;
                    }
                }
                (PileRef::Column(s), PileRef::Column(d))
                | (PileRef::Column(s), PileRef::ColumnCard(d, _))
                    if s != d =>
                {
                    if let Some(tail_start) = self.spider.movable_tail_start(s) {
                        for idx in tail_start..self.spider.columns[s].len() {
                            if self.spider.can_place_on_col(self.spider.columns[s][idx], d) {
                                if self.execute_smart_action(SmartAction::SpColToCol(s, idx, d), fs) {
                                    return true;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        match pile {
            PileRef::ColumnCard(c, idx) if c < SP_COLS && idx < self.spider.columns[c].len() => {
                let start = if self.spider.is_movable_tail(c, idx) {
                    idx
                } else {
                    match self.spider.movable_tail_start(c) {
                        Some(st) => st,
                        None => {
                            self.selected = None;
                            return true;
                        }
                    }
                };
                let card = self.spider.columns[c][start];
                let cnt = self.spider.columns[c].len() - start;
                self.selected = Some(PileRef::ColumnCard(c, start));
                self.status = format!("Selected C{} {} (x{} same-suit)", c + 1, card.code(), cnt);
                true
            }
            PileRef::Column(c) if c < SP_COLS => {
                if let Some(st) = self.spider.movable_tail_start(c) {
                    let card = self.spider.columns[c][st];
                    self.selected = Some(PileRef::Column(c));
                    self.status = format!("Selected C{} ({}..) — click destination", c + 1, card.code());
                } else {
                    self.selected = None;
                    self.status = format!("Column {} is empty", c + 1);
                }
                true
            }
            _ => {
                self.selected = None;
                true
            }
        }
    }

    fn click_blackjack_action<F: FsBackend>(&mut self, pile: PileRef, fs: &mut F) -> bool {
        match pile {
            PileRef::BjAction(0) => self.execute_smart_action(SmartAction::BjDeal, fs),
            PileRef::BjAction(1) => self.execute_smart_action(SmartAction::BjHit, fs),
            PileRef::BjAction(2) => self.execute_smart_action(SmartAction::BjStand, fs),
            PileRef::BjAction(3) => self.execute_smart_action(SmartAction::BjDouble, fs),
            _ => false,
        }
    }

    /// Double-click / right-click quick move (auto-send card to Foundation or best legal pile).
    pub fn double_click_pile<F: FsBackend>(&mut self, pile: PileRef, fs: &mut F) -> bool {
        self.selected = None;
        self.hint = None;
        match self.active_game {
            GameKind::Klondike => match pile {
                PileRef::Waste => {
                    if let Some(&c) = self.klondike.waste.last() {
                        if let Some(f) = self.klondike.find_foundation_for(c) {
                            return self.execute_smart_action(SmartAction::KlWasteToFnd(f), fs);
                        }
                    }
                    false
                }
                PileRef::Column(c) | PileRef::ColumnCard(c, _) if c < KL_COLS => {
                    if let Some(&card) = self.klondike.tableau[c].last() {
                        if card.face_up {
                            if let Some(f) = self.klondike.find_foundation_for(card) {
                                return self.execute_smart_action(SmartAction::KlColToFnd(c, f), fs);
                            }
                        }
                    }
                    false
                }
                _ => false,
            },
            GameKind::FreeCell => match pile {
                PileRef::FreeCell(cell) if cell < FC_CELLS => {
                    if let Some(card) = self.freecell.freecells[cell] {
                        if let Some(f) = self.freecell.find_foundation_for(card) {
                            return self.execute_smart_action(SmartAction::FcFreeToFnd(cell, f), fs);
                        }
                    }
                    false
                }
                PileRef::Column(c) | PileRef::ColumnCard(c, _) if c < FC_CASCADES => {
                    if let Some(&card) = self.freecell.cascades[c].last() {
                        if let Some(f) = self.freecell.find_foundation_for(card) {
                            return self.execute_smart_action(SmartAction::FcColToFnd(c, f), fs);
                        }
                        if let Some(cell) = self.freecell.first_empty_freecell() {
                            return self.execute_smart_action(SmartAction::FcColToFree(c, cell), fs);
                        }
                    }
                    false
                }
                _ => false,
            },
            GameKind::Spider => match pile {
                PileRef::Column(c) | PileRef::ColumnCard(c, _) if c < SP_COLS => {
                    if let Some(start) = self.spider.movable_tail_start(c) {
                        let base = self.spider.columns[c][start];
                        // Prefer same-suit destination first
                        for d in 0..SP_COLS {
                            if d != c {
                                if let Some(&top) = self.spider.columns[d].last() {
                                    if top.suit == base.suit && top.rank == base.rank + 1 {
                                        return self.execute_smart_action(
                                            SmartAction::SpColToCol(c, start, d),
                                            fs,
                                        );
                                    }
                                }
                            }
                        }
                        for d in 0..SP_COLS {
                            if d != c && self.spider.can_place_on_col(base, d) {
                                return self.execute_smart_action(
                                    SmartAction::SpColToCol(c, start, d),
                                    fs,
                                );
                            }
                        }
                    }
                    false
                }
                _ => false,
            },
            GameKind::Blackjack => false,
        }
    }

    // ========================================================================
    // Quick Strip, Aux Header, Primary Sidebar Actions & Text Command Parser
    // ========================================================================

    pub fn handle_table_aux<F: FsBackend>(&mut self, idx: usize, fs: &mut F) -> bool {
        match (self.active_game, idx) {
            (GameKind::Klondike, 0) => self.execute_smart_action(SmartAction::KlDraw, fs),
            (GameKind::Klondike, _) => self.auto_complete(fs),
            (GameKind::FreeCell, 0) => self.auto_foundation(fs),
            (GameKind::FreeCell, _) => self.auto_complete(fs),
            (GameKind::Spider, 0) => self.execute_smart_action(SmartAction::SpDealRow, fs),
            (GameKind::Spider, _) => self.auto_foundation(fs),
            (GameKind::Blackjack, 0) => self.execute_smart_action(SmartAction::BjDeal, fs),
            (GameKind::Blackjack, _) => self.execute_smart_action(SmartAction::BjRebuy, fs),
        }
    }

    pub fn handle_primary_act<F: FsBackend>(&mut self, idx: usize, fs: &mut F) -> bool {
        match (self.active_game, idx) {
            (GameKind::Klondike, 0) => self.execute_smart_action(SmartAction::KlDraw, fs),
            (GameKind::Klondike, 1) => self.auto_foundation(fs),
            (GameKind::Klondike, _) => self.auto_complete(fs),
            (GameKind::FreeCell, 0) => {
                // Move selected cascade top to empty freecell, or first legal park
                if let Some(PileRef::Column(c)) | Some(PileRef::ColumnCard(c, _)) = self.selected {
                    if let Some(cell) = self.freecell.first_empty_freecell() {
                        return self.execute_smart_action(SmartAction::FcColToFree(c, cell), fs);
                    }
                }
                if let Some(cell) = self.freecell.first_empty_freecell() {
                    if let Some(c) = (0..FC_CASCADES).find(|&i| !self.freecell.cascades[i].is_empty()) {
                        return self.execute_smart_action(SmartAction::FcColToFree(c, cell), fs);
                    }
                }
                self.status = String::from("No empty Free Cell available");
                false
            }
            (GameKind::FreeCell, 1) => self.auto_foundation(fs),
            (GameKind::FreeCell, _) => self.auto_complete(fs),
            (GameKind::Spider, 0) => self.execute_smart_action(SmartAction::SpDealRow, fs),
            (GameKind::Spider, 1) => self.auto_foundation(fs),
            (GameKind::Spider, _) => {
                self.new_deal(fs);
                true
            }
            (GameKind::Blackjack, 0) => {
                if self.blackjack.phase == BjPhase::PlayerTurn {
                    self.execute_smart_action(SmartAction::BjHit, fs)
                } else {
                    self.execute_smart_action(SmartAction::BjDeal, fs)
                }
            }
            (GameKind::Blackjack, 1) => self.execute_smart_action(SmartAction::BjStand, fs),
            (GameKind::Blackjack, _) => self.execute_smart_action(SmartAction::BjDouble, fs),
        }
    }

    pub fn quick_strip_labels(&self) -> [&'static str; 10] {
        match self.active_game {
            GameKind::Klondike => [
                "Draw", "Waste", "Auto-F", "Win!", "Fnd 1", "Fnd 2", "Fnd 3", "Fnd 4", "Clear", "Seed+",
            ],
            GameKind::FreeCell => [
                "ToFree", "Auto-F", "Win!", "Free 1", "Free 2", "Free 3", "Free 4", "Fnd+", "Clear", "Seed+",
            ],
            GameKind::Spider => [
                "Deal10", "Best", "1-Suit", "2-Suit", "Hint", "Undo", "Clear", "Save", "Load", "Seed+",
            ],
            GameKind::Blackjack => [
                "Deal", "Hit", "Stand", "Dbl 2x", "$25", "$50", "$100", "+$25", "-$25", "Rebuy",
            ],
        }
    }

    pub fn handle_quick_strip<F: FsBackend>(&mut self, idx: usize, fs: &mut F) -> bool {
        match self.active_game {
            GameKind::Klondike => match idx {
                0 => self.execute_smart_action(SmartAction::KlDraw, fs),
                1 => self.click_pile(PileRef::Waste, fs),
                2 => self.auto_foundation(fs),
                3 => self.auto_complete(fs),
                4..=7 => self.click_pile(PileRef::Foundation(idx - 4), fs),
                8 => {
                    self.selected = None;
                    self.hint = None;
                    self.status = String::from("Selection cleared");
                    true
                }
                _ => {
                    self.new_deal(fs);
                    true
                }
            },
            GameKind::FreeCell => match idx {
                0 => self.handle_primary_act(0, fs),
                1 => self.auto_foundation(fs),
                2 => self.auto_complete(fs),
                3..=6 => self.click_pile(PileRef::FreeCell(idx - 3), fs),
                7 => self.auto_foundation(fs),
                8 => {
                    self.selected = None;
                    self.hint = None;
                    self.status = String::from("Selection cleared");
                    true
                }
                _ => {
                    self.new_deal(fs);
                    true
                }
            },
            GameKind::Spider => match idx {
                0 => self.execute_smart_action(SmartAction::SpDealRow, fs),
                1 => self.auto_foundation(fs),
                2 => {
                    self.set_mode(0, fs);
                    true
                }
                3 => {
                    self.set_mode(1, fs);
                    true
                }
                4 => {
                    self.compute_hint();
                    true
                }
                5 => self.undo(),
                6 => {
                    self.selected = None;
                    self.hint = None;
                    self.status = String::from("Selection cleared");
                    true
                }
                7 => {
                    let _ = self.save_game(fs);
                    true
                }
                8 => {
                    if let Err(e) = self.load_game(fs) {
                        self.status = format!("Load failed: {e}");
                    }
                    true
                }
                _ => {
                    self.new_deal(fs);
                    true
                }
            },
            GameKind::Blackjack => match idx {
                0 => self.execute_smart_action(SmartAction::BjDeal, fs),
                1 => self.execute_smart_action(SmartAction::BjHit, fs),
                2 => self.execute_smart_action(SmartAction::BjStand, fs),
                3 => self.execute_smart_action(SmartAction::BjDouble, fs),
                4 => self.execute_smart_action(SmartAction::BjSetBet(25), fs),
                5 => self.execute_smart_action(SmartAction::BjSetBet(50), fs),
                6 => self.execute_smart_action(SmartAction::BjSetBet(100), fs),
                7 => self.execute_smart_action(SmartAction::BjAdjustBet(25), fs),
                8 => self.execute_smart_action(SmartAction::BjAdjustBet(-25), fs),
                _ => self.execute_smart_action(SmartAction::BjRebuy, fs),
            },
        }
    }

    /// Execute direct text command (ideal for keyboard power users & LLM agents).
    /// Supports: `draw`, `deal`, `auto`, `hint`, `undo`, `new`, `hit`, `stand`, `double`,
    /// `bet 50`, `rebuy`, `save`, `load`, `w f1`, `w c3`, `c2 c5`, `c1 f2`, `f1 c4`.
    pub fn exec_command<F: FsBackend>(&mut self, raw: &str, fs: &mut F) -> Result<(), String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.compute_hint();
            return Ok(());
        }
        let lower = trimmed.to_ascii_lowercase();
        let parts: Vec<&str> = lower.split_whitespace().collect();
        match parts.as_slice() {
            ["draw"] => {
                match self.active_game {
                    GameKind::Klondike => { self.execute_smart_action(SmartAction::KlDraw, fs); }
                    GameKind::Spider => { self.execute_smart_action(SmartAction::SpDealRow, fs); }
                    GameKind::Blackjack => { self.execute_smart_action(SmartAction::BjDeal, fs); }
                    GameKind::FreeCell => return Err(String::from("FreeCell has no stock pile")),
                }
                Ok(())
            }
            ["deal"] => {
                match self.active_game {
                    GameKind::Blackjack => { self.execute_smart_action(SmartAction::BjDeal, fs); }
                    GameKind::Spider => { self.execute_smart_action(SmartAction::SpDealRow, fs); }
                    GameKind::Klondike => { self.execute_smart_action(SmartAction::KlDraw, fs); }
                    GameKind::FreeCell => { self.new_deal(fs); }
                }
                Ok(())
            }
            ["auto"] => { self.auto_foundation(fs); Ok(()) }
            ["complete"] | ["win"] => { self.auto_complete(fs); Ok(()) }
            ["hint"] => { self.compute_hint(); Ok(()) }
            ["undo"] => { self.undo(); Ok(()) }
            ["new"] => { self.new_deal(fs); Ok(()) }
            ["hit"] => {
                self.switch_game(GameKind::Blackjack);
                self.execute_smart_action(SmartAction::BjHit, fs);
                Ok(())
            }
            ["stand"] => {
                self.switch_game(GameKind::Blackjack);
                self.execute_smart_action(SmartAction::BjStand, fs);
                Ok(())
            }
            ["double"] | ["dbl"] => {
                self.switch_game(GameKind::Blackjack);
                self.execute_smart_action(SmartAction::BjDouble, fs);
                Ok(())
            }
            ["rebuy"] => {
                self.switch_game(GameKind::Blackjack);
                self.execute_smart_action(SmartAction::BjRebuy, fs);
                Ok(())
            }
            ["bet", amt_s] => {
                let amt = amt_s.trim_start_matches('$').parse::<i32>().map_err(|_| String::from("Invalid bet amount"))?;
                self.switch_game(GameKind::Blackjack);
                self.execute_smart_action(SmartAction::BjSetBet(amt), fs);
                Ok(())
            }
            ["save"] => self.save_game(fs),
            ["load"] => self.load_game(fs),
            ["klondike"] | ["freecell"] | ["spider"] | ["blackjack"] => {
                if let Some(g) = GameKind::from_key(parts[0]) {
                    self.switch_game(g);
                }
                Ok(())
            }
            [src, dst] => {
                let p_src = parse_pile_token(src).ok_or_else(|| format!("Unknown source: {src}"))?;
                let p_dst = parse_pile_token(dst).ok_or_else(|| format!("Unknown destination: {dst}"))?;
                self.selected = None;
                self.click_pile(p_src, fs);
                self.click_pile(p_dst, fs);
                Ok(())
            }
            _ => Err(format!("Unknown command: {trimmed}")),
        }
    }

    // ========================================================================
    // HUD & Summary Formatting Helpers
    // ========================================================================

    pub fn banner_text(&self) -> String {
        match self.active_game {
            GameKind::Klondike => format!(
                "Klondike {} | Fnd {}/52 | Moves {} | #{}",
                self.klondike.draw_mode.label(),
                self.klondike.foundation_count(),
                self.klondike.moves,
                self.klondike.seed
            ),
            GameKind::FreeCell => format!(
                "FreeCell | Fnd {}/52 | Super x{} | #{}",
                self.freecell.foundation_count(),
                self.freecell.display_supermove_capacity(),
                self.freecell.seed
            ),
            GameKind::Spider => format!(
                "Spider {} | Runs {}/8 | Deals {} | #{}",
                self.spider.mode.label(),
                self.spider.completed_runs.len(),
                self.spider.deals_remaining(),
                self.spider.seed
            ),
            GameKind::Blackjack => format!(
                "Blackjack AI | Bank ${} | Bet ${} | H17 3:2",
                self.blackjack.bankroll, self.blackjack.bet
            ),
        }
    }

    pub fn metric_1(&self) -> (&'static str, String) {
        match self.active_game {
            GameKind::Klondike => ("SCORE", format!("{}", self.klondike.score)),
            GameKind::FreeCell => ("FOUNDATION", format!("{}/52", self.freecell.foundation_count())),
            GameKind::Spider => ("SCORE", format!("{}", self.spider.score)),
            GameKind::Blackjack => ("BANKROLL", format!("${}", self.blackjack.bankroll)),
        }
    }

    pub fn metric_2(&self) -> (&'static str, String) {
        match self.active_game {
            GameKind::Klondike => ("STOCK / FND", format!("{} / {}", self.klondike.stock.len(), self.klondike.foundation_count())),
            GameKind::FreeCell => ("SUPERMOVE", format!("x{} ({} free)", self.freecell.display_supermove_capacity(), self.freecell.empty_free_count())),
            GameKind::Spider => ("RUNS / STK", format!("{}/8 ({})", self.spider.completed_runs.len(), self.spider.deals_remaining())),
            GameKind::Blackjack => (
                "WAGER",
                if self.blackjack.phase == BjPhase::PlayerTurn {
                    format!("${}", self.blackjack.active_wager)
                } else {
                    format!("${}", self.blackjack.bet)
                },
            ),
        }
    }

    pub fn bj_dealer_summary(&self) -> String {
        if self.blackjack.dealer_hand.is_empty() {
            return String::from("Dealer: Waiting for deal");
        }
        let all_up = self.blackjack.dealer_hand.iter().all(|c| c.face_up);
        let cards_s: Vec<String> = self
            .blackjack
            .dealer_hand
            .iter()
            .map(|c| if c.face_up { c.code() } else { String::from("??") })
            .collect();
        if all_up {
            format!(
                "Dealer ({}): {}",
                format_hand_val(self.blackjack.dealer_full_value()),
                cards_s.join(" ")
            )
        } else {
            format!(
                "Dealer (Showing {}): {}",
                self.blackjack.dealer_visible_value().total,
                cards_s.join(" ")
            )
        }
    }

    pub fn bj_player_summary(&self) -> String {
        if self.blackjack.player_hand.is_empty() {
            return String::from("Player: Choose bet & press Deal");
        }
        let cards_s: Vec<String> = self.blackjack.player_hand.iter().map(|c| c.code()).collect();
        format!(
            "Player ({}): {}",
            format_hand_val(self.blackjack.player_value()),
            cards_s.join(" ")
        )
    }

    pub fn stats_line_1(&self) -> String {
        let r = self.stats.record(self.active_game);
        format!(
            "{}: {}W-{}L | Best {}",
            self.active_game.tab_label(),
            r.wins,
            r.losses,
            r.best_score
        )
    }

    pub fn stats_line_2(&self) -> String {
        format!(
            "BJ Bank ${} | Peak ${} | BJs {}",
            self.stats.bj_bankroll, self.stats.bj_best_bankroll, self.stats.bj_blackjacks
        )
    }
}

fn parse_pile_token(tok: &str) -> Option<PileRef> {
    if tok == "w" || tok == "waste" {
        return Some(PileRef::Waste);
    }
    if tok == "s" || tok == "stock" {
        return Some(PileRef::Stock);
    }
    if let Some(rest) = tok.strip_prefix("fnd").or_else(|| tok.strip_prefix('f')) {
        let n = rest.parse::<usize>().ok()?;
        if (1..=4).contains(&n) {
            return Some(PileRef::Foundation(n - 1));
        }
    }
    if let Some(rest) = tok.strip_prefix("fc").or_else(|| tok.strip_prefix("free")) {
        let n = rest.parse::<usize>().ok()?;
        if (1..=4).contains(&n) {
            return Some(PileRef::FreeCell(n - 1));
        }
    }
    if let Some(rest) = tok.strip_prefix("col").or_else(|| tok.strip_prefix('c')) {
        let n = rest.parse::<usize>().ok()?;
        if (1..=10).contains(&n) {
            return Some(PileRef::Column(n - 1));
        }
    }
    None
}
