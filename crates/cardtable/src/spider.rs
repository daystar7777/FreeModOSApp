//! Game 3 — Spider Solitaire (1-Suit Beginner & 2-Suit Classic, 104-card double deck,
//! 10 columns, stock deal-10, same-suit movable tails, and automatic K..A completed run collapse).

use alloc::{format, string::String, vec::Vec};

use crate::cards::{Card, HintSuggestion, PileRef, Rng, SmartAction, SmartMove, Suit};

pub const SP_COLS: usize = 10;
pub const SP_TOTAL_CARDS: usize = 104;
pub const SP_TARGET_RUNS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SpiderMode {
    OneSuit = 1,
    TwoSuit = 2,
}

impl SpiderMode {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            SpiderMode::OneSuit => "1-Suit",
            SpiderMode::TwoSuit => "2-Suit",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpiderState {
    pub stock: Vec<Card>,
    pub columns: [Vec<Card>; SP_COLS],
    pub completed_runs: Vec<Suit>,
    pub mode: SpiderMode,
    pub score: i32,
    pub moves: u32,
    pub won: bool,
    pub seed: u64,
}

impl SpiderState {
    pub fn new_deal(seed: u64, mode: SpiderMode) -> Self {
        let mut deck = Vec::with_capacity(SP_TOTAL_CARDS);
        match mode {
            SpiderMode::OneSuit => {
                for _ in 0..8 {
                    for rank in 1..=13 {
                        deck.push(Card::new(Suit::Spades, rank, false));
                    }
                }
            }
            SpiderMode::TwoSuit => {
                for _ in 0..4 {
                    for rank in 1..=13 {
                        deck.push(Card::new(Suit::Spades, rank, false));
                        deck.push(Card::new(Suit::Hearts, rank, false));
                    }
                }
            }
        }
        let mut rng = Rng::new(seed);
        rng.shuffle(&mut deck);

        let mut columns: [Vec<Card>; SP_COLS] = Default::default();
        let mut idx = 0usize;
        // 4 columns of 6 cards (24) + 6 columns of 5 cards (30) = 54 dealt cards
        for col in 0..SP_COLS {
            let count = if col < 4 { 6 } else { 5 };
            for row in 0..count {
                let mut card = deck[idx];
                card.face_up = row + 1 == count;
                columns[col].push(card);
                idx += 1;
            }
        }
        let mut stock = Vec::with_capacity(50);
        for card in deck.into_iter().skip(idx) {
            stock.push(Card::new(card.suit, card.rank, false));
        }

        Self {
            stock,
            columns,
            completed_runs: Vec::new(),
            mode,
            score: 500,
            moves: 0,
            won: false,
            seed,
        }
    }

    pub fn deals_remaining(&self) -> usize {
        self.stock.len() / SP_COLS
    }

    pub fn tableau_card_count(&self) -> usize {
        self.columns.iter().map(|c| c.len()).sum()
    }

    #[cfg(test)]
    pub fn total_cards(&self) -> usize {
        self.stock.len() + self.tableau_card_count() + self.completed_runs.len() * 13
    }

    /// True if `columns[col][start..]` is face-up, same-suit, and descending by 1.
    pub fn is_movable_tail(&self, col: usize, start_idx: usize) -> bool {
        if col >= SP_COLS || start_idx >= self.columns[col].len() {
            return false;
        }
        let slice = &self.columns[col][start_idx..];
        if !slice[0].face_up {
            return false;
        }
        for i in 0..slice.len() - 1 {
            let a = slice[i];
            let b = slice[i + 1];
            if !a.face_up || !b.face_up || a.suit != b.suit || a.rank != b.rank + 1 {
                return false;
            }
        }
        true
    }

    /// Start index of the longest movable same-suit descending tail in `col`.
    pub fn movable_tail_start(&self, col: usize) -> Option<usize> {
        let len = self.columns[col].len();
        if len == 0 {
            return None;
        }
        let mut start = len - 1;
        if !self.columns[col][start].face_up {
            return None;
        }
        while start > 0 {
            let prev = self.columns[col][start - 1];
            let cur = self.columns[col][start];
            if prev.face_up && prev.suit == cur.suit && prev.rank == cur.rank + 1 {
                start -= 1;
            } else {
                break;
            }
        }
        Some(start)
    }

