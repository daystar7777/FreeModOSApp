//! RogueCrypt — Core pure-integer data structures, RPG definitions, and deterministic PRNG.

use alloc::{string::String, vec::Vec};

pub const MAP_W: usize = 32;
pub const MAP_H: usize = 22;
pub const MAP_LEN: usize = MAP_W * MAP_H;
pub const MAX_DEPTH: u8 = 5;
pub const SHOWCASE_SEED: u32 = 42719;
pub const INV_CAP: usize = 4;
pub const MAX_LOG: usize = 40;
pub const MAX_HALL: usize = 5;

pub const SAVE_PATH: &str = "/home/.appdata/roguecrypt/save.rogue.json";
pub const HALL_PATH: &str = "/home/.appdata/roguecrypt/runs.json";

/// Pure-integer deterministic xorshift32 PRNG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Xorshift32 {
    state: u32,
}

impl Xorshift32 {
    pub fn new(seed: u32) -> Self {
        let mut s = seed ^ 0x9E37_79B9;
        if s == 0 {
            s = 0xA5A5_1235;
        }
        let mut rng = Self { state: s };
        // Warm up 4 steps so adjacent seeds diverge cleanly
        for _ in 0..4 {
            rng.next_u32();
        }
        rng
    }

    pub fn from_raw(state: u32) -> Self {
        Self {
            state: if state == 0 { 1 } else { state },
        }
    }

    pub fn raw_state(&self) -> u32 {
        self.state
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = if x == 0 { 1 } else { x };
        self.state
    }

    /// Inclusive range `[lo, hi]`.
    pub fn range_i32(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            return lo;
        }
        let span = (hi as i64 - lo as i64 + 1) as u64;
        lo + (self.next_u32() as u64 % span) as i32
    }

    /// Inclusive range `[lo, hi]` for `usize`.
    pub fn range_usize(&mut self, lo: usize, hi: usize) -> usize {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo + 1) as u32;
        lo + (self.next_u32() % span) as usize
    }

    /// Returns `true` with `pct` percent probability (`0..=100`).
    pub fn chance(&mut self, pct: u32) -> bool {
        if pct == 0 {
            return false;
        }
        if pct >= 100 {
            return true;
        }
        (self.next_u32() % 100) < pct
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Void = 0,
    Wall = 1,
    Floor = 2,
    Corridor = 3,
    DoorClosed = 4,
    DoorOpen = 5,
    Pillar = 6,
    TrapArmed = 7,
    TrapSprung = 8,
    Fountain = 9,
    FountainDry = 10,
    StairsDown = 11,
}

