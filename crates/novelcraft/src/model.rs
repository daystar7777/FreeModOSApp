//! NovelCraft — Core domain model, pure-integer writer metrics (Korean char counts,
//! 200-char 원고지 manuscript sheets, English/Eojeol word count, reading time), and UTF-8 helpers.
//! Strictly zero floats (`#![deny(clippy::float_arithmetic)]` at crate root).

use alloc::{format, string::String, vec::Vec};

pub const MAX_UNDO: usize = 24;
pub const MAX_SNAPSHOTS_PER_SCENE: usize = 8;
pub const MIN_DAILY_GOAL: usize = 500;
pub const MAX_DAILY_GOAL: usize = 50_000;
pub const GOAL_STEP: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Editor,
    Corkboard,
    StoryBible,
}

impl ViewMode {
    pub const ALL: [Self; 3] = [Self::Editor, Self::Corkboard, Self::StoryBible];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Editor => "Editor",
            Self::Corkboard => "Corkboard",
            Self::StoryBible => "Story Bible",
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Corkboard,
            2 => Self::StoryBible,
            _ => Self::Editor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTheme {
    DarkGlass,
    WarmPaper,
}

impl EditorTheme {
    pub const fn toggle(self) -> Self {
        match self {
            Self::DarkGlass => Self::WarmPaper,
            Self::WarmPaper => Self::DarkGlass,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::DarkGlass => "dark",
            Self::WarmPaper => "paper",
        }
    }

    pub fn from_key(s: &str) -> Self {
        if s.eq_ignore_ascii_case("paper") || s.eq_ignore_ascii_case("light") {
            Self::WarmPaper
        } else {
            Self::DarkGlass
        }
    }

    pub const fn button_label(self) -> &'static str {
        match self {
            Self::DarkGlass => "Paper",
            Self::WarmPaper => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneStatus {
    Outline,
    Draft,
    Revised,
    Final,
}

impl SceneStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Outline => "Outline",
            Self::Draft => "Draft",
            Self::Revised => "Revised",
            Self::Final => "Final",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::Draft => "draft",
            Self::Revised => "revised",
            Self::Final => "final",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "draft" => Self::Draft,
            "revised" => Self::Revised,
            "final" => Self::Final,
            _ => Self::Outline,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Outline => Self::Draft,
            Self::Draft => Self::Revised,
            Self::Revised => Self::Final,
            Self::Final => Self::Outline,
        }
    }