    pub fn can_place_on_col(&self, card: Card, dst_col: usize) -> bool {
        if dst_col >= SP_COLS {
            return false;
        }
        match self.columns[dst_col].last() {
            None => true,
            Some(top) => top.face_up && top.rank == card.rank + 1,
        }
    }

    fn flip_top_if_needed(&mut self, col: usize) {
        if let Some(top) = self.columns[col].last_mut() {
            if !top.face_up {
                top.face_up = true;
            }
        }
    }

    /// Automatically detect and remove a completed same-suit `K..A` (13-card) run
    /// at the bottom of `col`. Returns `Some(Suit)` if a run was completed!
    pub fn collapse_completed_run(&mut self, col: usize) -> Option<Suit> {
        let len = self.columns[col].len();
        if len < 13 {
            return None;
        }
        let tail = &self.columns[col][len - 13..];
        let suit = tail[0].suit;
        for (i, &c) in tail.iter().enumerate() {
            let expected_rank = (13 - i) as u8;
            if !c.face_up || c.suit != suit || c.rank != expected_rank {
                return None;
            }
        }
        self.columns[col].truncate(len - 13);
        self.completed_runs.push(suit);
        self.score += 100;
        self.flip_top_if_needed(col);
        if self.completed_runs.len() >= SP_TARGET_RUNS {
            self.won = true;
        }
        Some(suit)
    }

    pub fn move_col_to_col(
        &mut self,
        src_col: usize,
        start_idx: usize,
        dst_col: usize,
    ) -> Result<String, &'static str> {
        if self.won {
            return Err("Game already won");
        }
        if src_col >= SP_COLS || dst_col >= SP_COLS || src_col == dst_col {
            return Err("Invalid column indices");
        }
        if !self.is_movable_tail(src_col, start_idx) {
            return Err("Spider stack must be face-up, same-suit, descending");
        }
        let base = self.columns[src_col][start_idx];
        if !self.can_place_on_col(base, dst_col) {
            return Err("Destination top must be one rank higher (or empty)");
        }
        let moved: Vec<Card> = self.columns[src_col].drain(start_idx..).collect();
        let cnt = moved.len();
        self.columns[dst_col].extend(moved);
        self.moves += 1;
        self.score = (self.score - 1).max(0);
        self.flip_top_if_needed(src_col);

        let completed = self.collapse_completed_run(dst_col);
        if let Some(s) = completed {
            Ok(format!(
                "C{} {} -> C{} | Completed K..A {} run! ({}/8)",
                src_col + 1,
                base.code(),
                dst_col + 1,
                s.name(),
                self.completed_runs.len()
            ))
        } else if cnt == 1 {
            Ok(format!("C{} {} -> C{}", src_col + 1, base.code(), dst_col + 1))
        } else {
            Ok(format!(
                "C{} {} (x{}) -> C{}",
                src_col + 1,
                base.code(),
                cnt,
                dst_col + 1
            ))
        }
    }

