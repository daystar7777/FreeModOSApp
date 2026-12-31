//! CardDeck FSRS core engine: FSRS-5 spaced repetition scheduler, deck/card model,
//! study queue, undo stack, RFC-4180 CSV import/export, persistent state codec,
//! and word wrapping. Compiles cleanly on both host (`std`) and FreeModOS (`no_std`).
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use libm::{exp, pow, round};

/// Cross-target timestamp in milliseconds (pure integer).
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

use crate::layout::{HitContext, Tab, BROWSE_VISIBLE_ROWS};

/// FSRS-5 default parameter vector (19 weights, open-spaced-repetition standard).
pub const FSRS_W: [f64; 19] = [
    0.40255,  // w0: initial stability Again
    1.18385,  // w1: initial stability Hard
    3.173,    // w2: initial stability Good
    15.69105, // w3: initial stability Easy
    7.1949,   // w4: initial difficulty base
    0.5345,   // w5: initial difficulty slope
    1.4604,   // w6: difficulty delta
    0.0046,   // w7: mean reversion weight
    1.54575,  // w8: recall stability exp factor
    0.1192,   // w9: recall stability decay
    1.01925,  // w10: recall retrievability factor
    1.9395,   // w11: forget stability scale
    0.11,     // w12: forget difficulty power
    0.29605,  // w13: forget stability power
    2.2698,   // w14: forget retrievability factor
    0.2315,   // w15: hard penalty
    2.9898,   // w16: easy bonus
    0.51655,  // w17: short-term stability slope
    0.6621,   // w18: short-term stability offset
];

/// FSRS-4.5 / FSRS-5 forgetting curve constants: R(S, S) = (1 + 19/81)^(-0.5) = 0.9.
pub const FSRS_DECAY: f64 = -0.5;
pub const FSRS_FACTOR: f64 = 19.0 / 81.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    New = 0,
    Learning = 1,
    Review = 2,
    Relearning = 3,
}

impl CardState {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::New,
            1 => Self::Learning,
            2 => Self::Review,
            3 => Self::Relearning,
            _ => Self::New,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::New => "NEW",
            Self::Learning => "LEARN",
            Self::Review => "REVIEW",
            Self::Relearning => "RELEARN",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Learning => "Learn",
            Self::Review => "Review",
            Self::Relearning => "Relearn",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl Rating {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Again),
            2 => Some(Self::Hard),
            3 => Some(Self::Good),
            4 => Some(Self::Easy),
            _ => None,
        }
    }

    pub fn grade_f64(self) -> f64 {
        (self as u8) as f64
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Again => "Again",
            Self::Hard => "Hard",
            Self::Good => "Good",
            Self::Easy => "Easy",
        }
    }

    pub fn key_hint(self) -> &'static str {
        match self {
            Self::Again => "1",
            Self::Hard => "2",
            Self::Good => "3",
            Self::Easy => "4",
        }
    }
}

/// Result of projecting or applying one FSRS review.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SchedulePreview {
    pub rating: Rating,
    pub next_state: CardState,
    pub next_stability: f64,
    pub next_difficulty: f64,
    pub interval_days: u32,
    pub intraday_minutes: u32,
}

impl SchedulePreview {
    pub fn format_interval(&self) -> String {
        if self.interval_days == 0 {
            if self.intraday_minutes >= 60 {
                format!("{}h", self.intraday_minutes / 60)
            } else {
                format!("{}m", self.intraday_minutes.max(1))
            }
        } else {
            format_days(self.interval_days)
        }
    }
}

/// FSRS-5 core math functions.
pub mod fsrs {
    use super::*;

    /// Initial stability S_0(G) for a New card.
    pub fn init_stability(rating: Rating) -> f64 {
        let idx = (rating as usize).saturating_sub(1).min(3);
        FSRS_W[idx].max(0.1)
    }

    /// Initial difficulty D_0(G) in [1.0, 10.0].
    pub fn init_difficulty(rating: Rating) -> f64 {
        let g = rating.grade_f64();
        (FSRS_W[4] - exp(FSRS_W[5] * (g - 1.0)) + 1.0).clamp(1.0, 10.0)
    }

    /// Forgetting curve retrievability R(t, S) in (0, 1].
    pub fn retrievability(elapsed_days: f64, stability: f64) -> f64 {
        if stability <= 0.0001 {
            return 0.0;
        }
        let t = elapsed_days.max(0.0);
        pow(1.0 + FSRS_FACTOR * t / stability, FSRS_DECAY).clamp(0.0, 1.0)
    }

    /// Interval in whole days for a target retention `r_d` in [0.70, 0.99].
    pub fn next_interval(stability: f64, desired_retention: f64) -> u32 {
        let r_d = desired_retention.clamp(0.70, 0.99);
        let raw = (stability.max(0.1) / FSRS_FACTOR) * (pow(r_d, 1.0 / FSRS_DECAY) - 1.0);
        let rounded = round(raw);
        if rounded < 1.0 {
            1
        } else if rounded > 36500.0 {
            36500
        } else {
            rounded as u32
        }
    }

    /// Next difficulty with FSRS-5 linear damping and mean reversion toward D_0(Easy).
    pub fn next_difficulty(d: f64, rating: Rating) -> f64 {
        let g = rating.grade_f64();
        let delta_d = -FSRS_W[6] * (g - 3.0);
        let damped = d + delta_d * ((10.0 - d) / 9.0);
        let d0_easy = init_difficulty(Rating::Easy);
        (FSRS_W[7] * d0_easy + (1.0 - FSRS_W[7]) * damped).clamp(1.0, 10.0)
    }

    /// Short-term stability update for same-day reviews.
    pub fn short_term_stability(s: f64, rating: Rating) -> f64 {
        let g = rating.grade_f64();
        (s.max(0.1) * exp(FSRS_W[17] * (g - 3.0 + FSRS_W[18]))).clamp(0.1, 36500.0)
    }

    /// Post-recall stability when a Review card is remembered (Hard / Good / Easy).
    pub fn recall_stability(d: f64, s: f64, r: f64, rating: Rating) -> f64 {
        let s_safe = s.max(0.1);
        let hard_penalty = if rating == Rating::Hard { FSRS_W[15] } else { 1.0 };
        let easy_bonus = if rating == Rating::Easy { FSRS_W[16] } else { 1.0 };
        let growth = exp(FSRS_W[8])
            * (11.0 - d)
            * pow(s_safe, -FSRS_W[9])
            * (exp(FSRS_W[10] * (1.0 - r)) - 1.0)
            * hard_penalty
            * easy_bonus
            + 1.0;
        (s_safe * growth.max(1.0)).clamp(0.1, 36500.0)
    }

    /// Post-lapse stability when a Review card is forgotten (Again).
    pub fn forget_stability(d: f64, s: f64, r: f64) -> f64 {
        let s_safe = s.max(0.1);
        let s_new = FSRS_W[11]
            * pow(d.clamp(1.0, 10.0), -FSRS_W[12])
            * (pow(s_safe + 1.0, FSRS_W[13]) - 1.0)
            * exp(FSRS_W[14] * (1.0 - r));
        s_new.min(s_safe).clamp(0.1, 36500.0)
    }

