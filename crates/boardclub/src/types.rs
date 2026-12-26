//! Shared core types for BoardClub 4-in-1 (pure integer, `no_std + alloc`).

use alloc::string::String;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameKind {
    Go,
    Othello,
    Checkers,
    Connect4,
}

impl GameKind {
    pub const ALL: [GameKind; 4] = [
        GameKind::Go,
        GameKind::Othello,
        GameKind::Checkers,
        GameKind::Connect4,
    ];

    pub const fn index(self) -> usize {
        match self {
            GameKind::Go => 0,
            GameKind::Othello => 1,
            GameKind::Checkers => 2,
            GameKind::Connect4 => 3,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => GameKind::Go,
            1 => GameKind::Othello,
            2 => GameKind::Checkers,
            _ => GameKind::Connect4,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            GameKind::Go => "go",
            GameKind::Othello => "othello",
            GameKind::Checkers => "checkers",
            GameKind::Connect4 => "connect4",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "go" | "baduk" | "weiqi" | "1" => Some(GameKind::Go),
            "othello" | "reversi" | "2" => Some(GameKind::Othello),
            "checkers" | "draughts" | "3" => Some(GameKind::Checkers),
            "connect4" | "connect-4" | "c4" | "4" => Some(GameKind::Connect4),
            _ => None,
        }
    }

    pub const fn tab_label(self) -> &'static str {
        match self {
            GameKind::Go => "Go 9x9",
            GameKind::Othello => "Othello 8x8",
            GameKind::Checkers => "Checkers 8x8",
            GameKind::Connect4 => "Connect 4",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            GameKind::Go => "Go / Baduk (9x9)",
            GameKind::Othello => "Othello / Reversi (8x8)",
            GameKind::Checkers => "Checkers / Draughts (8x8)",
            GameKind::Connect4 => "Connect 4 (7x6)",
        }
    }

    pub const fn short_code(self) -> &'static str {
        match self {
            GameKind::Go => "Go",
            GameKind::Othello => "Oth",
            GameKind::Checkers => "Chk",
            GameKind::Connect4 => "C4",
        }
    }

    pub const fn p1_name(self) -> &'static str {
        match self {
            GameKind::Go | GameKind::Othello => "Black",
            GameKind::Checkers | GameKind::Connect4 => "Red",
        }
    }

    pub const fn p2_name(self) -> &'static str {
        match self {
            GameKind::Go | GameKind::Othello => "White",
            GameKind::Checkers => "Slate",
            GameKind::Connect4 => "Gold",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Player {
    P1,
    P2,
}

impl Player {
    #[inline]
    pub const fn opponent(self) -> Self {
        match self {
            Player::P1 => Player::P2,
            Player::P2 => Player::P1,
        }
    }

    #[inline]
    pub const fn cell_val(self) -> u8 {
        match self {
            Player::P1 => 1,
            Player::P2 => 2,
        }
    }

    pub const fn short_tag(self, game: GameKind) -> &'static str {
        match (game, self) {
            (GameKind::Go | GameKind::Othello, Player::P1) => "B",
            (GameKind::Go | GameKind::Othello, Player::P2) => "W",
            (GameKind::Checkers, Player::P1) => "R",
            (GameKind::Checkers, Player::P2) => "S",
            (GameKind::Connect4, Player::P1) => "R",
            (GameKind::Connect4, Player::P2) => "Y",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
    TwoPlayer,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [
        Difficulty::Easy,
        Difficulty::Normal,
        Difficulty::Hard,
        Difficulty::TwoPlayer,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Normal => "Normal",
            Difficulty::Hard => "Hard",
            Difficulty::TwoPlayer => "2P",
        }
    }

    pub const fn long_label(self) -> &'static str {
        match self {
            Difficulty::Easy => "AI Easy",
            Difficulty::Normal => "AI Normal",
            Difficulty::Hard => "AI Hard",
            Difficulty::TwoPlayer => "2P Local",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
            Difficulty::TwoPlayer => "2p",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "easy" | "1" => Some(Difficulty::Easy),
            "normal" | "med" | "medium" | "2" => Some(Difficulty::Normal),
            "hard" | "3" => Some(Difficulty::Hard),
            "2p" | "local" | "human" | "twoplayer" | "4" => Some(Difficulty::TwoPlayer),
            _ => None,
        }
    }

    pub const fn is_ai(self) -> bool {
        !matches!(self, Difficulty::TwoPlayer)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameStatus {
    InProgress,
    Finished {
        winner: Option<Player>,
        reason: String,
    },
}

impl GameStatus {
    pub fn is_finished(&self) -> bool {
        matches!(self, GameStatus::Finished { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveEntry {
    pub ply: u16,
    pub player: Player,
    pub notation: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateMove {
    /// Short button label (e.g. `"D5"`, `"Pass"`, `"B3-C4"`, `"Col 4"`).
    pub label: String,
    /// Executable command string (e.g. `"play D5"`, `"pass"`, `"move B3 C4"`, `"drop 4"`).
    pub command: String,
    /// Optional primary board cell `(col, row)` for visual highlighting.
    pub cell: Option<(u8, u8)>,
    /// Heuristic score (pure integer).
    pub score: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameRecord {
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClubStats {
    pub records: [GameRecord; 4],
}

impl ClubStats {
    pub fn get(&self, game: GameKind) -> GameRecord {
        self.records[game.index()]
    }

    pub fn get_mut(&mut self, game: GameKind) -> &mut GameRecord {
        &mut self.records[game.index()]
    }

    pub fn record_outcome(&mut self, game: GameKind, winner: Option<Player>) {
        let rec = self.get_mut(game);
        match winner {
            Some(Player::P1) => rec.wins = rec.wins.saturating_add(1),
            Some(Player::P2) => rec.losses = rec.losses.saturating_add(1),
            None => rec.draws = rec.draws.saturating_add(1),
        }
    }

    pub fn reset_all(&mut self) {
        self.records = [GameRecord::default(); 4];
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    CommandInput,
}

/// Deterministic fast pure-integer mixing helper for Easy AI tie-breaking.
#[inline]
pub const fn mix_hash(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