    pub fn can_deal_row(&self) -> Result<(), &'static str> {
        if self.won {
            return Err("Game already won");
        }
        if self.stock.len() < SP_COLS {
            return Err("No stock deals remaining");
        }
        if self.tableau_card_count() >= SP_COLS && self.columns.iter().any(|c| c.is_empty()) {
            return Err("Fill all empty columns before dealing from Stock");
        }
        Ok(())
    }

    /// Deal 10 cards from stock (1 face-up onto each column), checking all 10 for K..A runs.
    pub fn deal_row(&mut self) -> Result<String, &'static str> {
        self.can_deal_row()?;
        for col in 0..SP_COLS {
            if let Some(mut c) = self.stock.pop() {
                c.face_up = true;
                self.columns[col].push(c);
            }
        }
        self.moves += 1;
        let mut runs_done = 0usize;
        for col in 0..SP_COLS {
            if self.collapse_completed_run(col).is_some() {
                runs_done += 1;
            }
        }
        if runs_done > 0 {
            Ok(format!(
                "Dealt 10 cards & completed {} K..A run(s)! ({}/8)",
                runs_done,
                self.completed_runs.len()
            ))
        } else {
            Ok(format!(
                "Dealt 10 cards ({} deal(s) left)",
                self.deals_remaining()
            ))
        }
    }

    pub fn smart_moves(&self) -> Vec<SmartMove> {
        let mut scored: Vec<(i32, SmartMove)> = Vec::new();
        if self.won {
            return Vec::new();
        }
        for src in 0..SP_COLS {
            let Some(tail_start) = self.movable_tail_start(src) else {
                continue;
            };
            let base = self.columns[src][tail_start];
            let tail_len = self.columns[src].len() - tail_start;
            let already_suited_parent = tail_start > 0
                && self.columns[src][tail_start - 1].face_up
                && self.columns[src][tail_start - 1].suit == base.suit
                && self.columns[src][tail_start - 1].rank == base.rank + 1;
            if already_suited_parent {
                continue;
            }
            let reveals_hidden =
                tail_start > 0 && !self.columns[src][tail_start - 1].face_up;
            let clears_col = tail_start == 0;

            for dst in 0..SP_COLS {
                if src == dst {
                    continue;
                }
                if !self.can_place_on_col(base, dst) {
                    continue;
                }
                let prio: i32;
                let detail: String;
                if let Some(&dst_top) = self.columns[dst].last() {
                    let same_suit = dst_top.suit == base.suit;
                    // Avoid moving an off-suit stack onto another identical-rank off-suit parent unless uncovering hidden
                    let already_rank_parent = tail_start > 0
                        && self.columns[src][tail_start - 1].face_up
                        && self.columns[src][tail_start - 1].rank == base.rank + 1;
                    if !same_suit && already_rank_parent && !reveals_hidden {
                        continue;
                    }
                    prio = if same_suit {
                        100 + (tail_len as i32) * 8 + if reveals_hidden { 30 } else { 0 } + if clears_col { 20 } else { 0 }
                    } else {
                        40 + if reveals_hidden { 25 } else { 0 } + if clears_col { 15 } else { 0 }
                    };
                    detail = format!(
                        "Move {} (x{}) from C{} onto C{} ({})",
                        base.code(),
                        tail_len,
                        src + 1,
                        dst + 1,
                        dst_top.code()
                    );
                } else {
                    // Empty column: skip moving whole column to empty column (no-op)
                    if clears_col {
                        continue;
                    }
                    prio = if reveals_hidden { 65 } else { 30 };
                    detail = format!(
                        "Move {} (x{}) from C{} into empty C{}",
                        base.code(),
                        tail_len,
                        src + 1,
                        dst + 1
                    );
                }
                let lbl = if tail_len == 1 {
                    format!("{} C{}->C{}", base.code(), src + 1, dst + 1)
                } else {
                    format!("{}x{} C{}->C{}", base.code(), tail_len, src + 1, dst + 1)
                };
                scored.push((
                    prio,
                    SmartMove {
                        label: lbl,
                        detail,
                        action: SmartAction::SpColToCol(src, tail_start, dst),
                    },
                ));
            }
        }
        // Sort descending by priority (pure integer)
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        let mut out: Vec<SmartMove> = scored.into_iter().take(9).map(|(_, m)| m).collect();
        if self.can_deal_row().is_ok() {
            out.push(SmartMove {
                label: format!("Deal 10 ({})", self.deals_remaining()),
                detail: format!("Deal 10 cards from Stock ({} deals left)", self.deals_remaining()),
                action: SmartAction::SpDealRow,
            });
        }
        out
    }

    pub fn compute_hint(&self) -> Option<HintSuggestion> {
        let moves = self.smart_moves();
        let best = moves.first()?;
        let (src, dst) = match best.action {
            SmartAction::SpColToCol(s, idx, d) => {
                (PileRef::ColumnCard(s, idx), Some(PileRef::Column(d)))
            }
            SmartAction::SpDealRow => (PileRef::Stock, None),
            _ => (PileRef::Column(0), None),
        };
        Some(HintSuggestion {
            src,
            dst,
            description: format!("Hint: {}", best.detail),
        })
    }
}