    /// Compute the projected FSRS-5 transition for `card` on `current_day` with `rating`.
    pub fn schedule(
        card: &Card,
        rating: Rating,
        current_day: u32,
        desired_retention: f64,
    ) -> SchedulePreview {
        match card.state {
            CardState::New => {
                let s = init_stability(rating);
                let d = init_difficulty(rating);
                match rating {
                    Rating::Again => SchedulePreview {
                        rating,
                        next_state: CardState::Learning,
                        next_stability: s,
                        next_difficulty: d,
                        interval_days: 0,
                        intraday_minutes: 1,
                    },
                    Rating::Hard => SchedulePreview {
                        rating,
                        next_state: CardState::Learning,
                        next_stability: s,
                        next_difficulty: d,
                        interval_days: 0,
                        intraday_minutes: 10,
                    },
                    Rating::Good => {
                        let ivl = next_interval(s, desired_retention).max(1);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Review,
                            next_stability: s,
                            next_difficulty: d,
                            interval_days: ivl,
                            intraday_minutes: 0,
                        }
                    }
                    Rating::Easy => {
                        let good_ivl = next_interval(init_stability(Rating::Good), desired_retention);
                        let ivl = next_interval(s, desired_retention).max(good_ivl + 1);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Review,
                            next_stability: s,
                            next_difficulty: d,
                            interval_days: ivl,
                            intraday_minutes: 0,
                        }
                    }
                }
            }
            CardState::Learning | CardState::Relearning => {
                let elapsed = current_day.saturating_sub(card.last_review_day) as f64;
                let s_base = if elapsed < 1.0 {
                    short_term_stability(card.stability.max(0.1), rating)
                } else {
                    let r = retrievability(elapsed, card.stability.max(0.1));
                    if rating == Rating::Again {
                        forget_stability(card.difficulty, card.stability, r)
                    } else {
                        recall_stability(card.difficulty, card.stability, r, rating)
                    }
                };
                let d_next = next_difficulty(card.difficulty, rating);
                match rating {
                    Rating::Again => SchedulePreview {
                        rating,
                        next_state: card.state,
                        next_stability: s_base,
                        next_difficulty: d_next,
                        interval_days: 0,
                        intraday_minutes: 5,
                    },
                    Rating::Hard => SchedulePreview {
                        rating,
                        next_state: card.state,
                        next_stability: s_base,
                        next_difficulty: d_next,
                        interval_days: 0,
                        intraday_minutes: 15,
                    },
                    Rating::Good => {
                        let ivl = next_interval(s_base, desired_retention).max(1);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Review,
                            next_stability: s_base,
                            next_difficulty: d_next,
                            interval_days: ivl,
                            intraday_minutes: 0,
                        }
                    }
                    Rating::Easy => {
                        let s_good = short_term_stability(card.stability.max(0.1), Rating::Good);
                        let good_ivl = next_interval(s_good, desired_retention).max(1);
                        let ivl = next_interval(s_base, desired_retention).max(good_ivl + 1);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Review,
                            next_stability: s_base,
                            next_difficulty: d_next,
                            interval_days: ivl,
                            intraday_minutes: 0,
                        }
                    }
                }
            }
            CardState::Review => {
                let elapsed = current_day.saturating_sub(card.last_review_day).max(1) as f64;
                let r = retrievability(elapsed, card.stability.max(0.1));
                let d_next = next_difficulty(card.difficulty, rating);
                match rating {
                    Rating::Again => {
                        let s_f = forget_stability(card.difficulty, card.stability, r);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Relearning,
                            next_stability: s_f,
                            next_difficulty: d_next,
                            interval_days: 0,
                            intraday_minutes: 10,
                        }
                    }
                    Rating::Hard => {
                        let s_h = recall_stability(card.difficulty, card.stability, r, Rating::Hard);
                        let ivl = next_interval(s_h, desired_retention).max(1);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Review,
                            next_stability: s_h,
                            next_difficulty: d_next,
                            interval_days: ivl,
                            intraday_minutes: 0,
                        }
                    }
                    Rating::Good => {
                        let s_h = recall_stability(card.difficulty, card.stability, r, Rating::Hard);
                        let hard_ivl = next_interval(s_h, desired_retention).max(1);
                        let s_g = recall_stability(card.difficulty, card.stability, r, Rating::Good);
                        let ivl = next_interval(s_g, desired_retention).max(hard_ivl + 1);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Review,
                            next_stability: s_g,
                            next_difficulty: d_next,
                            interval_days: ivl,
                            intraday_minutes: 0,
                        }
                    }
                    Rating::Easy => {
                        let s_h = recall_stability(card.difficulty, card.stability, r, Rating::Hard);
                        let hard_ivl = next_interval(s_h, desired_retention).max(1);
                        let s_g = recall_stability(card.difficulty, card.stability, r, Rating::Good);
                        let good_ivl = next_interval(s_g, desired_retention).max(hard_ivl + 1);
                        let s_e = recall_stability(card.difficulty, card.stability, r, Rating::Easy);
                        let ivl = next_interval(s_e, desired_retention).max(good_ivl + 1);
                        SchedulePreview {
                            rating,
                            next_state: CardState::Review,
                            next_stability: s_e,
                            next_difficulty: d_next,
                            interval_days: ivl,
                            intraday_minutes: 0,
                        }
                    }
                }
            }
        }
    }

    /// Precompute integer permille (0..=1000) retention curve points for pure-integer GUI plotting.
    pub fn retention_curve_permille(stability: f64, max_days: u32, samples: usize) -> Vec<u16> {
        let n = samples.max(2);
        let mut out = Vec::with_capacity(n);
        let denom = (n - 1) as f64;
        let span = max_days.max(1) as f64;
        for i in 0..n {
            let t = (i as f64) * span / denom;
            let r = retrievability(t, stability.max(0.1));
            let pm = round(r * 1000.0).clamp(0.0, 1000.0) as u16;
            out.push(pm);
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct Card {
    pub id: u32,
    pub front: String,
    pub back: String,
    pub hint: String,
    pub state: CardState,
    pub stability: f64,
    pub difficulty: f64,
    pub due_day: u32,
    pub last_review_day: u32,
    pub reps: u32,
    pub lapses: u32,
    pub queue_order: u32,
    pub skip_round: u32,
}

impl Card {
    pub fn new(id: u32, front: &str, back: &str, hint: &str) -> Self {
        Self {
            id,
            front: front.to_string(),
            back: back.to_string(),
            hint: hint.to_string(),
            state: CardState::New,
            stability: 0.0,
            difficulty: 5.0,
            due_day: 0,
            last_review_day: 0,
            reps: 0,
            lapses: 0,
            queue_order: id,
            skip_round: 0,
        }
    }

    pub fn is_due(&self, current_day: u32) -> bool {
        self.state == CardState::New || self.due_day <= current_day
    }

    pub fn is_mature(&self) -> bool {
        self.state == CardState::Review && self.stability >= 21.0
    }

    pub fn current_retrievability_pct(&self, current_day: u32) -> Option<u8> {
        if self.state == CardState::New || self.stability <= 0.05 {
            return None;
        }
        let elapsed = current_day.saturating_sub(self.last_review_day) as f64;
        let r = fsrs::retrievability(elapsed, self.stability);
        Some(round(r * 100.0).clamp(0.0, 100.0) as u8)
    }

    pub fn reset(&mut self, current_day: u32) {
        self.state = CardState::New;
        self.stability = 0.0;
        self.difficulty = 5.0;
        self.due_day = current_day;
        self.last_review_day = current_day;
        self.reps = 0;
        self.lapses = 0;
        self.skip_round = 0;
    }
}

#[derive(Debug, Clone)]
pub struct Deck {
    pub name: String,
    pub accent_idx: u8,
    pub cards: Vec<Card>,
}

impl Deck {
    pub fn counts(&self, current_day: u32) -> DeckCounts {
        let mut c = DeckCounts::default();
        c.total = self.cards.len();
        let mut stab_sum = 0.0;
        let mut diff_sum = 0.0;
        let mut ret_sum = 0.0;
        let mut reviewed_n = 0usize;
        for card in &self.cards {
            match card.state {
                CardState::New => {
                    c.new_due += 1;
                }
                CardState::Learning | CardState::Relearning => {
                    if card.due_day <= current_day {
                        c.learn_due += 1;
                    }
                    c.learning_total += 1;
                }
                CardState::Review => {
                    if card.due_day <= current_day {
                        c.review_due += 1;
                    }
                    if card.is_mature() {
                        c.mature_total += 1;
                    } else {
                        c.young_total += 1;
                    }
                }
            }
            if card.state != CardState::New && card.stability > 0.05 {
                stab_sum += card.stability;
                diff_sum += card.difficulty;
                let elapsed = current_day.saturating_sub(card.last_review_day) as f64;
                ret_sum += fsrs::retrievability(elapsed, card.stability);
                reviewed_n += 1;
            }
        }
        c.due_total = c.new_due + c.learn_due + c.review_due;
        if reviewed_n > 0 {
            c.avg_stability_x10 = round((stab_sum / reviewed_n as f64) * 10.0) as u32;
            c.avg_difficulty_x10 = round((diff_sum / reviewed_n as f64) * 10.0) as u32;
            c.avg_retention_pct = round((ret_sum / reviewed_n as f64) * 100.0).clamp(0.0, 100.0) as u8;
        }
        c
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeckCounts {
    pub total: usize,
    pub due_total: usize,
    pub new_due: usize,
    pub learn_due: usize,
    pub review_due: usize,
    pub learning_total: usize,
    pub young_total: usize,
    pub mature_total: usize,
    pub avg_stability_x10: u32,
    pub avg_difficulty_x10: u32,
    pub avg_retention_pct: u8,
}

#[derive(Debug, Clone)]
pub struct UndoEntry {
    pub deck_idx: usize,
    pub card_idx: usize,
    pub previous_card: Card,
    pub rating: Rating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    NewDeckName,
    BrowseSearch,
    EditorFront,
    EditorBack,
    EditorHint,
    CsvPath,
}

#[derive(Debug, Clone)]
pub struct CardEditor {
    pub active: bool,
    pub editing_card_id: Option<u32>,
    pub front: String,
    pub back: String,
    pub hint: String,
}

impl CardEditor {
    pub fn empty() -> Self {
        Self {
            active: false,
            editing_card_id: None,
            front: String::new(),
            back: String::new(),
            hint: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub decks: Vec<Deck>,
    pub selected_deck: usize,
    pub deck_scroll: usize,
    pub tab: Tab,
    pub current_day: u32,
    pub desired_retention_pct: u8, // 85, 90, or 95
    pub streak_days: u32,
    pub reviewed_today: u32,
    pub ratings_count: [u32; 4], // Again, Hard, Good, Easy
    pub showing_answer: bool,
    pub showing_hint: bool,
    pub next_card_id: u32,
    pub next_queue_order: u32,
    pub undo_stack: Vec<UndoEntry>,
    // Sidebar new deck
    pub adding_deck: bool,
    pub new_deck_buf: String,
    // Browse state
    pub search_query: String,
    pub browse_selected: usize,
    pub browse_scroll: usize,
    pub editor: CardEditor,
    // CSV state
    pub csv_path: String,
    // Focus & status
    pub focus: FocusField,
    pub status_msg: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new_default() -> Self {
        let mut next_id = 1u32;
        let decks = build_starter_decks(&mut next_id);
        let deck_count = decks.len();
        let card_count: usize = decks.iter().map(|d| d.cards.len()).sum();
        let mut sem_log = SemanticLogger::new("carddeck");
        sem_log.record(
            now_ms(),
            app_semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "carddeck",
            &format!("decks={deck_count} cards={card_count} day=1"),
        );
        Self {
            decks,
            selected_deck: 0,
            deck_scroll: 0,
            tab: Tab::Study,
            current_day: 1,
            desired_retention_pct: 90,
            streak_days: 3,
            reviewed_today: 0,
            ratings_count: [1, 2, 7, 3],
            showing_answer: false,
            showing_hint: false,
            next_card_id: next_id,
            next_queue_order: next_id + 100,
            undo_stack: Vec::new(),
            adding_deck: false,
            new_deck_buf: String::new(),
            search_query: String::new(),
            browse_selected: 0,
            browse_scroll: 0,
            editor: CardEditor::empty(),
            csv_path: "/home/.appdata/carddeck/export.csv".to_string(),
            focus: FocusField::None,
            status_msg: "Ready · Press Space or click Show Answer to begin FSRS review".to_string(),
            dirty: false,
            sem_log,
        }
    }

    pub fn desired_retention(&self) -> f64 {
        (self.desired_retention_pct.clamp(75, 97) as f64) / 100.0
    }

    pub fn active_deck(&self) -> Option<&Deck> {
        self.decks.get(self.selected_deck)
    }

    pub fn active_deck_mut(&mut self) -> Option<&mut Deck> {
        self.decks.get_mut(self.selected_deck)
    }

    /// Return the index of the next due card in the active deck (unskipped first, then Learning -> Review -> New).
    pub fn current_study_card_index(&self) -> Option<usize> {
        let deck = self.active_deck()?;
        let mut best: Option<(u32, u8, u32, usize)> = None;
        for (i, card) in deck.cards.iter().enumerate() {
            if !card.is_due(self.current_day) {
                continue;
            }
            let priority = match card.state {
                CardState::Learning | CardState::Relearning => 0,
                CardState::Review => 1,
                CardState::New => 2,
            };
            let key = (card.skip_round, priority, card.queue_order, i);
            if best.is_none_or(|b| key < b) {
                best = Some(key);
            }
        }
        best.map(|b| b.3)
    }

    pub fn current_study_card(&self) -> Option<&Card> {
        let idx = self.current_study_card_index()?;
        self.active_deck()?.cards.get(idx)
    }

    /// Preview all 4 FSRS rating schedules for the active card.
    pub fn current_previews(&self) -> Option<[SchedulePreview; 4]> {
        let card = self.current_study_card()?;
        let r = self.desired_retention();
        Some([
            fsrs::schedule(card, Rating::Again, self.current_day, r),
            fsrs::schedule(card, Rating::Hard, self.current_day, r),
            fsrs::schedule(card, Rating::Good, self.current_day, r),
            fsrs::schedule(card, Rating::Easy, self.current_day, r),
        ])
    }

    pub fn flip_card(&mut self) {
        if self.current_study_card_index().is_some() {
            self.showing_answer = !self.showing_answer;
            if self.showing_answer {
                self.status_msg = "Answer revealed · Rate 1:Again  2:Hard  3:Good  4:Easy".to_string();
            } else {
                self.status_msg = "Returned to question view · Press Space to reveal answer".to_string();
            }
        }
    }

    pub fn toggle_hint(&mut self) {
        if let Some(card) = self.current_study_card() {
            if card.hint.is_empty() {
                self.status_msg = "No hint set for this card".to_string();
            } else {
                self.showing_hint = !self.showing_hint;
                self.status_msg = if self.showing_hint {
                    "Showing card hint".to_string()
                } else {
                    "Hint hidden".to_string()
                };
            }
        }
    }

    pub fn skip_current_card(&mut self) {
        let Some(idx) = self.current_study_card_index() else {
            return;
        };
        let order = self.next_queue_order;
        self.next_queue_order = self.next_queue_order.saturating_add(1);
        if let Some(deck) = self.active_deck_mut() {
            if let Some(card) = deck.cards.get_mut(idx) {
                card.queue_order = order;
                card.skip_round = card.skip_round.saturating_add(1);
            }
        }
        self.showing_answer = false;
        self.showing_hint = false;
        self.status_msg = "Skipped card to end of today's queue".to_string();
    }

    /// Rate the current study card using FSRS-5 and record an undo entry.
    pub fn rate_current(&mut self, rating: Rating) -> bool {
        let Some(card_idx) = self.current_study_card_index() else {
            return false;
        };
        let deck_idx = self.selected_deck;
        let desired_r = self.desired_retention();
        let day = self.current_day;
        let next_order = self.next_queue_order;
        self.next_queue_order = self.next_queue_order.saturating_add(1);

        let Some(deck) = self.decks.get_mut(deck_idx) else {
            return false;
        };
        let Some(card) = deck.cards.get_mut(card_idx) else {
            return false;
        };

        let prev = card.clone();
        let preview = fsrs::schedule(card, rating, day, desired_r);

        if card.state == CardState::Review && rating == Rating::Again {
            card.lapses = card.lapses.saturating_add(1);
        }
        card.reps = card.reps.saturating_add(1);
        card.state = preview.next_state;
        card.stability = preview.next_stability;
        card.difficulty = preview.next_difficulty;
        card.last_review_day = day;
        card.due_day = day.saturating_add(preview.interval_days);
        card.queue_order = next_order;
        card.skip_round = 0;

        let ivl_str = preview.format_interval();
        let stab_str = format_tenths(preview.next_stability);
        let diff_str = format_tenths(preview.next_difficulty);

        self.undo_stack.push(UndoEntry {
            deck_idx,
            card_idx,
            previous_card: prev,
            rating,
        });
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }

        self.reviewed_today = self.reviewed_today.saturating_add(1);
        let r_idx = (rating as usize).saturating_sub(1).min(3);
        self.ratings_count[r_idx] = self.ratings_count[r_idx].saturating_add(1);
        self.showing_answer = false;
        self.showing_hint = false;
        self.dirty = true;
        self.status_msg = format!(
            "Rated {} -> next in {} (S={}d, D={})",
            rating.label(),
            ivl_str,
            stab_str,
            diff_str
        );
        true
    }

    pub fn undo_last_review(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            self.status_msg = "Nothing to undo".to_string();
            return false;
        };
        let target_id = entry.previous_card.id;
        let mut restored = false;
        if let Some(deck) = self.decks.get_mut(entry.deck_idx) {
            if let Some(card) = deck.cards.iter_mut().find(|c| c.id == target_id) {
                *card = entry.previous_card;
                restored = true;
            } else if let Some(card) = deck.cards.get_mut(entry.card_idx) {
                if card.id == target_id {
                    *card = entry.previous_card;
                    restored = true;
                }
            }
        }
        if !restored {
            self.status_msg = "Reviewed card was deleted; skipped undo entry".to_string();
            return false;
        }
        self.selected_deck = entry.deck_idx.min(self.decks.len().saturating_sub(1));
        self.clamp_deck_scroll();
        self.reviewed_today = self.reviewed_today.saturating_sub(1);
        let r_idx = (entry.rating as usize).saturating_sub(1).min(3);
        self.ratings_count[r_idx] = self.ratings_count[r_idx].saturating_sub(1);
        self.showing_answer = false;
        self.showing_hint = false;
        self.tab = Tab::Study;
        self.focus = FocusField::None;
        self.dirty = true;
        self.status_msg = format!("Undid {} rating · Card restored to queue", entry.rating.label());
        true
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.focus = FocusField::None;
        self.status_msg = format!("Switched to {} view", tab.label());
    }

    pub fn toggle_adding_deck(&mut self) {
        self.adding_deck = !self.adding_deck;
        if self.adding_deck {
            self.new_deck_buf.clear();
            self.focus = FocusField::NewDeckName;
            self.status_msg = "Enter new deck name · Press Enter to create, Esc to cancel".to_string();
        } else {
            if self.focus == FocusField::NewDeckName {
                self.focus = FocusField::None;
            }
            self.status_msg = "Closed new deck form".to_string();
        }
        self.clamp_deck_scroll();
    }

    pub fn clamp_deck_scroll(&mut self) {
        let max_vis = if self.adding_deck { 4 } else { 5 };
        if self.decks.len() <= max_vis {
            self.deck_scroll = 0;
            return;
        }
        let max_scroll = self.decks.len() - max_vis;
        if self.selected_deck < self.deck_scroll {
            self.deck_scroll = self.selected_deck;
        } else if self.selected_deck >= self.deck_scroll + max_vis {
            self.deck_scroll = self.selected_deck + 1 - max_vis;
        }
        if self.deck_scroll > max_scroll {
            self.deck_scroll = max_scroll;
        }
    }

    pub fn select_deck(&mut self, idx: usize) {
        if idx < self.decks.len() {
            self.selected_deck = idx;
            self.clamp_deck_scroll();
            self.showing_answer = false;
            self.showing_hint = false;
            self.browse_selected = 0;
            self.browse_scroll = 0;
            self.editor.active = false;
            if let Some(deck) = self.decks.get(idx) {
                let due = deck.counts(self.current_day).due_total;
                self.status_msg = format!(
                    "Selected deck \"{}\" ({} due / {} total)",
                    deck.name,
                    due,
                    deck.cards.len()
                );
            }
        }
    }

    pub fn advance_day(&mut self) {
        self.current_day = self.current_day.saturating_add(1);
        self.streak_days = self.streak_days.saturating_add(1);
        self.reviewed_today = 0;
        self.showing_answer = false;
        self.showing_hint = false;
        self.dirty = true;
        let due_all = self.total_due_all_decks();
        self.status_msg = format!(
            "Advanced to Study Day {} · {} due across all decks",
            self.current_day,
            format_count(due_all, "card", "cards")
        );
    }

    pub fn cram_active_deck(&mut self) {
        let day = self.current_day;
        let mut count = 0usize;
        if let Some(deck) = self.active_deck_mut() {
            for card in &mut deck.cards {
                if card.due_day > day {
                    card.due_day = day;
                    count += 1;
                }
            }
        }
        self.showing_answer = false;
        self.showing_hint = false;
        self.dirty = true;
        self.status_msg = format!(
            "Pulled {} into today's cram queue",
            format_count(count, "upcoming card", "upcoming cards")
        );
    }

    pub fn reset_active_deck(&mut self) {
        let day = self.current_day;
        let mut count = 0usize;
        if let Some(deck) = self.active_deck_mut() {
            for card in &mut deck.cards {
                card.reset(day);
                count += 1;
            }
        }
        self.showing_answer = false;
        self.showing_hint = false;
        self.dirty = true;
        self.status_msg = format!(
            "Reset FSRS progress for {} in deck",
            format_count(count, "card", "cards")
        );
    }

    pub fn set_retention_pct(&mut self, pct: u8) {
        let clamped = match pct {
            85 => 85,
            95 => 95,
            _ => 90,
        };
        self.desired_retention_pct = clamped;
        self.dirty = true;
        self.status_msg = format!("FSRS target retention set to {}% (intervals recalculated)", clamped);
    }

    pub fn create_new_deck(&mut self) -> bool {
        let name = self.new_deck_buf.trim().to_string();
        if name.is_empty() {
            self.status_msg = "Enter a deck name first".to_string();
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::NODE_BTN_NEW_DECK_CONFIRM,
                "deck.new",
                "name",
                "empty deck name",
            );
            return false;
        }
        let accent = (self.decks.len() % 5) as u8;
        self.decks.push(Deck {
            name: name.clone(),
            accent_idx: accent,
            cards: Vec::new(),
        });
        self.selected_deck = self.decks.len() - 1;
        self.adding_deck = false;
        self.new_deck_buf.clear();
        self.focus = FocusField::None;
        self.clamp_deck_scroll();
        self.browse_selected = 0;
        self.browse_scroll = 0;
        self.editor.active = false;
        self.showing_answer = false;
        self.showing_hint = false;
        self.dirty = true;
        self.status_msg = format!("Created deck \"{}\" · Use + Card or CSV Import to add cards", name);
        true
    }

    pub fn scroll_decks(&mut self, delta: i32) {
        let max_vis = if self.adding_deck { 4 } else { 5 };
        let max_scroll = self.decks.len().saturating_sub(max_vis);
        if delta < 0 {
            self.deck_scroll = self.deck_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.deck_scroll = (self.deck_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn scroll_browse(&mut self, delta: i32) {
        let total = self.filtered_card_indices().len();
        let max_scroll = total.saturating_sub(BROWSE_VISIBLE_ROWS);
        if delta < 0 {
            self.browse_scroll = self.browse_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.browse_scroll = (self.browse_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn resolve_deck_index(&self, spec: &str) -> Option<usize> {
        let s = spec.trim();
        if s.is_empty() {
            return None;
        }
        if let Ok(idx) = s.parse::<usize>() {
            return (idx < self.decks.len()).then_some(idx);
        }
        let needle = s.to_ascii_lowercase();
        self.decks
            .iter()
            .position(|d| d.name.to_ascii_lowercase().contains(&needle))
    }

    pub fn add_card_direct(&mut self, front: &str, back: &str, hint: &str) -> Option<u32> {
        let f = front.trim();
        let b = back.trim();
        let h = hint.trim();
        if f.is_empty() || b.is_empty() {
            self.status_msg = "Both Front and Back text are required".to_string();
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::NODE_BTN_EDITOR_SAVE,
                "card.add",
                "card",
                "missing front or back",
            );
            return None;
        }
        let id = self.next_card_id;
        self.next_card_id = self.next_card_id.saturating_add(1);
        let mut card = Card::new(id, f, b, h);
        card.due_day = self.current_day;
        if let Some(deck) = self.active_deck_mut() {
            deck.cards.push(card);
        } else {
            return None;
        }
        let total = self.filtered_card_indices().len();
        if total > 0 {
            self.browse_selected = total - 1;
            self.clamp_browse_scroll(total);
        }
        self.dirty = true;
        self.status_msg = format!("Added card #{id} to active deck");
        Some(id)
    }

    pub fn edit_selected_card_direct(
        &mut self,
        front: Option<&str>,
        back: Option<&str>,
        hint: Option<&str>,
    ) -> bool {
        let indices = self.filtered_card_indices();
        let Some(&card_idx) = indices.get(self.browse_selected) else {
            self.status_msg = "No card selected to edit".to_string();
            return false;
        };
        let Some(card) = self.active_deck_mut().and_then(|d| d.cards.get_mut(card_idx)) else {
            return false;
        };
        if let Some(f) = front {
            let t = f.trim();
            if t.is_empty() {
                return false;
            }
            card.front = t.to_string();
        }
        if let Some(b) = back {
            let t = b.trim();
            if t.is_empty() {
                return false;
            }
            card.back = t.to_string();
        }
        if let Some(h) = hint {
            card.hint = h.trim().to_string();
        }
        let id = card.id;
        self.dirty = true;
        self.status_msg = format!("Updated card #{id}");
        true
    }

    pub fn filtered_card_indices(&self) -> Vec<usize> {
        let Some(deck) = self.active_deck() else {
            return Vec::new();
        };
        let q = self.search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return (0..deck.cards.len()).collect();
        }
        deck.cards
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.front.to_ascii_lowercase().contains(&q)
                    || c.back.to_ascii_lowercase().contains(&q)
                    || c.hint.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn start_add_card(&mut self) {
        self.tab = Tab::Browse;
        self.editor = CardEditor {
            active: true,
            editing_card_id: None,
            front: String::new(),
            back: String::new(),
            hint: String::new(),
        };
        self.focus = FocusField::EditorFront;
        self.status_msg = "Adding new card · Tab between Front / Back / Hint, Enter to save".to_string();
    }

    pub fn start_edit_selected_card(&mut self) {
        let indices = self.filtered_card_indices();
        let Some(&card_idx) = indices.get(self.browse_selected) else {
            self.status_msg = "Select a card to edit".to_string();
            return;
        };
        if let Some(card) = self.active_deck().and_then(|d| d.cards.get(card_idx)).cloned() {
            self.editor = CardEditor {
                active: true,
                editing_card_id: Some(card.id),
                front: card.front,
                back: card.back,
                hint: card.hint,
            };
            self.focus = FocusField::EditorFront;
            self.status_msg = "Editing card · Press Enter or click Save Card".to_string();
        }
    }

    pub fn save_editor_card(&mut self) -> bool {
        let front = self.editor.front.trim().to_string();
        let back = self.editor.back.trim().to_string();
        let hint = self.editor.hint.trim().to_string();
        if front.is_empty() || back.is_empty() {
            self.status_msg = "Both Front and Back text are required".to_string();
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::NODE_BTN_EDITOR_SAVE,
                "card.save",
                "editor",
                "both front and back required",
            );
            return false;
        }
        if let Some(edit_id) = self.editor.editing_card_id {
            if let Some(deck) = self.active_deck_mut() {
                if let Some(card) = deck.cards.iter_mut().find(|c| c.id == edit_id) {
                    card.front = front;
                    card.back = back;
                    card.hint = hint;
                }
            }
            self.status_msg = "Updated card".to_string();
        } else {
            let id = self.next_card_id;
            self.next_card_id = self.next_card_id.saturating_add(1);
            let mut card = Card::new(id, &front, &back, &hint);
            card.due_day = self.current_day;
            if let Some(deck) = self.active_deck_mut() {
                deck.cards.push(card);
            }
            let total = self.filtered_card_indices().len();
            if total > 0 {
                self.browse_selected = total - 1;
                self.clamp_browse_scroll(total);
            }
            self.status_msg = "Added new card to active deck".to_string();
        }
        self.editor.active = false;
        self.focus = FocusField::None;
        self.dirty = true;
        true
    }

    pub fn delete_selected_browse_card(&mut self) -> bool {
        let indices = self.filtered_card_indices();
        let Some(&card_idx) = indices.get(self.browse_selected) else {
            self.status_msg = "No card selected to delete".to_string();
            return false;
        };
        if let Some(deck) = self.active_deck_mut() {
            if card_idx < deck.cards.len() {
                deck.cards.remove(card_idx);
            }
        }
        let new_len = self.filtered_card_indices().len();
        if new_len == 0 {
            self.browse_selected = 0;
        } else if self.browse_selected >= new_len {
            self.browse_selected = new_len - 1;
        }
        self.clamp_browse_scroll(new_len);
        self.editor.active = false;
        self.showing_answer = false;
        self.dirty = true;
        self.status_msg = "Deleted card from deck".to_string();
        true
    }

    pub fn reset_selected_browse_card(&mut self) -> bool {
        let indices = self.filtered_card_indices();
        let Some(&card_idx) = indices.get(self.browse_selected) else {
            self.status_msg = "No card selected to reset".to_string();
            return false;
        };
        let day = self.current_day;
        if let Some(deck) = self.active_deck_mut() {
            if let Some(card) = deck.cards.get_mut(card_idx) {
                card.reset(day);
            }
        }
        self.dirty = true;
        self.status_msg = "Reset selected card FSRS state to New".to_string();
        true
    }

    pub fn clamp_browse_scroll(&mut self, total: usize) {
        if total <= BROWSE_VISIBLE_ROWS {
            self.browse_scroll = 0;
            return;
        }
        let max_scroll = total - BROWSE_VISIBLE_ROWS;
        if self.browse_selected < self.browse_scroll {
            self.browse_scroll = self.browse_selected;
        } else if self.browse_selected >= self.browse_scroll + BROWSE_VISIBLE_ROWS {
            self.browse_scroll = self.browse_selected + 1 - BROWSE_VISIBLE_ROWS;
        }
        if self.browse_scroll > max_scroll {
            self.browse_scroll = max_scroll;
        }
    }

    pub fn total_due_all_decks(&self) -> usize {
        self.decks.iter().map(|d| d.counts(self.current_day).due_total).sum()
    }

    pub fn total_cards_all_decks(&self) -> usize {
        self.decks.iter().map(|d| d.cards.len()).sum()
    }

    pub fn total_mature_all_decks(&self) -> usize {
        self.decks.iter().map(|d| d.counts(self.current_day).mature_total).sum()
    }

    pub fn overall_retention_rate_pct(&self) -> u8 {
        let total: u32 = self.ratings_count.iter().sum();
        if total == 0 {
            return self.desired_retention_pct;
        }
        let recalled = self.ratings_count[1] + self.ratings_count[2] + self.ratings_count[3];
        ((recalled * 100 + total / 2) / total).min(100) as u8
    }

    /// 7-day due card forecast (index 0 = today/overdue, 1..6 = upcoming days).
    pub fn forecast_7_days(&self) -> [u32; 7] {
        let mut bins = [0u32; 7];
        let day = self.current_day;
        for deck in &self.decks {
            for card in &deck.cards {
                if card.state == CardState::New || card.due_day <= day {
                    bins[0] += 1;
                } else {
                    let delta = (card.due_day - day) as usize;
                    if delta < 7 {
                        bins[delta] += 1;
                    }
                }
            }
        }
        bins
    }

    /// Global maturity breakdown: (new, learning, young, mature).
    pub fn maturity_breakdown(&self) -> (usize, usize, usize, usize) {
        let (mut n, mut l, mut y, mut m) = (0, 0, 0, 0);
        for deck in &self.decks {
            for c in &deck.cards {
                match c.state {
                    CardState::New => n += 1,
                    CardState::Learning | CardState::Relearning => l += 1,
                    CardState::Review if c.is_mature() => m += 1,
                    CardState::Review => y += 1,
                }
            }
        }
        (n, l, y, m)
    }

    /// Export the active deck as RFC-4180 CSV.
    pub fn export_active_deck_csv(&self) -> String {
        let mut out = String::from("front,back,hint,state,stability,difficulty,due_day,reps,lapses\n");
        if let Some(deck) = self.active_deck() {
            for c in &deck.cards {
                let s_str = format_tenths(c.stability);
                let d_str = format_tenths(c.difficulty);
                out.push_str(&format!(
                    "{},{},{},{},{},{},{},{},{}\n",
                    csv_escape(&c.front),
                    csv_escape(&c.back),
                    csv_escape(&c.hint),
                    c.state.short_label(),
                    s_str,
                    d_str,
                    c.due_day,
                    c.reps,
                    c.lapses
                ));
            }
        }
        out
    }

    /// Import RFC-4180 CSV lines into the active deck.
    /// Supports 2-col (`front,back`), 3-col (`front,back,hint`), or 9-col CardDeck FSRS format.
    pub fn import_csv_into_active_deck(&mut self, csv_text: &str) -> usize {
        let rows = parse_csv(csv_text);
        let mut imported = 0usize;
        let current_day = self.current_day;
        let mut new_cards = Vec::new();

        for (row_idx, cols) in rows.into_iter().enumerate() {
            if cols.len() < 2 {
                continue;
            }
            let front = cols[0].trim();
            let back = cols[1].trim();
            if front.is_empty() || back.is_empty() {
                continue;
            }
            // Skip standard header row on first line
            if row_idx == 0 {
                let f_low = front.to_ascii_lowercase();
                let b_low = back.to_ascii_lowercase();
                if (f_low == "front" || f_low == "question" || f_low == "term")
                    && (b_low == "back" || b_low == "answer" || b_low == "definition")
                {
                    continue;
                }
            }
            let hint = cols.get(2).map(|s| s.trim()).unwrap_or("");
            let id = self.next_card_id;
            self.next_card_id = self.next_card_id.saturating_add(1);
            let mut card = Card::new(id, front, back, hint);
            card.due_day = current_day;

            if cols.len() >= 9 {
                card.state = match cols[3].trim().to_ascii_lowercase().as_str() {
                    "learn" | "learning" | "1" => CardState::Learning,
                    "review" | "2" => CardState::Review,
                    "relearn" | "relearning" | "3" => CardState::Relearning,
                    _ => CardState::New,
                };
                if let Some(s) = parse_decimal_f64(cols[4].trim()) {
                    card.stability = s.clamp(0.0, 36500.0);
                }
                if let Some(d) = parse_decimal_f64(cols[5].trim()) {
                    card.difficulty = d.clamp(1.0, 10.0);
                }
                if let Ok(due) = cols[6].trim().parse::<u32>() {
                    card.due_day = due;
                }
                if let Ok(reps) = cols[7].trim().parse::<u32>() {
                    card.reps = reps;
                }
                if let Ok(lapses) = cols[8].trim().parse::<u32>() {
                    card.lapses = lapses;
                }
            }
            new_cards.push(card);
            imported += 1;
        }

        if imported > 0 {
            if let Some(deck) = self.active_deck_mut() {
                deck.cards.extend(new_cards);
            }
            self.dirty = true;
            self.status_msg = format!(
                "Imported {} via CSV into active deck",
                format_count(imported, "card", "cards")
            );
        } else {
            self.status_msg = "CSV import found 0 valid front,back rows".to_string();
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::NODE_BTN_CSV_IMPORT,
                "csv.import",
                "csv",
                "0 valid front,back rows",
            );
        }
        imported
    }

    pub fn import_demo_csv(&mut self) -> usize {
        const DEMO_CSV: &str = "\
front,back,hint
\"What HTTP status code means 'Too Many Requests'?\",\"429 Too Many Requests — clients should honor the Retry-After header.\",\"#http #rfc6585\"
\"Explain TCP three-way handshake\",\"SYN (client) -> SYN-ACK (server) -> ACK (client) to synchronize ISNs.\",\"#tcp #net\"
\"Difference between TLS 1.3 and TLS 1.2 handshake?\",\"TLS 1.3 achieves 1-RTT full handshake and drops static RSA key exchange.\",\"#tls #security\"
\"What does DNS AAAA record resolve?\",\"Maps a domain name to a 128-bit IPv6 address.\",\"#dns #ipv6\"
";
        self.import_csv_into_active_deck(DEMO_CSV)
    }

    /// Serialize entire application state (all decks, FSRS cards, stats) into a safe CSV state file.
    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str("#CARDDECK_V1\n");
        out.push_str(&format!("#DAY={}\n", self.current_day));
        out.push_str(&format!("#RETENTION={}\n", self.desired_retention_pct));
        out.push_str(&format!("#STREAK={}\n", self.streak_days));
        out.push_str(&format!("#REVIEWED_TODAY={}\n", self.reviewed_today));
        out.push_str(&format!(
            "#RATINGS={},{},{},{}\n",
            self.ratings_count[0], self.ratings_count[1], self.ratings_count[2], self.ratings_count[3]
        ));
        out.push_str(&format!("#SELECTED_DECK={}\n", self.selected_deck));

        for deck in &self.decks {
            out.push_str(&format!("D,{},{}\n", csv_escape(&deck.name), deck.accent_idx));
            for c in &deck.cards {
                let s_x1000 = round(c.stability.clamp(0.0, 36500.0) * 1000.0) as u64;
                let d_x1000 = round(c.difficulty.clamp(1.0, 10.0) * 1000.0) as u64;
                out.push_str(&format!(
                    "C,{},{},{},{},{},{},{},{},{},{}\n",
                    csv_escape(&c.front),
                    csv_escape(&c.back),
                    csv_escape(&c.hint),
                    c.state as u8,
                    s_x1000,
                    d_x1000,
                    c.due_day,
                    c.last_review_day,
                    c.reps,
                    c.lapses
                ));
            }
        }
        out
    }

    /// Restore full state from a previously serialized string. Returns `None` if corrupt/empty.
    pub fn deserialize_state(raw: &str) -> Option<Self> {
        let mut state = Self::new_default();
        state.decks.clear();
        state.next_card_id = 1;
        state.next_queue_order = 100;

        let mut header_seen = false;
        let mut body_lines = String::new();

        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed == "#CARDDECK_V1" {
                header_seen = true;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#DAY=") {
                if let Ok(v) = rest.parse::<u32>() {
                    state.current_day = v.max(1);
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#RETENTION=") {
                if let Ok(v) = rest.parse::<u8>() {
                    state.desired_retention_pct = match v {
                        85 => 85,
                        95 => 95,
                        _ => 90,
                    };
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#STREAK=") {
                if let Ok(v) = rest.parse::<u32>() {
                    state.streak_days = v;
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#REVIEWED_TODAY=") {
                if let Ok(v) = rest.parse::<u32>() {
                    state.reviewed_today = v;
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#RATINGS=") {
                let parts: Vec<&str> = rest.split(',').collect();
                if parts.len() == 4 {
                    for i in 0..4 {
                        if let Ok(v) = parts[i].parse::<u32>() {
                            state.ratings_count[i] = v;
                        }
                    }
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#SELECTED_DECK=") {
                if let Ok(v) = rest.parse::<usize>() {
                    state.selected_deck = v;
                }
                continue;
            }
            body_lines.push_str(line);
            body_lines.push('\n');
        }

        if !header_seen {
            return None;
        }

        for cols in parse_csv(&body_lines) {
            let Some(kind) = cols.first().map(|s| s.as_str()) else {
                continue;
            };
            match kind {
                "D" if cols.len() >= 3 => {
                    let accent = cols[2].trim().parse::<u8>().unwrap_or(0);
                    state.decks.push(Deck {
                        name: cols[1].clone(),
                        accent_idx: accent,
                        cards: Vec::new(),
                    });
                }
                "C" if cols.len() >= 11 => {
                    let Some(deck) = state.decks.last_mut() else {
                        continue;
                    };
                    let id = state.next_card_id;
                    state.next_card_id = state.next_card_id.saturating_add(1);
                    let mut card = Card::new(id, &cols[1], &cols[2], &cols[3]);
                    card.state = CardState::from_u8(cols[4].trim().parse::<u8>().unwrap_or(0));
                    card.stability =
                        (cols[5].trim().parse::<u64>().unwrap_or(0) as f64) / 1000.0;
                    card.difficulty =
                        ((cols[6].trim().parse::<u64>().unwrap_or(5000) as f64) / 1000.0)
                            .clamp(1.0, 10.0);
                    card.due_day = cols[7].trim().parse::<u32>().unwrap_or(0);
                    card.last_review_day = cols[8].trim().parse::<u32>().unwrap_or(0);
                    card.reps = cols[9].trim().parse::<u32>().unwrap_or(0);
                    card.lapses = cols[10].trim().parse::<u32>().unwrap_or(0);
                    deck.cards.push(card);
                }
                _ => {}
            }
        }

        if state.decks.is_empty() {
            return None;
        }
        state.selected_deck = state.selected_deck.min(state.decks.len() - 1);
        state.clamp_deck_scroll();
        state.next_queue_order = state.next_card_id + 100;
        state.status_msg = format!(
            "Loaded {} across {} from saved state",
            format_count(state.total_cards_all_decks(), "card", "cards"),
            format_count(state.decks.len(), "deck", "decks")
        );
        Some(state)
    }

    pub fn hit_context(&self) -> HitContext {
        let filtered_count = if self.tab == Tab::Browse {
            self.filtered_card_indices().len()
        } else {
            0
        };
        HitContext {
            tab: self.tab,
            adding_deck: self.adding_deck,
            deck_count: self.decks.len(),
            deck_scroll: self.deck_scroll,
            has_active_card: self.current_study_card_index().is_some(),
            showing_answer: self.showing_answer,
            browse_filtered_count: filtered_count,
            browse_scroll: self.browse_scroll,
            editing_card: self.editor.active,
        }
    }

    /// Return mutable reference to currently focused text input string, if any.
    pub fn focused_buffer_mut(&mut self) -> Option<&mut String> {
        match self.focus {
            FocusField::None => None,
            FocusField::NewDeckName => Some(&mut self.new_deck_buf),
            FocusField::BrowseSearch => Some(&mut self.search_query),
            FocusField::EditorFront => Some(&mut self.editor.front),
            FocusField::EditorBack => Some(&mut self.editor.back),
            FocusField::EditorHint => Some(&mut self.editor.hint),
            FocusField::CsvPath => Some(&mut self.csv_path),
        }
    }

    pub fn field_max_len(field: FocusField) -> usize {
        match field {
            FocusField::NewDeckName => 28,
            FocusField::BrowseSearch => 48,
            FocusField::CsvPath => 96,
            FocusField::EditorHint => 80,
            FocusField::EditorFront | FocusField::EditorBack => 220,
            FocusField::None => 0,
        }
    }

    pub fn set_field_value(&mut self, field: FocusField, value: &str) -> bool {
        let max_len = Self::field_max_len(field);
        if max_len == 0 {
            return false;
        }
        let mut clean = String::new();
        for ch in value.chars() {
            if ch == '\r' || ch == '\n' {
                if !clean.ends_with(' ') && !clean.is_empty() {
                    clean.push(' ');
                }
                continue;
            }
            if ch.is_control() {
                continue;
            }
            if clean.chars().count() >= max_len {
                break;
            }
            clean.push(ch);
        }
        self.focus = field;
        match field {
            FocusField::NewDeckName => {
                self.new_deck_buf = clean;
                self.status_msg = format!("New deck name: \"{}\"", self.new_deck_buf);
            }
            FocusField::BrowseSearch => {
                self.search_query = clean;
                self.browse_selected = 0;
                self.browse_scroll = 0;
                let n = self.filtered_card_indices().len();
                if self.search_query.trim().is_empty() {
                    self.status_msg = format!(
                        "Cleared search filter ({})",
                        format_count(n, "card", "cards")
                    );
                } else {
                    self.status_msg = format!(
                        "Filter \"{}\": {} matching",
                        self.search_query.trim(),
                        format_count(n, "card", "cards")
                    );
                }
            }
            FocusField::EditorFront => {
                self.editor.front = clean;
                self.status_msg = "Updated card Front text".to_string();
            }
            FocusField::EditorBack => {
                self.editor.back = clean;
                self.status_msg = "Updated card Back text".to_string();
            }
            FocusField::EditorHint => {
                self.editor.hint = clean;
                self.status_msg = "Updated card Hint text".to_string();
            }
            FocusField::CsvPath => {
                self.csv_path = clean;
                self.status_msg = format!("CSV path set to {}", self.csv_path);
            }
            FocusField::None => return false,
        }
        true
    }

    pub fn clear_search(&mut self) -> bool {
        if self.search_query.is_empty() {
            return false;
        }
        self.search_query.clear();
        self.browse_selected = 0;
        self.browse_scroll = 0;
        let n = self.filtered_card_indices().len();
        self.status_msg = format!(
            "Cleared search filter ({})",
            format_count(n, "card", "cards")
        );
        true
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        let max_len = Self::field_max_len(self.focus);
        if max_len == 0 {
            return false;
        }
        let is_search = self.focus == FocusField::BrowseSearch;
        let Some(buf) = self.focused_buffer_mut() else {
            return false;
        };
        if buf.chars().count() >= max_len {
            return false;
        }
        buf.push(ch);
        if is_search {
            self.browse_selected = 0;
            self.browse_scroll = 0;
        }
        true
    }

    pub fn backspace_char(&mut self) -> bool {
        let is_search = self.focus == FocusField::BrowseSearch;
        let Some(buf) = self.focused_buffer_mut() else {
            return false;
        };
        let popped = buf.pop().is_some();
        if popped && is_search {
            self.browse_selected = 0;
            self.browse_scroll = 0;
        }
        popped
    }
}

/// Escape a field per RFC-4180 CSV rules.
pub fn csv_escape(field: &str) -> String {
    let needs_quotes = field.contains(',')
        || field.contains('"')
        || field.contains('\n')
        || field.contains('\r');
    if !needs_quotes {
        return field.to_string();
    }
    let mut out = String::with_capacity(field.len() + 4);
    out.push('"');
    for ch in field.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

/// Parse RFC-4180 CSV (handles UTF-8 BOM, CRLF, quoted fields, embedded commas & escaped `""`).
pub fn parse_csv(input: &str) -> Vec<Vec<String>> {
    let text = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => {
                    in_quotes = true;
                }
                ',' => {
                    row.push(core::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    row.push(core::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        rows.push(core::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(core::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        rows.push(core::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => field.push(ch),
            }
        }
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if !(row.len() == 1 && row[0].is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// Simple `no_std` decimal parser (e.g. `"3.17"` -> `Some(3.17)`).
pub fn parse_decimal_f64(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut parts = s.split('.');
    let whole_str = parts.next()?;
    let frac_str = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let whole: u64 = if whole_str.is_empty() {
        0
    } else {
        whole_str.parse::<u64>().ok()?
    };
    let mut val = whole as f64;
    if let Some(frac) = frac_str {
        if !frac.is_empty() {
            let mut scale = 0.1f64;
            for b in frac.bytes() {
                if !b.is_ascii_digit() {
                    return None;
                }
                val += ((b - b'0') as f64) * scale;
                scale *= 0.1;
            }
        }
    }
    Some(val)
}

/// Format a count with proper singular/plural noun (e.g. `1 card`, `2 cards`).
pub fn format_count(n: usize, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("1 {}", singular)
    } else {
        format!("{} {}", n, plural)
    }
}

/// Format a non-negative `f64` to 1 decimal place (e.g. `3.17 -> "3.2"`).
pub fn format_tenths(v: f64) -> String {
    let tenths = round(v.max(0.0) * 10.0) as u64;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Format day intervals into compact human labels (`1d`, `14d`, `1.2mo`, `1.4y`).
pub fn format_days(days: u32) -> String {
    if days < 30 {
        format!("{}d", days)
    } else if days < 365 {
        let tenths = (days as u64 * 10 + 15) / 30;
        if tenths % 10 == 0 {
            format!("{}mo", tenths / 10)
        } else {
            format!("{}.{}mo", tenths / 10, tenths % 10)
        }
    } else {
        let tenths = (days as u64 * 10 + 182) / 365;
        if tenths % 10 == 0 {
            format!("{}y", tenths / 10)
        } else {
            format!("{}.{}y", tenths / 10, tenths % 10)
        }
    }
}

/// Truncate a UTF-8 string cleanly at character boundaries so it fits `max_px`.
pub fn truncate_to_width(text: &str, max_px: i32, measure: impl Fn(&str) -> i32) -> String {
    if max_px <= 0 {
        return String::new();
    }
    if measure(text) <= max_px {
        return text.to_string();
    }
    let ellipsis = "...";
    let ell_w = measure(ellipsis);
    if ell_w >= max_px {
        return String::new();
    }
    let mut end_byte = 0usize;
    for (idx, ch) in text.char_indices() {
        let next_end = idx + ch.len_utf8();
        if measure(&text[..next_end]) + ell_w > max_px {
            break;
        }
        end_byte = next_end;
    }
    let mut out = text[..end_byte].to_string();
    out.push_str(ellipsis);
    out
}

/// Wrap text into at most `max_lines` lines that fit within `max_px` using `measure`.
pub fn wrap_lines(
    text: &str,
    max_px: i32,
    max_lines: usize,
    measure: impl Fn(&str) -> i32,
) -> Vec<String> {
    if max_lines == 0 || max_px <= 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for para in text.split('\n') {
        let mut current = String::new();
        for word in para.split_whitespace() {
            if current.is_empty() {
                if measure(word) <= max_px {
                    current.push_str(word);
                } else {
                    current = truncate_to_width(word, max_px, &measure);
                }
            } else {
                let mut candidate = current.clone();
                candidate.push(' ');
                candidate.push_str(word);
                if measure(&candidate) <= max_px {
                    current = candidate;
                } else {
                    lines.push(current);
                    if lines.len() >= max_lines {
                        return lines;
                    }
                    current = if measure(word) <= max_px {
                        word.to_string()
                    } else {
                        truncate_to_width(word, max_px, &measure)
                    };
                }
            }
        }
        lines.push(current);
        if lines.len() >= max_lines {
            return lines;
        }
    }
    lines
}

fn seeded_card(
    next_id: &mut u32,
    front: &str,
    back: &str,
    hint: &str,
    state: CardState,
    stability: f64,
    difficulty: f64,
    due_day: u32,
    last_review_day: u32,
    reps: u32,
    lapses: u32,
) -> Card {
    let id = *next_id;
    *next_id += 1;
    Card {
        id,
        front: front.to_string(),
        back: back.to_string(),
        hint: hint.to_string(),
        state,
        stability,
        difficulty,
        due_day,
        last_review_day,
        reps,
        lapses,
        queue_order: id,
        skip_round: 0,
    }
}

fn build_starter_decks(next_id: &mut u32) -> Vec<Deck> {
    // Deck 1: Rust Systems & OS (8 cards, active on first launch)
    let rust_cards = vec![
        seeded_card(
            next_id,
            "What guarantee does Rust's Pin<P> type provide for self-referential futures?",
            "Once pinned, a !Unpin value cannot be moved in memory until it is dropped, keeping internal self-pointers valid across poll() calls.",
            "Hint: Think about async state machines and !Unpin",
            CardState::Review,
            4.2,
            4.8,
            1,
            0,
            3,
            0,
        ),
        seeded_card(
            next_id,
            "In x86_64 4-level paging, what are the four page-table hierarchy levels?",
            "PML4 -> PDPT -> PD -> PT. Each table holds 512 8-byte entries (9 bits of virtual address per level + 12-bit 4 KiB page offset).",
            "Hint: 9 + 9 + 9 + 9 + 12 = 48-bit canonical address",
            CardState::Learning,
            1.4,
            5.9,
            1,
            1,
            2,
            1,
        ),
        seeded_card(
            next_id,
            "How does x86_64 SYSCALL/SYSRET differ from legacy INT 0x80?",
            "SYSCALL jumps straight to IA32_LSTAR without IDT/TSS stack switches, saving RIP in RCX and RFLAGS in R11 for low-latency ring-0 entry.",
            "Hint: Uses MSRs (LSTAR, STAR, FMASK) instead of IDT",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "When is a Rust type T safe to implement Sync?",
            "T is Sync if and only if &T is Send — meaning immutable shared references to T can safely be read concurrently across threads.",
            "Hint: Define Sync in terms of &T and Send",
            CardState::Review,
            11.5,
            3.9,
            1,
            0,
            5,
            0,
        ),
        seeded_card(
            next_id,
            "Why do FreeModOS bare-metal binaries compile with -C relocation-model=pic?",
            "Position-independent code avoids absolute text relocations so the ELF loader maps PT_LOAD segments cleanly with strict W^X permissions.",
            "Hint: Think about W^X segment mapping in ELF",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "What is the difference between Acquire/Release and SeqCst memory ordering?",
            "Acquire/Release establishes pairwise happens-before synchronization on one atomic, while SeqCst adds a single total global order across all SeqCst ops.",
            "Hint: Pairwise sync vs global total order",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "In a shared-memory GUI compositor, what prevents tearing while a client paints?",
            "Double-buffering / private paint backing plus explicit FRAME_DONE credit flow control ensures the compositor only reads committed regions.",
            "Hint: Think about ShmWindow credits and FRAME_DONE",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "What ELF program header type defines loadable memory segments?",
            "PT_LOAD (type 1). Flags PF_R, PF_W, PF_X specify segment permissions; .bss occupies memsz > filesz zero-filled bytes.",
            "Hint: Checked by elfldr when mapping binaries",
            CardState::Review,
            26.4,
            3.2,
            4,
            0,
            7,
            0,
        ),
    ];

    // Deck 2: Algorithms & Math (7 cards)
    let algo_cards = vec![
        seeded_card(
            next_id,
            "Write the FSRS-5 forgetting curve equation R(t, S).",
            "R(t, S) = (1 + (19/81) * t / S)^(-0.5). When elapsed time t equals Stability S, retrievability R is exactly 90%.",
            "Hint: Power-law decay anchored at R(S, S) = 0.9",
            CardState::Review,
            6.8,
            4.5,
            1,
            0,
            4,
            0,
        ),
        seeded_card(
            next_id,
            "What is the time complexity of Dijkstra's algorithm with a binary heap?",
            "O((V + E) log V), requiring all edge weights to be non-negative so settled vertex distances remain permanently optimal.",
            "Hint: Each vertex popped once; each edge relaxes at most once",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "State the amortized cost of pushing N items into a doubling dynamic array (Vec).",
            "O(1) amortized per push. Resizing copies 1 + 2 + 4 + ... + N < 2N elements total, so total work is O(N).",
            "Hint: Geometric series sum of reallocations",
            CardState::Review,
            14.2,
            3.6,
            2,
            0,
            5,
            0,
        ),
        seeded_card(
            next_id,
            "What are the three cases of the Master Theorem for T(n) = aT(n/b) + f(n)?",
            "Compare f(n) with n^(log_b a): smaller -> Theta(n^log_b a); equal -> Theta(n^log_b a * log n); larger (with regularity) -> Theta(f(n)).",
            "Hint: Compare leaf work n^(log_b a) against root work f(n)",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "How does modular exponentiation compute a^e mod m in O(log e) time?",
            "Binary exponentiation squares the base each bit of e and multiplies into the accumulator whenever the current bit of e is 1.",
            "Hint: Repeated squaring on binary bits of exponent",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "Why does Ed25519 + ML-DSA-65 hybrid signing protect software packages?",
            "Ed25519 provides battle-tested classical elliptic-curve authenticity, while ML-DSA-65 (FIPS 204 lattice) resists future quantum attacks.",
            "Hint: Classical + Post-Quantum NIST FIPS 204",
            CardState::Review,
            28.5,
            3.1,
            5,
            0,
            6,
            0,
        ),
        seeded_card(
            next_id,
            "When should you prefer A* search over plain Dijkstra?",
            "When you have a single target and an admissible heuristic h(n) <= true_cost(n), allowing A* to prune nodes away from the goal.",
            "Hint: Priority f(n) = g(n) + h(n)",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
    ];

    // Deck 3: Korean Essentials (7 cards, native Hangul support!)
    let ko_cards = vec![
        seeded_card(
            next_id,
            "반복 학습 (ban-bok hak-seup)",
            "Spaced / repeated learning — reviewing knowledge right before the forgetting curve drops below your target retention.",
            "Hint: 반복 (repeat) + 학습 (study/learning)",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "운영체제 (un-yeong-che-je)",
            "Operating System — system software managing CPU scheduling, virtual memory, filesystems, and GUI compositing.",
            "Hint: 운영 (operation) + 체제 (system)",
            CardState::Review,
            8.5,
            4.2,
            1,
            0,
            4,
            0,
        ),
        seeded_card(
            next_id,
            "기억력 (gi-eok-ryeok)",
            "Memory / retention capacity — strengthened each time you actively recall a flashcard from long-term memory.",
            "Hint: 기억 (memory) + 력 (power/ability)",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "집중하다 (jip-jung-ha-da)",
            "To focus / concentrate — e.g. 공부에 집중하다 (to focus on studying).",
            "Hint: 집중 (concentration) + 하다 (to do)",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "안녕하세요 (an-nyeong-ha-se-yo)",
            "Hello / How are you? (polite standard Korean greeting used in everyday conversation).",
            "Hint: Polite greeting (-세요 ending)",
            CardState::Review,
            24.0,
            2.8,
            3,
            0,
            8,
            0,
        ),
        seeded_card(
            next_id,
            "감사합니다 (gam-sa-ham-ni-da)",
            "Thank you (formal polite expression of gratitude).",
            "Hint: 감사 (gratitude) + 합니다",
            CardState::Review,
            32.0,
            2.4,
            6,
            0,
            9,
            0,
        ),
        seeded_card(
            next_id,
            "컴퓨터 과학 (keom-pyu-teo gwa-hak)",
            "Computer Science — study of computation, algorithms, systems, and information.",
            "Hint: 컴퓨터 (computer) + 과학 (science)",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
    ];

    // Deck 4: Linux & Git CLI (6 cards)
    let cli_cards = vec![
        seeded_card(
            next_id,
            "What does `git bisect start HEAD v1.0` do?",
            "Performs binary search across commit history between a bad commit (HEAD) and good commit (v1.0) to isolate the exact regression commit in O(log N) steps.",
            "Hint: Binary search over git commits",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "Difference between `git reset --soft`, `--mixed`, and `--hard`?",
            "--soft moves HEAD only (keeps index + worktree); --mixed resets HEAD + index (keeps worktree); --hard resets HEAD, index, AND working files.",
            "Hint: Three trees: HEAD, Index (staging), Working Tree",
            CardState::Learning,
            1.8,
            5.4,
            1,
            1,
            2,
            0,
        ),
        seeded_card(
            next_id,
            "What does `ssh -L 8080:127.0.0.1:5432 user@host` create?",
            "Local port forwarding: connections to local port 8080 are tunneled over SSH and forwarded to 127.0.0.1:5432 on the remote host.",
            "Hint: -L = Local bind -> Remote target",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "In Unix permissions, what does `chmod 750 script.sh` grant?",
            "Owner: rwx (7), Group: r-x (5), Others: --- (0). Read=4, Write=2, Execute=1.",
            "Hint: Octal bits 4(r) + 2(w) + 1(x)",
            CardState::Review,
            16.0,
            3.5,
            2,
            0,
            5,
            0,
        ),
        seeded_card(
            next_id,
            "How do you rebase the last 4 commits interactively to squash or reword?",
            "Run `git rebase -i HEAD~4` and mark commits as pick, reword, squash, or fixup in the editor.",
            "Hint: Interactive rebase with ~N",
            CardState::New,
            0.0,
            5.0,
            1,
            0,
            0,
            0,
        ),
        seeded_card(
            next_id,
            "What is the difference between `>` and `2>&1` in POSIX shell redirection?",
            "`> file` redirects stdout (fd 1) to file; `2>&1` duplicates fd 1 into stderr (fd 2) so both streams go to the same destination.",
            "Hint: File descriptors 1=stdout, 2=stderr",
            CardState::Review,
            22.5,
            3.3,
            4,
            0,
            6,
            0,
        ),
    ];

    vec![
        Deck {
            name: "Rust Systems & OS".to_string(),
            accent_idx: 0,
            cards: rust_cards,
        },
        Deck {
            name: "Algorithms & Math".to_string(),
            accent_idx: 1,
            cards: algo_cards,
        },
        Deck {
            name: "Korean Essentials".to_string(),
            accent_idx: 2,
            cards: ko_cards,
        },
        Deck {
            name: "Linux & Git CLI".to_string(),
            accent_idx: 3,
            cards: cli_cards,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{hit_test, study_rate_btn_rect, study_show_answer_rect, tab_rect, Hit};

    #[test]
    fn fsrs_forgetting_curve_hits_90_percent_at_stability() {
        for &s in &[1.0, 3.5, 10.0, 30.0, 120.0] {
            let r_at_0 = fsrs::retrievability(0.0, s);
            let r_at_s = fsrs::retrievability(s, s);
            let r_at_2s = fsrs::retrievability(2.0 * s, s);
            assert!((r_at_0 - 1.0).abs() < 1e-9);
            assert!((r_at_s - 0.9).abs() < 1e-6, "R(S,S) should be 0.9, got {r_at_s}");
            assert!(r_at_2s < r_at_s && r_at_2s > 0.5);
        }
    }

    #[test]
    fn fsrs_new_card_ratings_are_strictly_ordered() {
        let card = Card::new(1, "Q", "A", "");
        let p_again = fsrs::schedule(&card, Rating::Again, 1, 0.90);
        let p_hard = fsrs::schedule(&card, Rating::Hard, 1, 0.90);
        let p_good = fsrs::schedule(&card, Rating::Good, 1, 0.90);
        let p_easy = fsrs::schedule(&card, Rating::Easy, 1, 0.90);

        assert!(p_again.next_stability < p_hard.next_stability);
        assert!(p_hard.next_stability < p_good.next_stability);
        assert!(p_good.next_stability < p_easy.next_stability);

        assert!(p_again.next_difficulty > p_hard.next_difficulty);
        assert!(p_hard.next_difficulty > p_good.next_difficulty);
        assert!(p_good.next_difficulty > p_easy.next_difficulty);

        assert_eq!(p_again.next_state, CardState::Learning);
        assert_eq!(p_good.next_state, CardState::Review);
        assert!(p_good.interval_days >= 1);
        assert!(p_easy.interval_days > p_good.interval_days);
    }

    #[test]
    fn fsrs_review_recall_grows_stability_and_lapse_reduces_it() {
        let mut card = Card::new(1, "Q", "A", "");
        card.state = CardState::Review;
        card.stability = 10.0;
        card.difficulty = 5.0;
        card.last_review_day = 1;
        card.due_day = 11;

        let p_again = fsrs::schedule(&card, Rating::Again, 11, 0.90);
        let p_hard = fsrs::schedule(&card, Rating::Hard, 11, 0.90);
        let p_good = fsrs::schedule(&card, Rating::Good, 11, 0.90);
        let p_easy = fsrs::schedule(&card, Rating::Easy, 11, 0.90);

        assert_eq!(p_again.next_state, CardState::Relearning);
        assert!(p_again.next_stability < card.stability);
        assert!(p_again.next_difficulty > card.difficulty);

        assert!(p_good.next_stability > card.stability);
        assert!(p_easy.next_stability > p_good.next_stability);
        assert!(p_hard.interval_days < p_good.interval_days);
        assert!(p_good.interval_days < p_easy.interval_days);
    }

    #[test]
    fn higher_desired_retention_produces_shorter_intervals() {
        let ivl_85 = fsrs::next_interval(20.0, 0.85);
        let ivl_90 = fsrs::next_interval(20.0, 0.90);
        let ivl_95 = fsrs::next_interval(20.0, 0.95);
        assert!(ivl_85 > ivl_90);
        assert!(ivl_90 > ivl_95);
        assert_eq!(ivl_90, 20);
    }

    #[test]
    fn review_and_undo_restores_exact_card_and_counters() {
        let mut app = AppState::new_default();
        let first_idx = app.current_study_card_index().expect("starter card due");
        let snapshot = app.active_deck().unwrap().cards[first_idx].clone();
        let before_today = app.reviewed_today;
        let before_good = app.ratings_count[2];

        app.flip_card();
        assert!(app.showing_answer);
        assert!(app.rate_current(Rating::Good));
        assert!(!app.showing_answer);
        assert_eq!(app.reviewed_today, before_today + 1);
        assert_eq!(app.ratings_count[2], before_good + 1);
        assert!(app.active_deck().unwrap().cards[first_idx].reps == snapshot.reps + 1);

        assert!(app.undo_last_review());
        assert_eq!(app.reviewed_today, before_today);
        assert_eq!(app.ratings_count[2], before_good);
        let restored = &app.active_deck().unwrap().cards[first_idx];
        assert_eq!(restored.reps, snapshot.reps);
        assert_eq!(restored.due_day, snapshot.due_day);
        assert!((restored.stability - snapshot.stability).abs() < 1e-9);
    }

    #[test]
    fn csv_parser_handles_quotes_commas_escaped_quotes_and_bom() {
        let csv = "\u{FEFF}front,back,hint\r\n\"Hello, \"\"World\"\"\",\"Line 1, part 2\",\"#tag\"\r\nSimple,Answer\n";
        let rows = parse_csv(csv);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], vec!["front", "back", "hint"]);
        assert_eq!(rows[1], vec!["Hello, \"World\"", "Line 1, part 2", "#tag"]);
        assert_eq!(rows[2], vec!["Simple", "Answer"]);
    }

    #[test]
    fn csv_export_and_reimport_roundtrip_preserves_fsrs_fields() {
        let mut app = AppState::new_default();
        let exported = app.export_active_deck_csv();
        let orig_len = app.active_deck().unwrap().cards.len();

        // Create a fresh deck and import the exported CSV into it
        app.new_deck_buf = "Imported Copy".to_string();
        assert!(app.create_new_deck());
        let imported = app.import_csv_into_active_deck(&exported);
        assert_eq!(imported, orig_len);
        let deck = app.active_deck().unwrap();
        assert_eq!(deck.cards.len(), orig_len);
        assert_eq!(deck.cards[0].state, CardState::Review);
        assert!((deck.cards[0].stability - 4.2).abs() < 0.11);
    }

    #[test]
    fn state_persistence_roundtrip_preserves_all_decks_and_stats() {
        let mut app = AppState::new_default();
        app.set_retention_pct(95);
        app.flip_card();
        assert!(app.rate_current(Rating::Easy));
        app.select_deck(2);

        let serialized = app.serialize_state();
        let restored = AppState::deserialize_state(&serialized).expect("valid state");
        assert_eq!(restored.decks.len(), app.decks.len());
        assert_eq!(restored.desired_retention_pct, 95);
        assert_eq!(restored.selected_deck, 2);
        assert_eq!(restored.reviewed_today, 1);
        assert_eq!(restored.total_cards_all_decks(), app.total_cards_all_decks());
        assert_eq!(restored.decks[2].cards[0].front, app.decks[2].cards[0].front);
    }

    #[test]
    fn browse_search_and_crud_work_safely() {
        let mut app = AppState::new_default();
        app.tab = Tab::Browse;
        app.search_query = "SYSCALL".to_string();
        let hits = app.filtered_card_indices();
        assert_eq!(hits.len(), 1);

        app.search_query.clear();
        app.start_add_card();
        app.editor.front = "What is RAII?".to_string();
        app.editor.back = "Resource Acquisition Is Initialization.".to_string();
        app.editor.hint = "Drop trait".to_string();
        assert!(app.save_editor_card());
        assert_eq!(app.active_deck().unwrap().cards.len(), 9);
        assert!(app.delete_selected_browse_card());
        assert_eq!(app.active_deck().unwrap().cards.len(), 8);
    }

    #[test]
    fn word_wrapping_and_curve_generation_bounds_are_safe() {
        let lines = wrap_lines(
            "Free Spaced Repetition Scheduler calculates exact memory stability and intervals",
            160,
            4,
            |s| (s.chars().count() as i32) * 8,
        );
        assert!(lines.len() >= 2 && lines.len() <= 4);
        for line in &lines {
            assert!((line.chars().count() as i32) * 8 <= 160);
        }

        let curve = fsrs::retention_curve_permille(10.0, 30, 31);
        assert_eq!(curve.len(), 31);
        assert_eq!(curve[0], 1000);
        assert!((curve[10] as i32 - 900).abs() <= 1);
        assert!(curve[30] < curve[10]);
    }

    #[test]
    fn layout_hit_testing_matches_key_interactive_buttons() {
        let mut app = AppState::new_default();
        let show = study_show_answer_rect();
        let cx = (show.left + show.right) / 2;
        let cy = (show.top + show.bottom) / 2;
        assert_eq!(hit_test(cx, cy, app.hit_context()), Some(Hit::ShowAnswer));

        let stats_tab = tab_rect(Tab::Stats);
        assert_eq!(
            hit_test(stats_tab.left + 10, stats_tab.top + 10, app.hit_context()),
            Some(Hit::Tab(Tab::Stats))
        );

        app.flip_card();
        let good_btn = study_rate_btn_rect(3);
        assert_eq!(
            hit_test(good_btn.left + 20, good_btn.top + 20, app.hit_context()),
            Some(Hit::Rate(3))
        );
    }

    #[test]
    fn advance_day_cram_reset_and_demo_csv_behave_consistently() {
        let mut app = AppState::new_default();
        let orig_count = app.active_deck().unwrap().cards.len();
        let added = app.import_demo_csv();
        assert_eq!(added, 4);
        assert_eq!(app.active_deck().unwrap().cards.len(), orig_count + 4);

        // Forecast sum should be <= total cards and bin[0] equals due_all
        let bins = app.forecast_7_days();
        assert_eq!(bins[0] as usize, app.total_due_all_decks());

        let old_day = app.current_day;
        app.advance_day();
        assert_eq!(app.current_day, old_day + 1);
        assert_eq!(app.reviewed_today, 0);

        app.cram_active_deck();
        assert_eq!(
            app.active_deck().unwrap().counts(app.current_day).due_total,
            app.active_deck().unwrap().cards.len()
        );

        app.reset_active_deck();
        for c in &app.active_deck().unwrap().cards {
            assert_eq!(c.state, CardState::New);
            assert_eq!(c.reps, 0);
        }
    }

    #[test]
    fn text_input_utf8_editing_and_skip_queue_never_panic() {
        let mut app = AppState::new_default();
        let first_id = app.current_study_card().unwrap().id;
        app.skip_current_card();
        let second_id = app.current_study_card().unwrap().id;
        assert_ne!(first_id, second_id, "Skip must rotate to another due card");

        app.focus = FocusField::NewDeckName;
        for ch in "한글 Deck 123".chars() {
            assert!(app.type_char(ch));
        }
        assert_eq!(app.new_deck_buf, "한글 Deck 123");
        assert!(app.backspace_char());
        assert_eq!(app.new_deck_buf, "한글 Deck 12");
        for _ in 0..50 {
            app.backspace_char();
        }
        assert!(app.new_deck_buf.is_empty());
    }

    #[test]
    fn layout_rects_stay_inside_window_and_do_not_overlap() {
        use crate::layout::*;
        let win = gui_core::Rect::from_xywh(0, 0, WIN_W as i32, WIN_H as i32);
        // Verify window fits comfortably inside 1024x768 desktop
        assert!(WIN_X >= 0 && WIN_Y >= 0);
        assert!(WIN_X + WIN_W as i32 <= 1024);
        assert!(WIN_Y + WIN_H as i32 <= 720);

        // Verify rating buttons are disjoint and inside window
        let rate_rects = [
            study_rate_btn_rect(1),
            study_rate_btn_rect(2),
            study_rate_btn_rect(3),
            study_rate_btn_rect(4),
        ];
        for i in 0..4 {
            assert_eq!(rate_rects[i].intersect(win), rate_rects[i]);
            for j in (i + 1)..4 {
                assert!(rate_rects[i].intersect(rate_rects[j]).is_empty());
            }
        }

        // Verify tabs are disjoint and inside window
        for i in 0..4 {
            let ri = tab_rect(Tab::ALL[i]);
            assert_eq!(ri.intersect(win), ri);
            for j in (i + 1)..4 {
                let rj = tab_rect(Tab::ALL[j]);
                assert!(ri.intersect(rj).is_empty());
            }
        }
    }
}
