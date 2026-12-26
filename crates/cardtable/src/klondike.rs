//! Game 1 — Klondike Solitaire (Draw-1 / Draw-3, 7 Tableau Columns, 4 Suit Foundations,
//! Stock/Waste recycle, Auto-Foundation, Auto-Complete, Win detection, and Smart Hints).

use alloc::{format, string::String, vec::Vec};

use crate::cards::{standard_deck, Card, HintSuggestion, PileRef, Rng, SmartAction, SmartMove, Suit};

pub const KL_COLS: usize = 7;
pub const KL_FOUNDATIONS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KlondikeDraw {
    One = 1,
    Three = 3,
}

impl KlondikeDraw {
    #[inline]
    pub const fn count(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            KlondikeDraw::One => "Draw 1",
            KlondikeDraw::Three => "Draw 3",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KlondikeState {
    pub stock: Vec<Card>,
    pub waste: Vec<Card>,
    pub foundations: [Vec<Card>; KL_FOUNDATIONS],
    pub tableau: [Vec<Card>; KL_COLS],
    pub draw_mode: KlondikeDraw,
    pub score: i32,
    pub moves: u32,
    pub recycles: u32,
    pub won: bool,
    pub seed: u64,
}

impl KlondikeState {
    /// Deal a fresh deterministic Klondike game from `seed`.
    pub fn new_deal(seed: u64, draw_mode: KlondikeDraw) -> Self {
        let mut deck = standard_deck(false);
        let mut rng = Rng::new(seed);
        rng.shuffle(&mut deck);
        Self::deal_from_deck(deck, seed, draw_mode)
    }

    /// Rich alive opening showcase deal: valid 52-card deal with 4 genuine opening
    /// legal moves already executed so foundations (`2S`, `AH`), waste (`QS`),
    /// and tableau runs (`8S -> 7H`, `KD`, `6C`) immediately shine on the emerald felt!
    pub fn new_opening_showcase() -> Self {
        let seed = 2026;
        let mut deck = standard_deck(false);
        let mut rng = Rng::new(seed);
        rng.shuffle(&mut deck);

        // Place curated cards into exact deal slots via bijection-preserving swaps:
        // Column top slots in sequential deal: col0=0, col1=2, col2=5, col3=9, col4=14, col5=20, col6=27
        // Under-top slots: col1_under=1, col2_under=4, col4_under=13
        // Top of stock (last card pushed -> first popped): idx 51, then 50, 49
        let placements: [(usize, Suit, u8); 13] = [
            (0, Suit::Spades, 1),    // Col 0 top -> AS (moved to Fnd 0)
            (1, Suit::Diamonds, 5),  // Col 1 under -> 5D (revealed)
            (2, Suit::Spades, 2),    // Col 1 top -> 2S (moved to Fnd 0)
            (4, Suit::Hearts, 11),   // Col 2 under -> JH (revealed)
            (5, Suit::Hearts, 1),    // Col 2 top -> AH (moved to Fnd 1)
            (9, Suit::Spades, 8),    // Col 3 top -> 8S
            (13, Suit::Clubs, 10),   // Col 4 under -> 10C (revealed when 7H moves)
            (14, Suit::Hearts, 7),   // Col 4 top -> 7H (moved onto 8S)
            (20, Suit::Clubs, 6),    // Col 5 top -> 6C (playable onto 7H!)
            (27, Suit::Diamonds, 13), // Col 6 top -> KD (playable onto empty Col 0!)
            (51, Suit::Spades, 12),  // Stock top -> QS (drawn to waste, playable onto KD!)
            (50, Suit::Hearts, 2),   // Next stock -> 2H (playable to Fnd 1!)
            (49, Suit::Diamonds, 1), // Stock 3rd -> AD
        ];

        for &(target_idx, suit, rank) in &placements {
            if let Some(pos) = deck
                .iter()
                .position(|c| c.suit == suit && c.rank == rank)
            {
                deck.swap(target_idx, pos);
            }
        }

        let mut st = Self::deal_from_deck(deck, seed, KlondikeDraw::One);
        // Execute real legal opening moves so felt starts alive and score/moves are real
        let _ = st.move_col_to_foundation(0, 0); // AS -> Fnd 0
        let _ = st.move_col_to_foundation(1, 0); // 2S -> Fnd 0 (flips 5D)
        let _ = st.move_col_to_foundation(2, 1); // AH -> Fnd 1 (flips JH)
        let _ = st.move_col_to_col(4, 4, 3);     // 7H -> 8S (flips 10C)
        let _ = st.draw_stock();                 // QS -> Waste
        st
    }

    fn deal_from_deck(deck: Vec<Card>, seed: u64, draw_mode: KlondikeDraw) -> Self {
        let mut tableau: [Vec<Card>; KL_COLS] = Default::default();
        let mut idx = 0usize;
        for col in 0..KL_COLS {
            for row in 0..=col {
                let mut card = deck[idx];
                card.face_up = row == col;
                tableau[col].push(card);
                idx += 1;
            }
        }
        let mut stock = Vec::with_capacity(24);
        for card in deck.into_iter().skip(idx) {
            stock.push(Card::new(card.suit, card.rank, false));
        }
        Self {
            stock,
            waste: Vec::new(),
            foundations: Default::default(),
            tableau,
            draw_mode,
            score: 0,
            moves: 0,
            recycles: 0,
            won: false,
            seed,
        }
    }

    pub fn foundation_count(&self) -> usize {
        self.foundations.iter().map(|f| f.len()).sum()
    }

    #[cfg(test)]
    pub fn total_cards(&self) -> usize {
        self.stock.len()
            + self.waste.len()
            + self.foundation_count()
            + self.tableau.iter().map(|c| c.len()).sum::<usize>()
    }

    pub fn can_place_on_foundation(&self, card: Card, fnd: usize) -> bool {
        if fnd >= KL_FOUNDATIONS {
            return false;
        }
        match self.foundations[fnd].last() {
            None => card.rank == 1,
            Some(top) => top.suit == card.suit && card.rank == top.rank + 1,
        }
    }

    pub fn find_foundation_for(&self, card: Card) -> Option<usize> {
        if card.rank == 1 {
            // Prefer matching suit slot if empty, otherwise first empty slot
            let pref = card.suit.index();
            if self.foundations[pref].is_empty() {
                return Some(pref);
            }
            return (0..KL_FOUNDATIONS).find(|&f| self.foundations[f].is_empty());
        }
        (0..KL_FOUNDATIONS).find(|&f| self.can_place_on_foundation(card, f))
    }

    pub fn can_place_on_tableau(&self, card: Card, dst_col: usize) -> bool {
        if dst_col >= KL_COLS {
            return false;
        }
        match self.tableau[dst_col].last() {
            None => card.rank == 13,
            Some(top) => {
                top.face_up && top.suit.opposite_color(card.suit) && top.rank == card.rank + 1
            }
        }
    }

    fn flip_top_if_needed(&mut self, col: usize) {
        if let Some(top) = self.tableau[col].last_mut() {
            if !top.face_up {
                top.face_up = true;
                self.score += 5;
            }
        }
    }

    fn check_won(&mut self) {
        if self.foundation_count() == 52 {
            self.won = true;
        }
    }

    /// Draw 1 or 3 cards from stock to waste, or recycle waste into stock.
    pub fn draw_stock(&mut self) -> Result<String, &'static str> {
        if self.won {
            return Err("Game already won");
        }
        if !self.stock.is_empty() {
            let n = self.draw_mode.count().min(self.stock.len());
            let mut last_code = String::new();
            for _ in 0..n {
                if let Some(mut c) = self.stock.pop() {
                    c.face_up = true;
                    last_code = c.code();
                    self.waste.push(c);
                }
            }
            self.moves += 1;
            if n == 1 {
                Ok(format!("Drew {} from Stock", last_code))
            } else {
                Ok(format!("Drew {} cards (top {})", n, last_code))
            }
        } else if !self.waste.is_empty() {
            while let Some(mut c) = self.waste.pop() {
                c.face_up = false;
                self.stock.push(c);
            }
            self.recycles += 1;
            self.moves += 1;
            if self.draw_mode == KlondikeDraw::One && self.recycles > 1 {
                self.score = (self.score - 20).max(0);
            }
            Ok(format!("Recycled {} cards to Stock", self.stock.len()))
        } else {
            Err("Stock and waste are empty")
        }
    }

    pub fn move_waste_to_foundation(&mut self, fnd: usize) -> Result<String, &'static str> {
        let Some(&card) = self.waste.last() else {
            return Err("Waste is empty");
        };
        if !self.can_place_on_foundation(card, fnd) {
            return Err("Card cannot go on that foundation");
        }
        let mut c = self.waste.pop().ok_or("Waste empty")?;
        c.face_up = true;
        self.foundations[fnd].push(c);
        self.score += 10;
        self.moves += 1;
        self.check_won();
        Ok(format!("Waste {} -> Foundation {}", c.code(), fnd + 1))
    }

