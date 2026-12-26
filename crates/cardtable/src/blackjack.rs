//! Game 4 — Blackjack AI (6-deck shoe, Casino Dealer hits soft 17 & stands hard 17,
//! exact soft-Ace valuation, 3:2 Blackjack payout, Hit / Stand / Double Down,
//! chip bankroll starting at $1,000, $25/$50/$100 bet steppers, basic-strategy Hint).

use alloc::{format, string::String, vec::Vec};

use crate::cards::{standard_deck, Card, HintSuggestion, PileRef, Rng, SmartAction, SmartMove};

pub const BJ_START_BANKROLL: i32 = 1000;
pub const BJ_MIN_BET: i32 = 25;
pub const BJ_MAX_BET: i32 = 500;
pub const BJ_SHOE_DECKS: usize = 6;
pub const BJ_CUT_CARD: usize = 52;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandValue {
    pub total: u8,
    pub soft: bool,
    pub is_blackjack: bool,
    pub is_bust: bool,
}

/// Exact Blackjack soft-Ace hand valuation (pure integer).
pub fn evaluate_hand(cards: &[Card]) -> HandValue {
    let mut total: u16 = 0;
    let mut aces: u8 = 0;
    for &c in cards {
        match c.rank {
            1 => {
                aces += 1;
                total += 1;
            }
            2..=10 => total += c.rank as u16,
            11..=13 => total += 10,
            _ => {}
        }
    }
    let mut soft = false;
    if aces > 0 && total + 10 <= 21 {
        total += 10;
        soft = true;
    }
    let total = total as u8;
    HandValue {
        total,
        soft,
        is_blackjack: cards.len() == 2 && total == 21,
        is_bust: total > 21,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BjPhase {
    Betting = 0,
    PlayerTurn = 1,
    RoundOver = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BjOutcome {
    None = 0,
    PlayerBlackjack = 1,
    PlayerWin = 2,
    DealerBust = 3,
    Push = 4,
    DealerWin = 5,
    DealerBlackjack = 6,
    PlayerBust = 7,
}

impl BjOutcome {
    pub const fn label(self) -> &'static str {
        match self {
            BjOutcome::None => "Your Turn",
            BjOutcome::PlayerBlackjack => "BLACKJACK! 3:2 Payout",
            BjOutcome::PlayerWin => "You Win!",
            BjOutcome::DealerBust => "Dealer Busts! You Win",
            BjOutcome::Push => "Push (Bet Returned)",
            BjOutcome::DealerWin => "Dealer Wins",
            BjOutcome::DealerBlackjack => "Dealer Blackjack",
            BjOutcome::PlayerBust => "Bust! Dealer Wins",
        }
    }

    #[cfg(test)]
    pub const fn is_player_win(self) -> bool {
        matches!(
            self,
            BjOutcome::PlayerBlackjack | BjOutcome::PlayerWin | BjOutcome::DealerBust
        )
    }

    #[cfg(test)]
    pub const fn is_player_loss(self) -> bool {
        matches!(
            self,
            BjOutcome::DealerWin | BjOutcome::DealerBlackjack | BjOutcome::PlayerBust
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlackjackState {
    pub shoe: Vec<Card>,
    pub dealer_hand: Vec<Card>,
    pub player_hand: Vec<Card>,
    pub bankroll: i32,
    pub bet: i32,
    pub active_wager: i32,
    pub doubled: bool,
    pub phase: BjPhase,
    pub outcome: BjOutcome,
    pub last_payout_delta: i32,
    pub hands_played: u32,
    pub seed: u64,
    pub rng_state: u64,
}

impl BlackjackState {
    pub fn new_table(seed: u64, bankroll: i32) -> Self {
        let mut st = Self {
            shoe: Vec::new(),
            dealer_hand: Vec::new(),
            player_hand: Vec::new(),
            bankroll: bankroll.max(0),
            bet: 50.min(bankroll.max(BJ_MIN_BET)),
            active_wager: 0,
            doubled: false,
            phase: BjPhase::Betting,
            outcome: BjOutcome::None,
            last_payout_delta: 0,
            hands_played: 0,
            seed,
            rng_state: seed.wrapping_add(1),
        };
        st.reshuffle_shoe();
        // Deal an inviting first live hand right away so the Blackjack felt has cards ready
        if st.bankroll >= st.bet {
            let _ = st.deal_hand();
        }
        st
    }

    /// Construct a deterministic test table in `Betting` phase without auto-dealing.
    #[cfg(test)]
    pub fn new_betting(seed: u64, bankroll: i32) -> Self {
        let mut st = Self {
            shoe: Vec::new(),
            dealer_hand: Vec::new(),
            player_hand: Vec::new(),
            bankroll: bankroll.max(0),
            bet: 50.min(bankroll.max(BJ_MIN_BET)),
            active_wager: 0,
            doubled: false,
            phase: BjPhase::Betting,
            outcome: BjOutcome::None,
            last_payout_delta: 0,
            hands_played: 0,
            seed,
            rng_state: seed.wrapping_add(1),
        };
        st.reshuffle_shoe();
        st
    }

    pub fn reshuffle_shoe(&mut self) {
        self.shoe.clear();
        self.shoe.reserve(BJ_SHOE_DECKS * 52);
        for _ in 0..BJ_SHOE_DECKS {
            self.shoe.extend(standard_deck(false));
        }
        let mut rng = Rng::new(self.rng_state);
        rng.shuffle(&mut self.shoe);
        self.rng_state = rng.next_u64();
    }

    fn draw_card(&mut self, face_up: bool) -> Card {
        if self.shoe.is_empty() {
            self.reshuffle_shoe();
        }
        let mut c = self
            .shoe
            .pop()
            .unwrap_or(Card::new(crate::cards::Suit::Spades, 10, face_up));
        c.face_up = face_up;
        c
    }

    pub fn player_value(&self) -> HandValue {
        evaluate_hand(&self.player_hand)
    }

    pub fn dealer_full_value(&self) -> HandValue {
        evaluate_hand(&self.dealer_hand)
    }

    pub fn dealer_visible_value(&self) -> HandValue {
        let vis: Vec<Card> = self.dealer_hand.iter().copied().filter(|c| c.face_up).collect();
        evaluate_hand(&vis)
    }

    pub fn can_deal(&self) -> bool {
        matches!(self.phase, BjPhase::Betting | BjPhase::RoundOver)
            && self.bankroll >= BJ_MIN_BET
    }

    pub fn can_hit(&self) -> bool {
        self.phase == BjPhase::PlayerTurn && !self.player_value().is_bust
    }

    pub fn can_stand(&self) -> bool {
        self.phase == BjPhase::PlayerTurn
    }

    pub fn can_double(&self) -> bool {
        self.phase == BjPhase::PlayerTurn
            && self.player_hand.len() == 2
            && !self.doubled
            && self.bankroll >= self.active_wager
    }

    pub fn set_bet(&mut self, amount: i32) -> Result<String, &'static str> {
        if self.phase == BjPhase::PlayerTurn {
            return Err("Finish current hand before changing bet");
        }
        let max_allowed = self.bankroll.min(BJ_MAX_BET).max(BJ_MIN_BET);
        let clamped = amount.clamp(BJ_MIN_BET, max_allowed);
        if clamped > self.bankroll && self.bankroll >= BJ_MIN_BET {
            self.bet = self.bankroll;
        } else {
            self.bet = clamped;
        }
        Ok(format!("Bet set to ${}", self.bet))
    }

    pub fn adjust_bet(&mut self, delta: i32) -> Result<String, &'static str> {
        self.set_bet(self.bet + delta)
    }

    pub fn rebuy_chips(&mut self) -> String {
        if self.phase == BjPhase::PlayerTurn {
            // Forfeit current hand cleanly if rebuying mid-hand isn't allowed
            return String::from("Finish current hand before rebuying");
        }
        self.bankroll = BJ_START_BANKROLL;
        self.bet = 50;
        self.phase = BjPhase::Betting;
        self.outcome = BjOutcome::None;
        self.dealer_hand.clear();
        self.player_hand.clear();
        String::from("Bankroll reloaded to $1,000")
    }

    /// Start a new hand by deducting `bet`, dealing 2 cards each, and checking natural Blackjacks.
    pub fn deal_hand(&mut self) -> Result<String, &'static str> {
        if self.phase == BjPhase::PlayerTurn {
            return Err("Hand already in progress");
        }
        if self.bankroll < BJ_MIN_BET {
            return Err("Insufficient chips — press Rebuy ($1,000)");
        }
        if self.shoe.len() < BJ_CUT_CARD {
            self.reshuffle_shoe();
        }
        let wager = self.bet.clamp(BJ_MIN_BET, self.bankroll.min(BJ_MAX_BET));
        self.bet = wager;
        self.bankroll -= wager;
        self.active_wager = wager;
        self.doubled = false;
        self.outcome = BjOutcome::None;
        self.last_payout_delta = 0;
        self.dealer_hand.clear();
        self.player_hand.clear();

        let p1 = self.draw_card(true);
        let d1 = self.draw_card(true);
        let p2 = self.draw_card(true);
        let d2 = self.draw_card(false); // Dealer hole card face-down
        self.player_hand.push(p1);
        self.dealer_hand.push(d1);
        self.player_hand.push(p2);
        self.dealer_hand.push(d2);
        self.hands_played += 1;

        self.resolve_initial_blackjacks()
    }

    /// Deal specific predetermined cards (for deterministic tests of soft-17 / 3:2 Blackjack).
    #[cfg(test)]
    pub fn deal_custom_hand(
        &mut self,
        p1: Card,
        p2: Card,
        d1: Card,
        d2: Card,
        wager: i32,
    ) -> Result<String, &'static str> {
        if wager > self.bankroll || wager <= 0 {
            return Err("Invalid wager");
        }
        self.bet = wager;
        self.bankroll -= wager;
        self.active_wager = wager;
        self.doubled = false;
        self.outcome = BjOutcome::None;
        self.last_payout_delta = 0;
        self.player_hand = alloc::vec![
            Card::new(p1.suit, p1.rank, true),
            Card::new(p2.suit, p2.rank, true),
        ];
        self.dealer_hand = alloc::vec![
            Card::new(d1.suit, d1.rank, true),
            Card::new(d2.suit, d2.rank, false),
        ];
        self.hands_played += 1;
        self.resolve_initial_blackjacks()
    }

    fn resolve_initial_blackjacks(&mut self) -> Result<String, &'static str> {
        let pv = self.player_value();
        let dv = self.dealer_full_value();
        if pv.is_blackjack || dv.is_blackjack {
            self.reveal_dealer_hole();
            self.phase = BjPhase::RoundOver;
            if pv.is_blackjack && dv.is_blackjack {
                self.bankroll += self.active_wager;
                self.outcome = BjOutcome::Push;
                self.last_payout_delta = 0;
                Ok(String::from("Both have Blackjack — Push! Bet returned"))
            } else if pv.is_blackjack {
                // Exact 3:2 Blackjack payout (pure integer)
                let bonus = (self.active_wager * 3) / 2;
                self.bankroll += self.active_wager + bonus;
                self.outcome = BjOutcome::PlayerBlackjack;
                self.last_payout_delta = bonus;
                Ok(format!("BLACKJACK! 3:2 payout (+${})", bonus))
            } else {
                self.outcome = BjOutcome::DealerBlackjack;
                self.last_payout_delta = -self.active_wager;
                Ok(format!("Dealer has Blackjack (-${})", self.active_wager))
            }
        } else {
            self.phase = BjPhase::PlayerTurn;
            let p_desc = format_hand_val(pv);
            Ok(format!(
                "Dealt ${} hand: Player {} vs Dealer {}",
                self.active_wager,
                p_desc,
                self.dealer_hand[0].code()
            ))
        }
    }

    fn reveal_dealer_hole(&mut self) {
        for c in &mut self.dealer_hand {
            c.face_up = true;
        }
    }

    pub fn hit(&mut self) -> Result<String, &'static str> {
        if !self.can_hit() {
            return Err("Cannot Hit right now");
        }
        let card = self.draw_card(true);
        self.player_hand.push(card);
        let pv = self.player_value();
        if pv.is_bust {
            self.reveal_dealer_hole();
            self.phase = BjPhase::RoundOver;
            self.outcome = BjOutcome::PlayerBust;
            self.last_payout_delta = -self.active_wager;
            Ok(format!("Hit {} -> Bust ({}) (-${})", card.code(), pv.total, self.active_wager))
        } else if pv.total == 21 {
            let res = self.run_dealer_ai_and_settle();
            Ok(format!("Hit {} -> 21! {}", card.code(), res))
        } else {
            Ok(format!("Hit {} -> Player {}", card.code(), format_hand_val(pv)))
        }
    }

    pub fn stand(&mut self) -> Result<String, &'static str> {
        if !self.can_stand() {
            return Err("Cannot Stand right now");
        }
        Ok(self.run_dealer_ai_and_settle())
    }

    pub fn double_down(&mut self) -> Result<String, &'static str> {
        if !self.can_double() {
            return Err("Double Down requires 2 cards and enough chips");
        }
        self.bankroll -= self.active_wager;
        self.active_wager *= 2;
        self.doubled = true;
        let card = self.draw_card(true);
        self.player_hand.push(card);
        let pv = self.player_value();
        if pv.is_bust {
            self.reveal_dealer_hole();
            self.phase = BjPhase::RoundOver;
            self.outcome = BjOutcome::PlayerBust;
            self.last_payout_delta = -self.active_wager;
            Ok(format!(
                "Doubled (${}) & drew {} -> Bust ({}) (-${})",
                self.active_wager, card.code(), pv.total, self.active_wager
            ))
        } else {
            let res = self.run_dealer_ai_and_settle();
            Ok(format!("Doubled (${}) & drew {} -> {}", self.active_wager, card.code(), res))
        }
    }

    /// Casino Dealer AI: reveals hole card, HITS Soft 17 (`total == 17 && soft`),
    /// STANDS Hard 17 (`total >= 17 && !soft`) and >= 18.
    pub fn run_dealer_ai_and_settle(&mut self) -> String {
        self.reveal_dealer_hole();
        loop {
            let dv = self.dealer_full_value();
            let must_hit = dv.total < 17 || (dv.total == 17 && dv.soft);
            if must_hit {
                let c = self.draw_card(true);
                self.dealer_hand.push(c);
            } else {
                break;
            }
        }
        let pv = self.player_value();
        let dv = self.dealer_full_value();
        self.phase = BjPhase::RoundOver;

        if dv.is_bust {
            self.bankroll += self.active_wager * 2;
            self.outcome = BjOutcome::DealerBust;
            self.last_payout_delta = self.active_wager;
            format!(
                "Dealer busts ({})! You win +${}",
                dv.total, self.active_wager
            )
        } else if pv.total > dv.total {
            self.bankroll += self.active_wager * 2;
            self.outcome = BjOutcome::PlayerWin;
            self.last_payout_delta = self.active_wager;
            format!(
                "You {} beat Dealer {} (+${})",
                pv.total, dv.total, self.active_wager
            )
        } else if pv.total == dv.total {
            self.bankroll += self.active_wager;
            self.outcome = BjOutcome::Push;
            self.last_payout_delta = 0;
            format!("Push at {} — Bet ${} returned", pv.total, self.active_wager)
        } else {
            self.outcome = BjOutcome::DealerWin;
            self.last_payout_delta = -self.active_wager;
            format!(
                "Dealer {} beats your {} (-${})",
                dv.total, pv.total, self.active_wager
            )
        }
    }

    /// Casino basic strategy recommendation (pure integer).
    pub fn compute_hint(&self) -> Option<HintSuggestion> {
        if self.phase != BjPhase::PlayerTurn {
            if self.bankroll < BJ_MIN_BET {
                return Some(HintSuggestion {
                    src: PileRef::BjAction(0),
                    dst: None,
                    description: String::from("Hint: Bankroll low — click Rebuy ($1,000) to reload chips"),
                });
            }
            return Some(HintSuggestion {
                src: PileRef::BjAction(0),
                dst: None,
                description: format!("Hint: Click Deal to play a ${} hand", self.bet),
            });
        }
        let pv = self.player_value();
        let up = self
            .dealer_hand
            .first()
            .map(|c| c.blackjack_base_value())
            .unwrap_or(10);
        let can_dbl = self.can_double();

        let (act_idx, act_name) = if pv.soft {
            match pv.total {
                0..=14 => {
                    if can_dbl && (up == 5 || up == 6) {
                        (3, "Double Down")
                    } else {
                        (1, "Hit")
                    }
                }
                15..=16 => {
                    if can_dbl && (4..=6).contains(&up) {
                        (3, "Double Down")
                    } else {
                        (1, "Hit")
                    }
                }
                17 => {
                    if can_dbl && (3..=6).contains(&up) {
                        (3, "Double Down")
                    } else {
                        (1, "Hit")
                    }
                }
                18 => {
                    if can_dbl && (3..=6).contains(&up) {
                        (3, "Double Down")
                    } else if up == 2 || up == 7 || up == 8 {
                        (2, "Stand")
                    } else {
                        (1, "Hit")
                    }
                }
                _ => (2, "Stand"),
            }
        } else {
            match pv.total {
                0..=8 => (1, "Hit"),
                9 => {
                    if can_dbl && (3..=6).contains(&up) {
                        (3, "Double Down")
                    } else {
                        (1, "Hit")
                    }
                }
                10 => {
                    if can_dbl && (2..=9).contains(&up) {
                        (3, "Double Down")
                    } else {
                        (1, "Hit")
                    }
                }
                11 => {
                    if can_dbl {
                        (3, "Double Down")
                    } else {
                        (1, "Hit")
                    }
                }
                12 => {
                    if (4..=6).contains(&up) {
                        (2, "Stand")
                    } else {
                        (1, "Hit")
                    }
                }
                13..=16 => {
                    if (2..=6).contains(&up) {
                        (2, "Stand")
                    } else {
                        (1, "Hit")
                    }
                }
                _ => (2, "Stand"),
            }
        };

        let dealer_str = self
            .dealer_hand
            .first()
            .map(|c| c.code())
            .unwrap_or_else(|| String::from("?"));
        Some(HintSuggestion {
            src: PileRef::BjAction(act_idx),
            dst: None,
            description: format!(
                "Hint: {} on {} vs Dealer {}",
                act_name,
                format_hand_val(pv),
                dealer_str
            ),
        })
    }

    pub fn smart_moves(&self) -> Vec<SmartMove> {
        let mut out = Vec::new();
        if self.phase == BjPhase::PlayerTurn {
            let pv = self.player_value();
            out.push(SmartMove {
                label: format!("Hit ({})", pv.total),
                detail: String::from("Draw another card"),
                action: SmartAction::BjHit,
            });
            out.push(SmartMove {
                label: format!("Stand ({})", pv.total),
                detail: String::from("Hold hand & run Dealer AI"),
                action: SmartAction::BjStand,
            });
            if self.can_double() {
                out.push(SmartMove {
                    label: format!("Double (${})", self.active_wager * 2),
                    detail: String::from("Double wager, take 1 card & stand"),
                    action: SmartAction::BjDouble,
                });
            }
        } else {
            if self.can_deal() {
                out.push(SmartMove {
                    label: format!("Deal (${})", self.bet),
                    detail: format!("Deal a new Blackjack hand for ${}", self.bet),
                    action: SmartAction::BjDeal,
                });
            }
            out.push(SmartMove {
                label: String::from("Bet $25"),
                detail: String::from("Set wager to $25"),
                action: SmartAction::BjSetBet(25),
            });
            out.push(SmartMove {
                label: String::from("Bet $50"),
                detail: String::from("Set wager to $50"),
                action: SmartAction::BjSetBet(50),
            });
            out.push(SmartMove {
                label: String::from("Bet $100"),
                detail: String::from("Set wager to $100"),
                action: SmartAction::BjSetBet(100),
            });
            out.push(SmartMove {
                label: String::from("Bet +$25"),
                detail: String::from("Increase wager by $25"),
                action: SmartAction::BjAdjustBet(25),
            });
            out.push(SmartMove {
                label: String::from("Bet -$25"),
                detail: String::from("Decrease wager by $25"),
                action: SmartAction::BjAdjustBet(-25),
            });
            if self.bankroll < BJ_START_BANKROLL {
                out.push(SmartMove {
                    label: String::from("Rebuy $1k"),
                    detail: String::from("Reload chip bankroll to $1,000"),
                    action: SmartAction::BjRebuy,
                });
            }
        }
        out
    }
}

pub fn format_hand_val(v: HandValue) -> String {
    if v.is_blackjack {
        String::from("21 (BJ)")
    } else if v.is_bust {
        format!("{} (Bust)", v.total)
    } else if v.soft {
        format!("Soft {}", v.total)
    } else {
        format!("Hard {}", v.total)
    }
}
