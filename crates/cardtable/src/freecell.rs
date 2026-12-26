//! Game 2 — FreeCell Solitaire (All 52 cards face-up across 8 cascades, 4 Free Cells,
//! 4 Foundations, exact supermove capacity `(1 + empty_free) * 2^(empty_cascades)`,
//! alternating-color descending stack moves, safe/forced Auto-Foundation, and Auto-Complete).

use alloc::{format, string::String, vec::Vec};

use crate::cards::{standard_deck, Card, HintSuggestion, PileRef, Rng, SmartAction, SmartMove};

pub const FC_CELLS: usize = 4;
pub const FC_FOUNDATIONS: usize = 4;
pub const FC_CASCADES: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeCellState {
    pub freecells: [Option<Card>; FC_CELLS],
    pub foundations: [Vec<Card>; FC_FOUNDATIONS],
    pub cascades: [Vec<Card>; FC_CASCADES],
    pub safe_auto: bool,
    pub score: i32,
    pub moves: u32,
    pub won: bool,
    pub seed: u64,
}

/// Exact classic FreeCell supermove capacity formula (pure integer):
/// `(1 + empty_free) * 2^(empty_other_cascades)`.
#[inline]
pub const fn supermove_capacity(empty_free: usize, empty_other_cascades: usize) -> usize {
    let shift = if empty_other_cascades > 8 {
        8
    } else {
        empty_other_cascades
    };
    (1 + empty_free) << shift
}

impl FreeCellState {
    pub fn new_deal(seed: u64) -> Self {
        let mut deck = standard_deck(true);
        let mut rng = Rng::new(seed);
        rng.shuffle(&mut deck);
        let mut cascades: [Vec<Card>; FC_CASCADES] = Default::default();
        for (i, card) in deck.into_iter().enumerate() {
            cascades[i % FC_CASCADES].push(card);
        }
        Self {
            freecells: [None; FC_CELLS],
            foundations: Default::default(),
            cascades,
            safe_auto: true,
            score: 0,
            moves: 0,
            won: false,
            seed,
        }
    }

    pub fn empty_free_count(&self) -> usize {
        self.freecells.iter().filter(|c| c.is_none()).count()
    }

    pub fn empty_cascade_count(&self) -> usize {
        self.cascades.iter().filter(|c| c.is_empty()).count()
    }

    /// General display supermove capacity `(1 + empty_free) * 2^(empty_cascades)`.
    pub fn display_supermove_capacity(&self) -> usize {
        supermove_capacity(self.empty_free_count(), self.empty_cascade_count())
    }

    /// Exact legal supermove capacity when moving a stack onto `dst_col`
    /// (excluding `dst_col` itself if it is empty!).
    pub fn max_supermove_to(&self, dst_col: usize) -> usize {
        let empty_free = self.empty_free_count();
        let empty_other = self
            .cascades
            .iter()
            .enumerate()
            .filter(|&(i, col)| col.is_empty() && i != dst_col)
            .count();
        supermove_capacity(empty_free, empty_other)
    }

    pub fn foundation_count(&self) -> usize {
        self.foundations.iter().map(|f| f.len()).sum()
    }

    #[cfg(test)]
    pub fn total_cards(&self) -> usize {
        self.freecells.iter().filter(|c| c.is_some()).count()
            + self.foundation_count()
            + self.cascades.iter().map(|c| c.len()).sum::<usize>()
    }

    pub fn first_empty_freecell(&self) -> Option<usize> {
        self.freecells.iter().position(|c| c.is_none())
    }

    pub fn can_place_on_foundation(&self, card: Card, fnd: usize) -> bool {
        if fnd >= FC_FOUNDATIONS {
            return false;
        }
        match self.foundations[fnd].last() {
            None => card.rank == 1,
            Some(top) => top.suit == card.suit && card.rank == top.rank + 1,
        }
    }

    pub fn find_foundation_for(&self, card: Card) -> Option<usize> {
        if card.rank == 1 {
            let pref = card.suit.index();
            if self.foundations[pref].is_empty() {
                return Some(pref);
            }
            return (0..FC_FOUNDATIONS).find(|&f| self.foundations[f].is_empty());
        }
        (0..FC_FOUNDATIONS).find(|&f| self.can_place_on_foundation(card, f))
    }

    /// Check if moving `card` to foundation is "safe" (both opposite-color foundations
    /// already have rank >= card.rank - 1, or card is Ace/2).
    pub fn is_safe_foundation_move(&self, card: Card) -> bool {
        if card.rank <= 2 {
            return true;
        }
        let mut opp_min = 13u8;
        let mut opp_found = 0usize;
        for f in &self.foundations {
            if let Some(&top) = f.last() {
                if top.suit.opposite_color(card.suit) {
                    opp_found += 1;
                    if top.rank < opp_min {
                        opp_min = top.rank;
                    }
                }
            }
        }
        if opp_found < 2 {
            opp_min = 0;
        }
        opp_min + 1 >= card.rank
    }

