//! KanbanFlow — Pure integer data model, sprint metrics, burndown curve,
//! and 10-card "FreeModOS v0.8 Launch Sprint" showcase dataset.

use alloc::{format, string::String, vec, vec::Vec};

pub const COLUMN_COUNT: usize = 4;
pub const SUBTASK_COUNT: usize = 3;
pub const WIP_LIMIT_DEFAULT: usize = 3;
pub const STORY_POINTS: [u8; 5] = [1, 2, 3, 5, 8];
pub const BURNDOWN_DAYS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(usize)]
pub enum Column {
    Backlog = 0,
    InProgress = 1,
    Review = 2,
    Done = 3,
}

impl Column {
    pub const ALL: [Self; COLUMN_COUNT] = [
        Self::Backlog,
        Self::InProgress,
        Self::Review,
        Self::Done,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Backlog,
            1 => Self::InProgress,
            2 => Self::Review,
            _ => Self::Done,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "backlog" => Some(Self::Backlog),
            "in progress" | "in_progress" | "inprogress" => Some(Self::InProgress),
            "review" => Some(Self::Review),
            "done" => Some(Self::Done),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Backlog => "Backlog",
            Self::InProgress => "In Progress",
            Self::Review => "Review",
            Self::Done => "Done",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Backlog => "Backlog",
            Self::InProgress => "In Prog",
            Self::Review => "Review",
            Self::Done => "Done",
        }
    }

    pub const fn prev(self) -> Option<Self> {
        match self {
            Self::Backlog => None,
            Self::InProgress => Some(Self::Backlog),
            Self::Review => Some(Self::InProgress),
            Self::Done => Some(Self::Review),
        }
    }

    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Backlog => Some(Self::InProgress),
            Self::InProgress => Some(Self::Review),
            Self::Review => Some(Self::Done),
            Self::Done => None,
        }
    }

    pub const fn accent_rgb(self) -> u32 {
        match self {
            Self::Backlog => 0x94A3B8,    // slate
            Self::InProgress => 0x38BDF8, // sky
            Self::Review => 0xA78BFA,     // violet
            Self::Done => 0x34D399,       // emerald
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(usize)]
pub enum Priority {
    P0 = 0,
    P1 = 1,
    P2 = 2,
    P3 = 3,
}

impl Priority {
    pub const ALL: [Self; 4] = [Self::P0, Self::P1, Self::P2, Self::P3];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::P0,
            1 => Self::P1,
            2 => Self::P2,
            _ => Self::P3,
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        let up = s.trim().to_ascii_uppercase();
        if up.starts_with("P0") || up == "URGENT" {
            Some(Self::P0)
        } else if up.starts_with("P1") || up == "HIGH" {
            Some(Self::P1)
        } else if up.starts_with("P2") || up == "MEDIUM" || up == "MED" {
            Some(Self::P2)
        } else if up.starts_with("P3") || up == "LOW" {
            Some(Self::P3)
        } else {
            None
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::P0 => "P0",
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::P0 => "P0 Urgent",
            Self::P1 => "P1 High",
            Self::P2 => "P2 Medium",
            Self::P3 => "P3 Low",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::P0 => "P0 Urg",
            Self::P1 => "P1 High",
            Self::P2 => "P2 Med",
            Self::P3 => "P3 Low",
        }
    }

    pub const fn color_rgb(self) -> u32 {
        match self {
            Self::P0 => 0xF43F5E, // rose-500
            Self::P1 => 0xF59E0B, // amber-500
            Self::P2 => 0x6366F1, // indigo-500
            Self::P3 => 0x64748B, // slate-500
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Tag {
    Feature = 0,
    Bug = 1,
    Ai = 2,
    Security = 3,
    Design = 4,
}

impl Tag {
    pub const ALL: [Self; 5] = [
        Self::Feature,
        Self::Bug,
        Self::Ai,
        Self::Security,
        Self::Design,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Feature,
            1 => Self::Bug,
            2 => Self::Ai,
            3 => Self::Security,
            _ => Self::Design,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "feature" => Some(Self::Feature),
            "bug" => Some(Self::Bug),
            "ai" => Some(Self::Ai),
            "security" => Some(Self::Security),
            "design" => Some(Self::Design),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Feature => "Feature",
            Self::Bug => "Bug",
            Self::Ai => "AI",
            Self::Security => "Security",
            Self::Design => "Design",
        }
    }

    pub const fn color_rgb(self) -> u32 {
        match self {
            Self::Feature => 0x818CF8,  // indigo-400
            Self::Bug => 0xFB7185,      // rose-400
            Self::Ai => 0x22D3EE,       // cyan-400
            Self::Security => 0x34D399, // emerald-400
            Self::Design => 0xE879F9,   // fuchsia-400
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriorityFilter {
    All,
    P0,
    P1,
}

impl PriorityFilter {
    pub const ALL_MODES: [Self; 3] = [Self::All, Self::P0, Self::P1];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::P0 => "P0",
            Self::P1 => "P1",
        }
    }

    pub const fn matches(self, p: Priority) -> bool {
        match self {
            Self::All => true,
            Self::P0 => matches!(p, Priority::P0),
            Self::P1 => matches!(p, Priority::P1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagFilter {
    All,
    Only(Tag),
}

impl TagFilter {
    pub const ALL_MODES: [Self; 6] = [
        Self::All,
        Self::Only(Tag::Feature),
        Self::Only(Tag::Bug),
        Self::Only(Tag::Ai),
        Self::Only(Tag::Security),
        Self::Only(Tag::Design),
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Only(t) => t.name(),
        }
    }

    pub const fn matches(self, t: Tag) -> bool {
        match self {
            Self::All => true,
            Self::Only(want) => want.index() == t.index(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    Title,
    Assignee,
    DueDate,
    Description,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subtask {
    pub title: String,
    pub done: bool,
}

impl Subtask {
    pub fn new(title: &str, done: bool) -> Self {
        Self {
            title: String::from(title),
            done,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: u32,
    pub key: String,
    pub column: Column,
    pub title: String,
    pub assignee: String,
    pub due_date: String,
    pub description: String,
    pub priority: Priority,
    pub tag: Tag,
    pub points: u8,
    pub subtasks: [Subtask; SUBTASK_COUNT],
}

impl Card {
    pub fn subtasks_done(&self) -> usize {
        self.subtasks.iter().filter(|s| s.done).count()
    }

    pub fn subtask_pct(&self) -> u32 {
        let done = self.subtasks_done() as u32;
        (done * 100 + (SUBTASK_COUNT as u32) / 2) / (SUBTASK_COUNT as u32)
    }

    /// Two-letter avatar initials (ASCII uppercase fallback for crisp badges).
    pub fn initials(&self) -> String {
        let mut out = String::new();
        for part in self.assignee.split_whitespace().take(2) {
            if let Some(ch) = part.chars().next() {
                if ch.is_ascii() {
                    out.push(ch.to_ascii_uppercase());
                } else {
                    out.push(ch);
                    break;
                }
            }
        }
        if out.is_empty() {
            out.push_str("UN");
        }
        out
    }

    pub fn matches_filters(
        &self,
        query: &str,
        pri_filter: PriorityFilter,
        tag_filter: TagFilter,
    ) -> bool {
        if !pri_filter.matches(self.priority) {
            return false;
        }
        if !tag_filter.matches(self.tag) {
            return false;
        }
        let q = query.trim();
        if q.is_empty() {
            return true;
        }
        let ql = ascii_lower(q);
        contains_ci(&self.key, &ql)
            || contains_ci(&self.title, &ql)
            || contains_ci(&self.assignee, &ql)
            || contains_ci(&self.description, &ql)
            || contains_ci(self.tag.name(), &ql)
            || contains_ci(self.priority.label(), &ql)
            || self.subtasks.iter().any(|s| contains_ci(&s.title, &ql))
    }
}

pub fn ascii_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        out.push(ch.to_ascii_lowercase());
    }
    out
}

fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    ascii_lower(haystack).contains(needle_lower)
}

pub fn sanitize_story_points(pts: u8) -> u8 {
    match pts {
        1 | 2 | 3 | 5 | 8 => pts,
        0 => 1,
        4 => 3,
        6 | 7 => 5,
        _ => 8,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SprintMetrics {
    pub total_cards: usize,
    pub visible_cards: usize,
    pub done_cards: usize,
    pub total_points: u32,
    pub done_points: u32,
    pub remaining_points: u32,
    pub completion_pct: u32,
    pub col_cards: [usize; COLUMN_COUNT],
    pub col_points: [u32; COLUMN_COUNT],
    pub in_progress_count: usize,
    pub wip_limit: usize,
    pub wip_exceeded: bool,
    pub subtasks_done: usize,
    pub subtasks_total: usize,
    /// Ideal remaining story points across Days 1..=8 (index 0..=7).
    pub burndown_ideal: [u32; BURNDOWN_DAYS],
    /// Actual remaining story points across Days 1..=6 (idx 0..=5) + projected Day 7..8.
    pub burndown_actual: [u32; BURNDOWN_DAYS],
    /// Zero-based index of the current sprint day (`5` = Day 6 of 8).
    pub current_day_idx: usize,
}

/// Compute pure-integer sprint metrics and 8-day burndown trajectory.
pub fn compute_metrics(
    cards: &[Card],
    visible_cards: usize,
    wip_limit: usize,
) -> SprintMetrics {
    let mut col_cards = [0usize; COLUMN_COUNT];
    let mut col_points = [0u32; COLUMN_COUNT];
    let mut total_points = 0u32;
    let mut subtasks_done = 0usize;
    let mut subtasks_total = 0usize;

    for card in cards {
        let ci = card.column.index();
        col_cards[ci] += 1;
        let pts = card.points as u32;
        col_points[ci] += pts;
        total_points += pts;
        subtasks_done += card.subtasks_done();
        subtasks_total += SUBTASK_COUNT;
    }

    let done_cards = col_cards[Column::Done.index()];
    let done_points = col_points[Column::Done.index()];
    let remaining_points = total_points.saturating_sub(done_points);
    let completion_pct = if total_points == 0 {
        0
    } else {
        (done_points * 100 + total_points / 2) / total_points
    };

    let in_progress_count = col_cards[Column::InProgress.index()];
    let wip_exceeded = in_progress_count > wip_limit;

    // Pure-integer 8-day ideal linear burndown from total_points -> 0.
    let mut burndown_ideal = [0u32; BURNDOWN_DAYS];
    for d in 0..BURNDOWN_DAYS {
        let steps_left = (BURNDOWN_DAYS - 1 - d) as u32;
        let denom = (BURNDOWN_DAYS - 1) as u32;
        burndown_ideal[d] = (total_points * steps_left + denom / 2) / denom;
    }

    // Pure-integer actual trajectory up to Day 6 (index 5) + Review/InProg projection.
    let current_day_idx = 5usize;
    let burn_weights: [u32; 6] = [0, 15, 32, 54, 78, 100];
    let mut burndown_actual = [0u32; BURNDOWN_DAYS];
    for (d, &w) in burn_weights.iter().enumerate() {
        let burned_so_far = (done_points * w + 50) / 100;
        burndown_actual[d] = total_points.saturating_sub(burned_so_far);
    }
    // Exact current remaining on Day 6
    burndown_actual[current_day_idx] = remaining_points;
    let review_pts = col_points[Column::Review.index()];
    let in_prog_pts = col_points[Column::InProgress.index()];
    // Projected Day 7 (after Review merges) & Day 8 (half of In Progress completes)
    burndown_actual[6] = remaining_points.saturating_sub(review_pts);
    burndown_actual[7] = burndown_actual[6].saturating_sub((in_prog_pts + 1) / 2);

    SprintMetrics {
        total_cards: cards.len(),
        visible_cards,
        done_cards,
        total_points,
        done_points,
        remaining_points,
        completion_pct,
        col_cards,
        col_points,
        in_progress_count,
        wip_limit,
        wip_exceeded,
        subtasks_done,
        subtasks_total,
        burndown_ideal,
        burndown_actual,
        current_day_idx,
    }
}

pub const SHOWCASE_BOARD_NAME: &str = "FreeModOS v0.8 Launch Sprint";
pub const SHOWCASE_NEXT_ID: u32 = 111;
pub const SHOWCASE_INITIAL_CARD_ID: u32 = 104;

/// Build the rich preloaded 10-card "FreeModOS v0.8 Launch Sprint" board across all 4 columns.
pub fn showcase_cards() -> Vec<Card> {
    vec![
        // Backlog (3 cards, 10 pts)
        Card {
            id: 101,
            key: format!("FM-101"),
            column: Column::Backlog,
            title: String::from("Multi-monitor DPI scaling polish"),
            assignee: String::from("Mina Park"),
            due_date: String::from("2026-12-29"),
            description: String::from(
                "Align per-output cursor hotspot and titlebar hitboxes across mixed 1x/2x monitors.",
            ),
            priority: Priority::P2,
            tag: Tag::Feature,
            points: 3,
            subtasks: [
                Subtask::new("Audit 2x HiDPI cursor bitmap", true),
                Subtask::new("Sync per-output scale factor", false),
                Subtask::new("Verify titlebar hitboxes", false),
            ],
        },
        Card {
            id: 102,
            key: format!("FM-102"),
            column: Column::Backlog,
            title: String::from("Sandbox capability audit for Wave v0.8"),
            assignee: String::from("Alex Chen"),
            due_date: String::from("2026-12-30"),
            description: String::from(
                "Verify least-privilege manifest capabilities and filesystem scope limits for all Wave v0.8 apps.",
            ),
            priority: Priority::P1,
            tag: Tag::Security,
            points: 5,
            subtasks: [
                Subtask::new("Map per-app filesystem scopes", true),
                Subtask::new("Validate capability deny rules", false),
                Subtask::new("Run sandbox regression suite", false),
            ],
        },
        Card {
            id: 103,
            key: format!("FM-103"),
            column: Column::Backlog,
            title: String::from("Dark-glass icon refresh for launcher"),
            assignee: String::from("Sora Kim"),
            due_date: String::from("2027-01-02"),
            description: String::from(
                "Unify 24px launcher glyphs and contrast ratios across Slate, Dusk, and Linen desktop themes.",
            ),
            priority: Priority::P3,
            tag: Tag::Design,
            points: 2,
            subtasks: [
                Subtask::new("Sketch 24px vector icon grid", false),
                Subtask::new("Check WCAG badge contrast", false),
                Subtask::new("Capture theme preview shots", false),
            ],
        },
        // In Progress (3 cards, 16 pts — right at WIP limit 3/3!)
        Card {
            id: 104,
            key: format!("FM-104"),
            column: Column::InProgress,
            title: String::from("OS-native semantic UI router v2"),
            assignee: String::from("Junho Lee"),
            due_date: String::from("2026-12-27"),
            description: String::from(
                "Zero-coordinate OP_SEMANTIC_ACT dispatch with FNV-1a tree dedup and strict 96-node bounds check.",
            ),
            priority: Priority::P0,
            tag: Tag::Ai,
            points: 8,
            subtasks: [
                Subtask::new("Zero-coord act dispatch path", true),
                Subtask::new("FNV-1a semantic tree dedup", true),
                Subtask::new("Stress-test 96-node ceiling", false),
            ],
        },
        Card {
            id: 105,
            key: format!("FM-105"),
            column: Column::InProgress,
            title: String::from("Fix compositor SHM damage union flicker"),
            assignee: String::from("Elena Rostova"),
            due_date: String::from("2026-12-27"),
            description: String::from(
                "Clamp partial dirty rectangles during overlapping window drags to eliminate single-frame tear.",
            ),
            priority: Priority::P1,
            tag: Tag::Bug,
            points: 5,
            subtasks: [
                Subtask::new("Reproduce multi-window tear", true),
                Subtask::new("Clamp partial damage rects", false),
                Subtask::new("Add QEMU frame hash verify", false),
            ],
        },
        Card {
            id: 106,
            key: format!("FM-106"),
            column: Column::InProgress,
            title: String::from("KanbanFlow PDF 1.4 & CSV sprint exports"),
            assignee: String::from("Devon Brooks"),
            due_date: String::from("2026-12-28"),
            description: String::from(
                "Generate RFC 4180 CSV issue tables, Markdown boards, and A4 burndown PDFs via studio-io.",
            ),
            priority: Priority::P2,
            tag: Tag::Feature,
            points: 3,
            subtasks: [
                Subtask::new("Implement RFC 4180 CSV writer", true),
                Subtask::new("Build A4 burndown PDF report", true),
                Subtask::new("Verify Excel & Jira import", false),
            ],
        },
        // Review (2 cards, 8 pts)
        Card {
            id: 107,
            key: format!("FM-107"),
            column: Column::Review,
            title: String::from("Enforce 64 KiB bare-metal stack guards"),
            assignee: String::from("Alex Chen"),
            due_date: String::from("2026-12-26"),
            description: String::from(
                "Audit all Track B crates for heap-boxed App roots and <1 KiB compressor stack frames.",
            ),
            priority: Priority::P0,
            tag: Tag::Security,
            points: 5,
            subtasks: [
                Subtask::new("Audit heap-boxed App structs", true),
                Subtask::new("Verify zlib heap frame size", true),
                Subtask::new("Sign off release ELF guard", false),
            ],
        },
        Card {
            id: 108,
            key: format!("FM-108"),
            column: Column::Review,
            title: String::from("Linear-grade typography & text clipping"),
            assignee: String::from("Sora Kim"),
            due_date: String::from("2026-12-26"),
            description: String::from(
                "Measure every pill and card label via uitk::fonts::text_width with safe UTF-8 ellipsis.",
            ),
            priority: Priority::P1,
            tag: Tag::Design,
            points: 3,
            subtasks: [
                Subtask::new("Enforce text_width truncation", true),
                Subtask::new("Polish CJK ellipsis wrapping", true),
                Subtask::new("Review Slate & Linen themes", false),
            ],
        },
        // Done (2 cards, 8 pts)
        Card {
            id: 109,
            key: format!("FM-109"),
            column: Column::Done,
            title: String::from("Semantic node hit-test & bounds verifier"),
            assignee: String::from("Junho Lee"),
            due_date: String::from("2026-12-24"),
            description: String::from(
                "Automated test harness validating unique non-zero IDs and non-overlapping control rects.",
            ),
            priority: Priority::P1,
            tag: Tag::Ai,
            points: 5,
            subtasks: [
                Subtask::new("Assert unique non-zero IDs", true),
                Subtask::new("Reject overlapping node rects", true),
                Subtask::new("Pass CI across native crates", true),
            ],
        },
        Card {
            id: 110,
            key: format!("FM-110"),
            column: Column::Done,
            title: String::from("Studio-IO MemoryFs deterministic harness"),
            assignee: String::from("Mina Park"),
            due_date: String::from("2026-12-25"),
            description: String::from(
                "Cross-target FsBackend trait enabling zero-disk host round-trip tests for all export formats.",
            ),
            priority: Priority::P2,
            tag: Tag::Feature,
            points: 3,
            subtasks: [
                Subtask::new("Implement in-memory FS tree", true),
                Subtask::new("Add parent_dir auto creation", true),
                Subtask::new("Cover export round-trip tests", true),
            ],
        },
    ]
}