    pub fn move_waste_to_col(&mut self, dst_col: usize) -> Result<String, &'static str> {
        let Some(&card) = self.waste.last() else {
            return Err("Waste is empty");
        };
        if !self.can_place_on_tableau(card, dst_col) {
            return Err("Illegal move onto tableau column");
        }
        let mut c = self.waste.pop().ok_or("Waste empty")?;
        c.face_up = true;
        self.tableau[dst_col].push(c);
        self.score += 5;
        self.moves += 1;
        Ok(format!("Waste {} -> Col {}", c.code(), dst_col + 1))
    }

    pub fn move_col_to_foundation(&mut self, src_col: usize, fnd: usize) -> Result<String, &'static str> {
        if src_col >= KL_COLS {
            return Err("Invalid column");
        }
        let Some(&card) = self.tableau[src_col].last() else {
            return Err("Column is empty");
        };
        if !card.face_up || !self.can_place_on_foundation(card, fnd) {
            return Err("Card cannot go on that foundation");
        }
        let c = self.tableau[src_col].pop().ok_or("Column empty")?;
        self.foundations[fnd].push(c);
        self.score += 10;
        self.moves += 1;
        self.flip_top_if_needed(src_col);
        self.check_won();
        Ok(format!("Col {} {} -> Foundation {}", src_col + 1, c.code(), fnd + 1))
    }

    pub fn move_col_to_col(
        &mut self,
        src_col: usize,
        start_idx: usize,
        dst_col: usize,
    ) -> Result<String, &'static str> {
        if src_col >= KL_COLS || dst_col >= KL_COLS || src_col == dst_col {
            return Err("Invalid source/destination column");
        }
        if start_idx >= self.tableau[src_col].len() {
            return Err("Invalid card index");
        }
        let base_card = self.tableau[src_col][start_idx];
        if !base_card.face_up {
            return Err("Cannot move face-down cards");
        }
        // Validate sub-stack is descending alternating
        for i in start_idx..self.tableau[src_col].len() - 1 {
            let a = self.tableau[src_col][i];
            let b = self.tableau[src_col][i + 1];
            if !a.face_up || !b.face_up || !a.suit.opposite_color(b.suit) || a.rank != b.rank + 1 {
                return Err("Selected stack is not a valid sequence");
            }
        }
        if !self.can_place_on_tableau(base_card, dst_col) {
            return Err("Illegal tableau placement");
        }
        let moved: Vec<Card> = self.tableau[src_col].drain(start_idx..).collect();
        let count = moved.len();
        self.tableau[dst_col].extend(moved);
        self.moves += 1;
        self.flip_top_if_needed(src_col);
        if count == 1 {
            Ok(format!("Col {} {} -> Col {}", src_col + 1, base_card.code(), dst_col + 1))
        } else {
            Ok(format!(
                "Col {} {} ({} cards) -> Col {}",
                src_col + 1,
                base_card.code(),
                count,
                dst_col + 1
            ))
        }
    }

    pub fn move_foundation_to_col(&mut self, fnd: usize, dst_col: usize) -> Result<String, &'static str> {
        if fnd >= KL_FOUNDATIONS || dst_col >= KL_COLS {
            return Err("Invalid foundation/column");
        }
        let Some(&card) = self.foundations[fnd].last() else {
            return Err("Foundation is empty");
        };
        if !self.can_place_on_tableau(card, dst_col) {
            return Err("Illegal move from foundation");
        }
        let c = self.foundations[fnd].pop().ok_or("Empty foundation")?;
        self.tableau[dst_col].push(c);
        self.score = (self.score - 15).max(0);
        self.moves += 1;
        Ok(format!("Fnd {} {} -> Col {}", fnd + 1, c.code(), dst_col + 1))
    }

    /// Move one eligible card (tableau top or waste top) directly to its foundation.
    pub fn auto_foundation_step(&mut self) -> Option<String> {
        // Prefer tableau tops (reveals hidden cards), smallest rank first
        let mut best_col: Option<(u8, usize, usize)> = None;
        for col in 0..KL_COLS {
            if let Some(&c) = self.tableau[col].last() {
                if c.face_up {
                    if let Some(fnd) = self.find_foundation_for(c) {
                        if best_col.map_or(true, |(br, _, _)| c.rank < br) {
                            best_col = Some((c.rank, col, fnd));
                        }
                    }
                }
            }
        }
        if let Some((_, col, fnd)) = best_col {
            return self.move_col_to_foundation(col, fnd).ok();
        }
        if let Some(&c) = self.waste.last() {
            if let Some(fnd) = self.find_foundation_for(c) {
                return self.move_waste_to_foundation(fnd).ok();
            }
        }
        None
    }

    /// True when all tableau cards are face-up and stock is empty (and waste has <=1 card),
    /// meaning every remaining card can be swept cleanly to foundations!
    pub fn can_auto_complete(&self) -> bool {
        if self.won {
            return false;
        }
        if !self.stock.is_empty() || self.waste.len() > 1 {
            return false;
        }
        self.tableau
            .iter()
            .all(|col| col.iter().all(|c| c.face_up))
    }

    /// Run auto-complete until won or no foundation move remains. Returns number of cards moved.
    pub fn auto_complete_all(&mut self) -> usize {
        let mut moved = 0usize;
        for _ in 0..56 {
            if self.won {
                break;
            }
            if self.auto_foundation_step().is_some() {
                moved += 1;
            } else {
                break;
            }
        }
        moved
    }

    /// Enumerate ranked legal moves for the Smart Moves panel & Hint engine.
    pub fn smart_moves(&self) -> Vec<SmartMove> {
        let mut out = Vec::new();
        if self.won {
            return out;
        }
        if self.can_auto_complete() {
            out.push(SmartMove {
                label: String::from("Auto-Complete!"),
                detail: String::from("Sweep all cards to Foundations to win"),
                action: SmartAction::KlAutoComplete,
            });
        }
        // 1. Tableau -> Foundation
        for col in 0..KL_COLS {
            if let Some(&c) = self.tableau[col].last() {
                if c.face_up {
                    if let Some(fnd) = self.find_foundation_for(c) {
                        out.push(SmartMove {
                            label: format!("{} -> Fnd {}", c.code(), fnd + 1),
                            detail: format!("Move {} from Col {} to Foundation {}", c.code(), col + 1, fnd + 1),
                            action: SmartAction::KlColToFnd(col, fnd),
                        });
                    }
                }
            }
        }
        // 2. Waste -> Foundation
        if let Some(&c) = self.waste.last() {
            if let Some(fnd) = self.find_foundation_for(c) {
                out.push(SmartMove {
                    label: format!("W:{} -> Fnd {}", c.code(), fnd + 1),
                    detail: format!("Move Waste {} to Foundation {}", c.code(), fnd + 1),
                    action: SmartAction::KlWasteToFnd(fnd),
                });
            }
        }
        // 3. Tableau -> Tableau (prioritize moves that reveal face-down cards or clear non-King cols)
        for src in 0..KL_COLS {
            let Some(first_up) = self.tableau[src].iter().position(|c| c.face_up) else {
                continue;
            };
            let base = self.tableau[src][first_up];
            // Avoid pointless King-on-empty to another empty column
            for dst in 0..KL_COLS {
                if src == dst {
                    continue;
                }
                if base.rank == 13 && first_up == 0 && self.tableau[dst].is_empty() {
                    continue;
                }
                if self.can_place_on_tableau(base, dst) {
                    let dst_lbl = self.tableau[dst]
                        .last()
                        .map(|c| c.code())
                        .unwrap_or_else(|| String::from("Empty"));
                    out.push(SmartMove {
                        label: format!("{} C{}->C{}", base.code(), src + 1, dst + 1),
                        detail: format!(
                            "Move {} from Col {} onto Col {} ({})",
                            base.code(),
                            src + 1,
                            dst + 1,
                            dst_lbl
                        ),
                        action: SmartAction::KlColToCol(src, first_up, dst),
                    });
                }
            }
        }
        // 4. Waste -> Tableau
        if let Some(&c) = self.waste.last() {
            for dst in 0..KL_COLS {
                if self.can_place_on_tableau(c, dst) {
                    out.push(SmartMove {
                        label: format!("W:{} -> C{}", c.code(), dst + 1),
                        detail: format!("Move Waste {} onto Col {}", c.code(), dst + 1),
                        action: SmartAction::KlWasteToCol(dst),
                    });
                }
            }
        }
        // 5. Stock draw / recycle
        if !self.stock.is_empty() || !self.waste.is_empty() {
            let lbl = if !self.stock.is_empty() {
                format!("Draw ({})", self.stock.len())
            } else {
                String::from("Recycle Stock")
            };
            out.push(SmartMove {
                label: lbl,
                detail: String::from("Draw next card(s) from Stock"),
                action: SmartAction::KlDraw,
            });
        }
        out
    }

    pub fn compute_hint(&self) -> Option<HintSuggestion> {
        let moves = self.smart_moves();
        let best = moves.first()?;
        let (src, dst) = match best.action {
            SmartAction::KlDraw => (PileRef::Stock, Some(PileRef::Waste)),
            SmartAction::KlWasteToFnd(f) => (PileRef::Waste, Some(PileRef::Foundation(f))),
            SmartAction::KlWasteToCol(c) => (PileRef::Waste, Some(PileRef::Column(c))),
            SmartAction::KlColToFnd(c, f) => {
                let idx = self.tableau[c].len().saturating_sub(1);
                (PileRef::ColumnCard(c, idx), Some(PileRef::Foundation(f)))
            }
            SmartAction::KlColToCol(s, idx, d) => {
                (PileRef::ColumnCard(s, idx), Some(PileRef::Column(d)))
            }
            SmartAction::KlAutoComplete => (PileRef::Foundation(0), None),
            _ => (PileRef::Stock, None),
        };
        Some(HintSuggestion {
            src,
            dst,
            description: format!("Hint: {}", best.detail),
        })
    }
}