impl Tile {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Wall,
            2 => Self::Floor,
            3 => Self::Corridor,
            4 => Self::DoorClosed,
            5 => Self::DoorOpen,
            6 => Self::Pillar,
            7 => Self::TrapArmed,
            8 => Self::TrapSprung,
            9 => Self::Fountain,
            10 => Self::FountainDry,
            11 => Self::StairsDown,
            _ => Self::Void,
        }
    }

    pub fn is_walkable(self) -> bool {
        matches!(
            self,
            Self::Floor
                | Self::Corridor
                | Self::DoorOpen
                | Self::TrapArmed
                | Self::TrapSprung
                | Self::Fountain
                | Self::FountainDry
                | Self::StairsDown
        )
    }

    /// Passable during pathfinding/connectivity checks (closed doors can be opened by walking into them).
    pub fn is_passable_with_doors(self) -> bool {
        self.is_walkable() || self == Self::DoorClosed
    }

    pub fn is_opaque(self) -> bool {
        matches!(self, Self::Void | Self::Wall | Self::DoorClosed | Self::Pillar)
    }

    pub fn ascii_char(self) -> char {
        match self {
            Self::Void => ' ',
            Self::Wall => '#',
            Self::Floor => '.',
            Self::Corridor => ',',
            Self::DoorClosed => '+',
            Self::DoorOpen => '/',
            Self::Pillar => 'O',
            Self::TrapArmed => '^',
            Self::TrapSprung => 'x',
            Self::Fountain => '~',
            Self::FountainDry => '_',
            Self::StairsDown => '>',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnemyKind {
    Goblin = 0,
    Slime = 1,
    Skeleton = 2,
    Wraith = 3,
    CryptLord = 4,
}

impl EnemyKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Slime,
            2 => Self::Skeleton,
            3 => Self::Wraith,
            4 => Self::CryptLord,
            _ => Self::Goblin,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Goblin => "Goblin",
            Self::Slime => "Crypt Slime",
            Self::Skeleton => "Skeleton",
            Self::Wraith => "Wraith",
            Self::CryptLord => "Crypt Lord",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Goblin => "Goblin",
            Self::Slime => "Slime",
            Self::Skeleton => "Skeleton",
            Self::Wraith => "Wraith",
            Self::CryptLord => "CryptLord",
        }
    }

    pub fn glyph(self) -> char {
        match self {
            Self::Goblin => 'g',
            Self::Slime => 'j',
            Self::Skeleton => 's',
            Self::Wraith => 'w',
            Self::CryptLord => 'B',
        }
    }

    pub fn base_stats(self, depth: u8) -> (i32, i32, i32, i32) {
        let d = (depth as i32).saturating_sub(1);
        match self {
            // (hp, atk, def, xp)
            Self::Goblin => (12 + d * 3, 5 + d, 1, 10 + d * 3),
            Self::Slime => (16 + d * 4, 4 + d, 2, 12 + d * 3),
            Self::Skeleton => (18 + d * 4, 6 + d, 2 + d / 2, 15 + d * 4),
            Self::Wraith => (22 + d * 4, 8 + d, 2 + d / 2, 22 + d * 5),
            Self::CryptLord => (92, 13, 4, 150),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enemy {
    pub id: u32,
    pub kind: EnemyKind,
    pub x: i32,
    pub y: i32,
    pub hp: i32,
    pub max_hp: i32,
    pub atk: i32,
    pub def: i32,
    pub xp_value: i32,
    pub alerted: bool,
    pub last_seen_x: i32,
    pub last_seen_y: i32,
    pub boss_charge: u8,
}

impl Enemy {
    pub fn new(id: u32, kind: EnemyKind, x: i32, y: i32, depth: u8) -> Self {
        let (hp, atk, def, xp_value) = kind.base_stats(depth);
        Self {
            id,
            kind,
            x,
            y,
            hp,
            max_hp: hp,
            atk,
            def,
            xp_value,
            alerted: false,
            last_seen_x: x,
            last_seen_y: y,
            boss_charge: 0,
        }
    }

    pub fn alive(&self) -> bool {
        self.hp > 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    HealthPotion = 0,
    ManaScroll = 1,
    Gold = 2,
    Weapon = 3,
    Armor = 4,
}

impl ItemKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ManaScroll,
            2 => Self::Gold,
            3 => Self::Weapon,
            4 => Self::Armor,
            _ => Self::HealthPotion,
        }
    }

    pub fn glyph(self) -> char {
        match self {
            Self::HealthPotion => '!',
            Self::ManaScroll => '?',
            Self::Gold => '*',
            Self::Weapon => '/',
            Self::Armor => '[',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: ItemKind,
    pub name: String,
    pub power: i32,
}

impl Item {
    pub fn health_potion() -> Self {
        Self {
            kind: ItemKind::HealthPotion,
            name: String::from("Health Potion"),
            power: 20,
        }
    }

    pub fn mana_scroll() -> Self {
        Self {
            kind: ItemKind::ManaScroll,
            name: String::from("Mana Scroll"),
            power: 12,
        }
    }

    pub fn gold(amount: i32) -> Self {
        Self {
            kind: ItemKind::Gold,
            name: String::from("Gold Coins"),
            power: amount,
        }
    }

    pub fn weapon(name: &str, atk_bonus: i32) -> Self {
        Self {
            kind: ItemKind::Weapon,
            name: String::from(name),
            power: atk_bonus,
        }
    }

    pub fn armor(name: &str, def_bonus: i32) -> Self {
        Self {
            kind: ItemKind::Armor,
            name: String::from(name),
            power: def_bonus,
        }
    }

    pub fn short_label(&self) -> String {
        match self.kind {
            ItemKind::HealthPotion => String::from("HP Pot"),
            ItemKind::ManaScroll => String::from("MP Scr"),
            ItemKind::Gold => alloc::format!("{}g", self.power),
            ItemKind::Weapon => alloc::format!("{} +{}", trim_word(&self.name, 6), self.power),
            ItemKind::Armor => alloc::format!("{} +{}", trim_word(&self.name, 6), self.power),
        }
    }
}

fn trim_word(s: &str, max_chars: usize) -> &str {
    let mut end = s.len();
    for (i, (idx, _)) in s.char_indices().enumerate() {
        if i == max_chars {
            end = idx;
            break;
        }
    }
    &s[..end]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroundItem {
    pub x: i32,
    pub y: i32,
    pub item: Item,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chest {
    pub x: i32,
    pub y: i32,
    pub opened: bool,
    pub gold: i32,
    pub loot: Item,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hero {
    pub x: i32,
    pub y: i32,
    pub facing_dx: i32,
    pub facing_dy: i32,
    pub hp: i32,
    pub max_hp: i32,
    pub mp: i32,
    pub max_mp: i32,
    pub xp: i32,
    pub xp_next: i32,
    pub level: i32,
    pub base_atk: i32,
    pub base_def: i32,
    pub gold: i32,
    pub shield_turns: i32,
    pub weapon: Item,
    pub armor: Item,
    pub potions: i32,
    pub scrolls: i32,
    pub bag: Vec<Item>,
}

impl Hero {
    pub fn new(x: i32, y: i32) -> Self {
        Self {
            x,
            y,
            facing_dx: 1,
            facing_dy: 0,
            hp: 36,
            max_hp: 36,
            mp: 16,
            max_mp: 16,
            xp: 0,
            xp_next: 25,
            level: 1,
            base_atk: 5,
            base_def: 2,
            gold: 0,
            shield_turns: 0,
            weapon: Item::weapon("Iron Blade", 2),
            armor: Item::armor("Chain Vest", 1),
            potions: 2,
            scrolls: 1,
            bag: Vec::new(),
        }
    }

    pub fn total_atk(&self) -> i32 {
        self.base_atk + self.weapon.power
    }

    pub fn total_def(&self) -> i32 {
        self.base_def + self.armor.power + if self.shield_turns > 0 { 4 } else { 0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Info = 0,
    Combat = 1,
    Damage = 2,
    Loot = 3,
    Magic = 4,
    LevelUp = 5,
    Boss = 6,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub turn: u32,
    pub kind: LogKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Active = 0,
    Victory = 1,
    Defeat = 2,
}

impl RunOutcome {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Victory,
            2 => Self::Defeat,
            _ => Self::Active,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Victory => "Victory",
            Self::Defeat => "Slain",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HallEntry {
    pub seed: u32,
    pub depth: u8,
    pub level: i32,
    pub turns: u32,
    pub gold: i32,
    pub score: i32,
    pub victory: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    Nearby = 0,
    Hall = 1,
    Legend = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    SeedInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxKind {
    Fire,
    Slash,
    Shield,
    Blink,
    Heal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileFx {
    pub x: i32,
    pub y: i32,
    pub kind: FxKind,
}

#[inline]
pub fn in_bounds(x: i32, y: i32) -> bool {
    x >= 0 && y >= 0 && (x as usize) < MAP_W && (y as usize) < MAP_H
}

#[inline]
pub fn map_idx(x: i32, y: i32) -> usize {
    (y as usize) * MAP_W + (x as usize)
}

#[inline]
pub fn chebyshev(x0: i32, y0: i32, x1: i32, y1: i32) -> i32 {
    (x0 - x1).abs().max((y0 - y1).abs())
}

#[inline]
pub fn manhattan(x0: i32, y0: i32, x1: i32, y1: i32) -> i32 {
    (x0 - x1).abs() + (y0 - y1).abs()
}
