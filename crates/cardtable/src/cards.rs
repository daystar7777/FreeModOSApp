//! Core pure-integer playing card types, deterministic PRNG, game enums,
//! selection/hint structures, and career statistics for CardTable 4-in-1.

use alloc::{format, string::String, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Suit {
    Spades = 0,
    Hearts = 1,
    Clubs = 2,
    Diamonds = 3,
}

impl Suit {
    pub const ALL: [Suit; 4] = [Suit::Spades, Suit::Hearts, Suit::Clubs, Suit::Diamonds];

    #[inline]
    pub const fn from_index(i: usize) -> Self {
        match i & 3 {
            0 => Suit::Spades,
            1 => Suit::Hearts,
            2 => Suit::Clubs,
            _ => Suit::Diamonds,
        }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn is_red(self) -> bool {
        matches!(self, Suit::Hearts | Suit::Diamonds)
    }

    #[cfg(test)]
    #[inline]
    pub const fn is_black(self) -> bool {
        !self.is_red()
    }

    #[inline]
    pub const fn opposite_color(self, other: Suit) -> bool {
        self.is_red() != other.is_red()
    }

    #[inline]
    pub const fn letter(self) -> char {
        match self {
            Suit::Spades => 'S',
            Suit::Hearts => 'H',
            Suit::Clubs => 'C',
            Suit::Diamonds => 'D',
        }
    }

    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Suit::Spades => "Spades",
            Suit::Hearts => "Hearts",
            Suit::Clubs => "Clubs",
            Suit::Diamonds => "Diamonds",
        }
    }

    pub fn from_letter(ch: char) -> Option<Self> {
        match ch.to_ascii_uppercase() {
            'S' => Some(Suit::Spades),
            'H' => Some(Suit::Hearts),
            'C' => Some(Suit::Clubs),
            'D' => Some(Suit::Diamonds),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Card {
    pub suit: Suit,
    /// 1 = Ace, 2..=10, 11 = Jack, 12 = Queen, 13 = King
    pub rank: u8,
    pub face_up: bool,
}

impl Card {
    #[inline]
    pub const fn new(suit: Suit, rank: u8, face_up: bool) -> Self {
        Self { suit, rank, face_up }
    }

    #[inline]
    pub const fn rank_str(rank: u8) -> &'static str {
        match rank {
            1 => "A",
            2 => "2",
            3 => "3",
            4 => "4",
            5 => "5",
            6 => "6",
            7 => "7",
            8 => "8",
            9 => "9",
            10 => "10",
            11 => "J",
            12 => "Q",
            13 => "K",
            _ => "?",
        }
    }

    #[inline]
    pub const fn rank_label(self) -> &'static str {
        Self::rank_str(self.rank)
    }

    pub fn code(self) -> String {
        format!("{}{}", self.rank_label(), self.suit.letter())
    }

    pub fn serialize_token(self) -> String {
        let vis = if self.face_up { 'U' } else { 'D' };
        format!("{}{}{}", self.rank_label(), self.suit.letter(), vis)
    }

    pub fn parse_token(tok: &str) -> Option<Self> {
        let t = tok.trim();
        if t.len() < 3 {
            return None;
        }
        let bytes = t.as_bytes();
        let vis_ch = bytes[bytes.len() - 1] as char;
        let face_up = match vis_ch.to_ascii_uppercase() {
            'U' => true,
            'D' => false,
            _ => return None,
        };
        let suit_ch = bytes[bytes.len() - 2] as char;
        let suit = Suit::from_letter(suit_ch)?;
        let rank_str = &t[..t.len() - 2];
        let rank = parse_rank(rank_str)?;
        Some(Card::new(suit, rank, face_up))
    }

    /// Standard Blackjack face value (Ace = 11 here; soft reduction done in evaluator).
    #[inline]
    pub const fn blackjack_base_value(self) -> u8 {
        match self.rank {
            1 => 11,
            2..=10 => self.rank,
            11..=13 => 10,
            _ => 0,
        }
    }
}

pub fn parse_rank(s: &str) -> Option<u8> {
    match s.trim().to_ascii_uppercase().as_str() {
        "A" | "1" => Some(1),
        "2" => Some(2),
        "3" => Some(3),
        "4" => Some(4),
        "5" => Some(5),
        "6" => Some(6),
        "7" => Some(7),
        "8" => Some(8),
        "9" => Some(9),
        "10" | "T" => Some(10),
        "J" => Some(11),
        "Q" => Some(12),
        "K" => Some(13),
        _ => None,
    }
}

/// Pure-integer deterministic SplitMix64 PRNG (zero floats, `no_std` safe).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rng {
    state: u64,
}

impl Rng {
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() % (bound as u64)) as usize
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        if slice.len() <= 1 {
            return;
        }
        let mut i = slice.len() - 1;
        while i > 0 {
            let j = self.next_usize(i + 1);
            slice.swap(i, j);
            i -= 1;
        }
    }
}