    pub fn is_valid_alternating_tail(col: &[Card], start_idx: usize) -> bool {
        if start_idx >= col.len() {
            return false;
        }
        for i in start_idx..col.len() - 1 {
            let a = col[i];
            let b = col[i + 1];
            if !a.suit.opposite_color(b.suit) || a.rank != b.rank + 1 {
                return false;
            }
        }
        true
    }

    pub fn can_place_on_cascade(&self, card: Card, dst_col: usize) -> bool {
        if dst_col >= FC_CASCADES {
            return false;
        }
        match self.cascades[dst_col].last() {
            None => true, // Any legal sequence fits on an empty cascade
            Some(top) => top.suit.opposite_color(card.suit) && top.rank == card.rank + 1,
        }
    }

    fn check_won(&mut self) {
        if self.foundation_count() == 52 {
            self.won = true;
        }
    }

    pub fn move_col_to_freecell(&mut self, src_col: usize, cell: usize) -> Result<String, &'static str> {
        if src_col >= FC_CASCADES || cell >= FC_CELLS {
            return Err("Invalid cascade/freecell");
        }
        if self.freecells[cell].is_some() {
            return Err("Free cell is occupied");
        }
        let card = self.cascades[src_col].pop().ok_or("Cascade is empty")?;
        self.freecells[cell] = Some(card);
        self.moves += 1;
        Ok(format!("C{} {} -> Free {}", src_col + 1, card.code(), cell + 1))
    }

    pub fn move_freecell_to_col(&mut self, cell: usize, dst_col: usize) -> Result<String, &'static str> {
        if cell >= FC_CELLS || dst_col >= FC_CASCADES {
            return Err("Invalid freecell/cascade");
        }
        let card = self.freecells[cell].ok_or("Free cell is empty")?;
        if !self.can_place_on_cascade(card, dst_col) {
            return Err("Illegal move onto cascade");
        }
        self.freecells[cell] = None;
        self.cascades[dst_col].push(card);
        self.score += 5;
        self.moves += 1;
        Ok(format!("Free {} {} -> C{}", cell + 1, card.code(), dst_col + 1))
    }

    pub fn move_freecell_to_foundation(&mut self, cell: usize, fnd: usize) -> Result<String, &'static str> {
        if cell >= FC_CELLS || fnd >= FC_FOUNDATIONS {
            return Err("Invalid freecell/foundation");
        }
        let card = self.freecells[cell].ok_or("Free cell is empty")?;
        if !self.can_place_on_foundation(card, fnd) {
            return Err("Card cannot go on foundation");
        }
        self.freecells[cell] = None;
        self.foundations[fnd].push(card);
        self.score += 15;
        self.moves += 1;
        self.check_won();
        Ok(format!("Free {} {} -> Fnd {}", cell + 1, card.code(), fnd + 1))
    }

    pub fn move_col_to_foundation(&mut self, src_col: usize, fnd: usize) -> Result<String, &'static str> {
        if src_col >= FC_CASCADES || fnd >= FC_FOUNDATIONS {
            return Err("Invalid cascade/foundation");
        }
        let Some(&card) = self.cascades[src_col].last() else {
            return Err("Cascade is empty");
        };
        if !self.can_place_on_foundation(card, fnd) {
            return Err("Card cannot go on foundation");
        }
        let c = self.cascades[src_col].pop().ok_or("Cascade empty")?;
        self.foundations[fnd].push(c);
        self.score += 15;
        self.moves += 1;
        self.check_won();
        Ok(format!("C{} {} -> Fnd {}", src_col + 1, c.code(), fnd + 1))
    }

    pub fn move_col_to_col(
        &mut self,
        src_col: usize,
        start_idx: usize,
        dst_col: usize,
    ) -> Result<String, &'static str> {
        if src_col >= FC_CASCADES || dst_col >= FC_CASCADES || src_col == dst_col {
            return Err("Invalid cascade indices");
        }
        if !Self::is_valid_alternating_tail(&self.cascades[src_col], start_idx) {
            return Err("Selected cards are not an alternating descending sequence");
        }
        let count = self.cascades[src_col].len() - start_idx;
        let cap = self.max_supermove_to(dst_col);
        if count > cap {
            return Err("Stack exceeds supermove capacity");
        }
        let base = self.cascades[src_col][start_idx];
        if !self.can_place_on_cascade(base, dst_col) {
            return Err("Illegal destination cascade");
        }
        let moved: Vec<Card> = self.cascades[src_col].drain(start_idx..).collect();
        self.cascades[dst_col].extend(moved);
        self.moves += 1;
        if count == 1 {
            Ok(format!("C{} {} -> C{}", src_col + 1, base.code(), dst_col + 1))
        } else {
            Ok(format!("C{} {} (x{}) -> C{}", src_col + 1, base.code(), count, dst_col + 1))
        }
    }

    /// Move one eligible card to foundation. When `respect_safe` is true, only safe moves run.
    pub fn auto_foundation_step(&mut self, respect_safe: bool) -> Option<String> {
        let mut best_free: Option<(u8, usize, usize)> = None;
        for (cell, slot) in self.freecells.iter().enumerate() {
            if let Some(c) = *slot {
                if !respect_safe || self.is_safe_foundation_move(c) {
                    if let Some(fnd) = self.find_foundation_for(c) {
                        if best_free.map_or(true, |(br, _, _)| c.rank < br) {
                            best_free = Some((c.rank, cell, fnd));
                        }
                    }
                }
            }
        }
        let mut best_col: Option<(u8, usize, usize)> = None;
        for col in 0..FC_CASCADES {
            if let Some(&c) = self.cascades[col].last() {
                if !respect_safe || self.is_safe_foundation_move(c) {
                    if let Some(fnd) = self.find_foundation_for(c) {
                        if best_col.map_or(true, |(br, _, _)| c.rank < br) {
                            best_col = Some((c.rank, col, fnd));
                        }
                    }
                }
            }
        }
        match (best_free, best_col) {
            (Some((fr, cell, fnd)), Some((cr, col, cfnd))) => {
                if fr <= cr {
                    self.move_freecell_to_foundation(cell, fnd).ok()
                } else {
                    self.move_col_to_foundation(col, cfnd).ok()
                }
            }
            (Some((_, cell, fnd)), None) => self.move_freecell_to_foundation(cell, fnd).ok(),
            (None, Some((_, col, fnd))) => self.move_col_to_foundation(col, fnd).ok(),
            (None, None) => None,
        }
    }

    /// True when every cascade has non-increasing rank from bottom to top (no lower card buried).
    pub fn can_auto_complete(&self) -> bool {
        if self.won {
            return false;
        }
        self.cascades.iter().all(|col| {
            col.windows(2).all(|w| w[0].rank >= w[1].rank)
        })
    }

    pub fn auto_complete_all(&mut self) -> usize {
        let mut moved = 0usize;
        for _ in 0..56 {
            if self.won {
                break;
            }
            if self.auto_foundation_step(false).is_some() {
                moved += 1;
            } else {
                break;
            }
        }
        moved
    }

    /// Longest valid movable sequence start index for cascade `col`.
    pub fn movable_tail_start(&self, col: usize) -> Option<usize> {
        let len = self.cascades[col].len();
        if len == 0 {
            return None;
        }
        let mut start = len - 1;
        while start > 0 {
            let a = self.cascades[col][start - 1];
            let b = self.cascades[col][start];
            if a.suit.opposite_color(b.suit) && a.rank == b.rank + 1 {
                start -= 1;
            } else {
                break;
            }
        }
        Some(start)
    }

    pub fn smart_moves(&self) -> Vec<SmartMove> {
        let mut out = Vec::new();
        if self.won {
            return out;
        }
        if self.can_auto_complete() {
            out.push(SmartMove {
                label: String::from("Auto-Complete!"),
                detail: String::from("Sweep all remaining cards to Foundations"),
                action: SmartAction::FcAutoComplete,
            });
        }
        // 1. FreeCell -> Foundation
        for (cell, slot) in self.freecells.iter().enumerate() {
            if let Some(c) = *slot {
                if let Some(fnd) = self.find_foundation_for(c) {
                    out.push(SmartMove {
                        label: format!("F{}:{} -> Fnd", cell + 1, c.code()),
                        detail: format!("Move {} from Free {} to Foundation {}", c.code(), cell + 1, fnd + 1),
                        action: SmartAction::FcFreeToFnd(cell, fnd),
                    });
                }
            }
        }
        // 2. Cascade -> Foundation
        for col in 0..FC_CASCADES {
            if let Some(&c) = self.cascades[col].last() {
                if let Some(fnd) = self.find_foundation_for(c) {
                    out.push(SmartMove {
                        label: format!("{} -> Fnd {}", c.code(), fnd + 1),
                        detail: format!("Move {} from C{} to Foundation {}", c.code(), col + 1, fnd + 1),
                        action: SmartAction::FcColToFnd(col, fnd),
                    });
                }
            }
        }
        // 3. FreeCell -> non-empty Cascade (build runs)
        for (cell, slot) in self.freecells.iter().enumerate() {
            if let Some(c) = *slot {
                for dst in 0..FC_CASCADES {
                    if !self.cascades[dst].is_empty() && self.can_place_on_cascade(c, dst) {
                        out.push(SmartMove {
                            label: format!("F{}:{} -> C{}", cell + 1, c.code(), dst + 1),
                            detail: format!("Move Free {} {} onto C{}", cell + 1, c.code(), dst + 1),
                            action: SmartAction::FcFreeToCol(cell, dst),
                        });
                    }
                }
            }
        }
        // 4. Cascade stack -> non-empty Cascade
        for src in 0..FC_CASCADES {
            let Some(tail_start) = self.movable_tail_start(src) else {
                continue;
            };
            let len = self.cascades[src].len();
            for dst in 0..FC_CASCADES {
                if src == dst || self.cascades[dst].is_empty() {
                    continue;
                }
                let cap = self.max_supermove_to(dst);
                let earliest = len.saturating_sub(cap).max(tail_start);
                for idx in earliest..len {
                    let base = self.cascades[src][idx];
                    if self.can_place_on_cascade(base, dst) {
                        let cnt = len - idx;
                        let lbl = if cnt == 1 {
                            format!("{} C{}->C{}", base.code(), src + 1, dst + 1)
                        } else {
                            format!("{}x{} C{}->C{}", base.code(), cnt, src + 1, dst + 1)
                        };
                        out.push(SmartMove {
                            label: lbl,
                            detail: format!("Move {} (x{}) from C{} to C{}", base.code(), cnt, src + 1, dst + 1),
                            action: SmartAction::FcColToCol(src, idx, dst),
                        });
                        break;
                    }
                }
            }
        }
        // 5. Cascade -> Empty Cascade (only if source has cards below the moved tail)
        for src in 0..FC_CASCADES {
            let Some(tail_start) = self.movable_tail_start(src) else {
                continue;
            };
            if tail_start == 0 {
                continue;
            }
            if let Some(dst) = self.cascades.iter().position(|c| c.is_empty()) {
                let len = self.cascades[src].len();
                let cap = self.max_supermove_to(dst);
                let idx = len.saturating_sub(cap).max(tail_start);
                let base = self.cascades[src][idx];
                out.push(SmartMove {
                    label: format!("{} C{}->C{}", base.code(), src + 1, dst + 1),
                    detail: format!("Move {} from C{} into empty C{}", base.code(), src + 1, dst + 1),
                    action: SmartAction::FcColToCol(src, idx, dst),
                });
            }
        }
        // 6. Park top card into FreeCell (when uncovering a helpful card)
        if let Some(cell) = self.first_empty_freecell() {
            for src in 0..FC_CASCADES {
                if self.cascades[src].len() >= 2 {
                    let top = self.cascades[src][self.cascades[src].len() - 1];
                    out.push(SmartMove {
                        label: format!("{} C{}->F{}", top.code(), src + 1, cell + 1),
                        detail: format!("Park {} from C{} into Free Cell {}", top.code(), src + 1, cell + 1),
                        action: SmartAction::FcColToFree(src, cell),
                    });
                    if out.len() >= 12 {
                        break;
                    }
                }
            }
        }
        out
    }

    pub fn compute_hint(&self) -> Option<HintSuggestion> {
        let moves = self.smart_moves();
        let best = moves.first()?;
        let (src, dst) = match best.action {
            SmartAction::FcFreeToFnd(c, f) => (PileRef::FreeCell(c), Some(PileRef::Foundation(f))),
            SmartAction::FcColToFnd(col, f) => {
                let idx = self.cascades[col].len().saturating_sub(1);
                (PileRef::ColumnCard(col, idx), Some(PileRef::Foundation(f)))
            }
            SmartAction::FcFreeToCol(c, d) => (PileRef::FreeCell(c), Some(PileRef::Column(d))),
            SmartAction::FcColToCol(s, idx, d) => {
                (PileRef::ColumnCard(s, idx), Some(PileRef::Column(d)))
            }
            SmartAction::FcColToFree(s, c) => {
                let idx = self.cascades[s].len().saturating_sub(1);
                (PileRef::ColumnCard(s, idx), Some(PileRef::FreeCell(c)))
            }
            SmartAction::FcAutoComplete => (PileRef::Foundation(0), None),
            _ => (PileRef::Column(0), None),
        };
        Some(HintSuggestion {
            src,
            dst,
            description: format!("Hint: {}", best.detail),
        })
    }
}