    /// RGB badge accent color `(r, g, b)` for dark-glass and corkboard rendering.
    pub const fn rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Outline => (148, 163, 184), // Cool Slate
            Self::Draft => (245, 158, 11),    // Warm Amber
            Self::Revised => (56, 189, 248),  // Clear Sky
            Self::Final => (52, 211, 153),    // Emerald
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BibleKind {
    Character,
    World,
}

impl BibleKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Character => "Character",
            Self::World => "World",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::World => "world",
        }
    }

    pub fn from_key(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("world") {
            Self::World
        } else {
            Self::Character
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::Character => Self::World,
            Self::World => Self::Character,
        }
    }

    pub const fn rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Character => (245, 158, 11), // Warm Gold
            Self::World => (167, 139, 250),    // Literary Violet
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    SceneTitle,
    SceneBody,
    Synopsis,
    AuthorNotes,
    BibleName,
    BibleRole,
    BibleTraits,
    BibleNotes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterMeta {
    pub number: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneSnapshot {
    pub tag: String,
    pub body: String,
    pub chars_with_spaces: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub id: u32,
    pub chapter: u32,
    pub title: String,
    pub status: SceneStatus,
    pub synopsis: String,
    pub notes: String,
    pub body: String,
    pub snapshots: Vec<SceneSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibleCard {
    pub id: u32,
    pub kind: BibleKind,
    pub name: String,
    pub role: String,
    pub traits: String,
    pub notes: String,
}

/// Exact pure-integer writer metrics for a scene or full manuscript.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextMetrics {
    /// Total Unicode characters including spaces (excluding `\r` and `\n`).
    pub chars_with_spaces: usize,
    /// Total Unicode characters excluding all whitespace (`!c.is_whitespace()`).
    pub chars_no_spaces: usize,
    /// Whitespace-separated words / Korean eojeol count.
    pub words: usize,
    /// 200-char Korean manuscript paper (원고지) sheets in tenths (`10 = 1.0매`, `25 = 2.5매`).
    pub wongoji_tenths: usize,
    /// Rounded-up whole 200-char 원고지 pages (`ceil(chars_with_spaces / 200)`).
    pub wongoji_sheets: usize,
    /// Estimated reading time in minutes (integer, `>= 1` for non-empty text).
    pub reading_minutes: usize,
}

impl TextMetrics {
    pub fn from_text(text: &str) -> Self {
        let mut chars_with_spaces = 0usize;
        let mut chars_no_spaces = 0usize;
        for ch in text.chars() {
            if ch == '\r' || ch == '\n' {
                continue;
            }
            chars_with_spaces += 1;
            if !ch.is_whitespace() {
                chars_no_spaces += 1;
            }
        }
        let words = text.split_whitespace().count();
        Self::from_counts(chars_with_spaces, chars_no_spaces, words)
    }

    pub fn from_counts(chars_with_spaces: usize, chars_no_spaces: usize, words: usize) -> Self {
        // 200자 원고지: 1 sheet = 200 chars (including spaces).
        // Tenths rounded to nearest 0.1매: (chars * 10 + 100) / 200.
        let wongoji_tenths = if chars_with_spaces == 0 {
            0
        } else {
            (chars_with_spaces.saturating_mul(10).saturating_add(100)) / 200
        };
        let wongoji_sheets = if chars_with_spaces == 0 {
            0
        } else {
            (chars_with_spaces.saturating_add(199)) / 200
        };
        // Reading speed: ~500 non-space Korean chars/min or ~220 English words/min.
        let reading_minutes = if chars_no_spaces == 0 && words == 0 {
            0
        } else {
            let by_chars = chars_no_spaces.saturating_add(499) / 500;
            let by_words = words.saturating_add(219) / 220;
            by_chars.max(by_words).max(1)
        };
        Self {
            chars_with_spaces,
            chars_no_spaces,
            words,
            wongoji_tenths,
            wongoji_sheets,
            reading_minutes,
        }
    }

    /// Format 200자 원고지 as `"10.5매"` (pure integer, zero float!).
    pub fn format_wongoji(&self) -> String {
        format!("{}.{}매", self.wongoji_tenths / 10, self.wongoji_tenths % 10)
    }

    /// Format 200자 원고지 in ASCII for Base-14 PDF (`"10.5 sheets"`).
    pub fn format_wongoji_ascii(&self) -> String {
        format!(
            "{}.{} sheets ({} full)",
            self.wongoji_tenths / 10,
            self.wongoji_tenths % 10,
            self.wongoji_sheets
        )
    }
}

/// Aggregate manuscript & daily writing goal metrics (pure integer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NovelMetrics {
    pub total: TextMetrics,
    pub active: TextMetrics,
    pub scene_count: usize,
    pub chapter_count: usize,
    pub final_count: usize,
    pub daily_goal: usize,
    /// Clamped 0..=100 percentage for progress bar fill.
    pub goal_bar_pct: usize,
    /// Unclamped percentage (can exceed 100% when writer surpasses goal!).
    pub goal_pct: usize,
}

/// Format an integer with comma thousands separators (`2148` -> `"2,148"`).
pub fn format_commas(n: usize) -> String {
    let raw = format!("{n}");
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

/// Extract searchable alias tokens from a Story Bible card name (e.g. `"한민재 (Minjae Han)"`
/// -> `["한민재", "Minjae"]`) to detect scene mentions across the manuscript.
pub fn card_mention_tokens(name: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    for part in name.split(|c: char| matches!(c, '(' | ')' | '/' | ',' | '·' | '-' | ' ')) {
        let trimmed = part.trim();
        let char_len = trimmed.chars().count();
        if char_len >= 2 {
            // Strip common Korean particles/suffixes if long, or keep exact token
            if !tokens.iter().any(|t| t == trimmed) {
                tokens.push(String::from(trimmed));
            }
            // For Korean 3-char full names like "한민재", also match given name "민재"
            if char_len == 3 && trimmed.chars().all(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)) {
                let given: String = trimmed.chars().skip(1).collect();
                if !tokens.iter().any(|t| t == &given) {
                    tokens.push(given);
                }
            }
        }
    }
    tokens
}

/// Return indices of scenes mentioning any alias token of `card`.
pub fn scenes_mentioning_card(scenes: &[Scene], card: &BibleCard) -> Vec<usize> {
    let tokens = card_mention_tokens(&card.name);
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (idx, sc) in scenes.iter().enumerate() {
        let hit = tokens.iter().any(|tok| {
            sc.body.contains(tok.as_str())
                || sc.synopsis.contains(tok.as_str())
                || sc.title.contains(tok.as_str())
        });
        if hit {
            out.push(idx);
        }
    }
    out
}

/// Undo/Redo state snapshot (lightweight clone of mutable project content).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocSnapshot {
    pub title: String,
    pub author: String,
    pub genre: String,
    pub chapters: Vec<ChapterMeta>,
    pub scenes: Vec<Scene>,
    pub cards: Vec<BibleCard>,
    pub active_scene_id: u32,
    pub active_card_id: u32,
    pub daily_goal: usize,
}