/// Create a standard 52-card deck (face-down).
pub fn standard_deck(face_up: bool) -> Vec<Card> {
    let mut deck = Vec::with_capacity(52);
    for suit in Suit::ALL {
        for rank in 1..=13 {
            deck.push(Card::new(suit, rank, face_up));
        }
    }
    deck
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GameKind {
    Klondike = 0,
    FreeCell = 1,
    Spider = 2,
    Blackjack = 3,
}

impl GameKind {
    pub const ALL: [GameKind; 4] = [
        GameKind::Klondike,
        GameKind::FreeCell,
        GameKind::Spider,
        GameKind::Blackjack,
    ];

    #[inline]
    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => GameKind::Klondike,
            1 => GameKind::FreeCell,
            2 => GameKind::Spider,
            _ => GameKind::Blackjack,
        }
    }

    #[cfg(test)]
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn tab_label(self) -> &'static str {
        match self {
            GameKind::Klondike => "Klondike",
            GameKind::FreeCell => "FreeCell",
            GameKind::Spider => "Spider",
            GameKind::Blackjack => "Blackjack",
        }
    }

    #[inline]
    pub const fn title(self) -> &'static str {
        match self {
            GameKind::Klondike => "Klondike Solitaire",
            GameKind::FreeCell => "FreeCell Solitaire",
            GameKind::Spider => "Spider Solitaire",
            GameKind::Blackjack => "Blackjack AI",
        }
    }

    #[inline]
    pub const fn key(self) -> &'static str {
        match self {
            GameKind::Klondike => "klondike",
            GameKind::FreeCell => "freecell",
            GameKind::Spider => "spider",
            GameKind::Blackjack => "blackjack",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "klondike" => Some(GameKind::Klondike),
            "freecell" => Some(GameKind::FreeCell),
            "spider" => Some(GameKind::Spider),
            "blackjack" => Some(GameKind::Blackjack),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    CommandInput,
}

/// Identifies a card pile / position across all 4 games for selection & hint glows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PileRef {
    Stock,
    Waste,
    Foundation(usize),
    FreeCell(usize),
    Column(usize),
    /// Specific card inside a column (`col`, `card_idx`).
    ColumnCard(usize, usize),
    /// Blackjack action highlight (0 = Deal, 1 = Hit, 2 = Stand, 3 = Double).
    BjAction(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintSuggestion {
    pub src: PileRef,
    pub dst: Option<PileRef>,
    pub description: String,
}

/// Actionable smart move shown in the right sidebar & exposed to Semantic UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartMove {
    pub label: String,
    pub detail: String,
    pub action: SmartAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartAction {
    // Klondike
    KlDraw,
    KlWasteToFnd(usize),
    KlWasteToCol(usize),
    KlColToFnd(usize, usize),
    KlColToCol(usize, usize, usize), // src_col, start_idx, dst_col
    KlAutoComplete,
    // FreeCell
    FcFreeToFnd(usize, usize),
    FcColToFnd(usize, usize),
    FcFreeToCol(usize, usize),
    FcColToCol(usize, usize, usize), // src_col, start_idx, dst_col
    FcColToFree(usize, usize),
    FcAutoComplete,
    // Spider
    SpColToCol(usize, usize, usize), // src_col, start_idx, dst_col
    SpDealRow,
    // Blackjack
    BjDeal,
    BjHit,
    BjStand,
    BjDouble,
    BjSetBet(i32),
    BjAdjustBet(i32),
    BjRebuy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveLogEntry {
    pub seq: u32,
    pub game: GameKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameRecord {
    pub wins: u32,
    pub losses: u32,
    pub best_score: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerStats {
    pub klondike: GameRecord,
    pub freecell: GameRecord,
    pub spider: GameRecord,
    pub blackjack: GameRecord,
    pub bj_bankroll: i32,
    pub bj_best_bankroll: i32,
    pub bj_blackjacks: u32,
    pub bj_pushes: u32,
}

impl Default for CareerStats {
    fn default() -> Self {
        Self {
            klondike: GameRecord::default(),
            freecell: GameRecord::default(),
            spider: GameRecord::default(),
            blackjack: GameRecord::default(),
            bj_bankroll: 1000,
            bj_best_bankroll: 1000,
            bj_blackjacks: 0,
            bj_pushes: 0,
        }
    }
}

impl CareerStats {
    pub fn record(&self, game: GameKind) -> GameRecord {
        match game {
            GameKind::Klondike => self.klondike,
            GameKind::FreeCell => self.freecell,
            GameKind::Spider => self.spider,
            GameKind::Blackjack => self.blackjack,
        }
    }

    pub fn record_mut(&mut self, game: GameKind) -> &mut GameRecord {
        match game {
            GameKind::Klondike => &mut self.klondike,
            GameKind::FreeCell => &mut self.freecell,
            GameKind::Spider => &mut self.spider,
            GameKind::Blackjack => &mut self.blackjack,
        }
    }
}
