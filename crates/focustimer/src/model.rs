//! Core domain models, calendar date arithmetic, project definitions, and showcase data
//! for FocusTimer (`no_std + alloc`, pure integer).

use alloc::{format, string::String, vec::Vec};

pub const PROJECT_COUNT: usize = 5;
pub const HEATMAP_WEEKS: usize = 12;
pub const HEATMAP_DAYS: usize = HEATMAP_WEEKS * 7; // 84 days
pub const TODAY_IDX: usize = HEATMAP_DAYS - 1; // Day 83 = 2026-12-26 (Saturday)
pub const MIN_DAILY_GOAL: u32 = 4;
pub const MAX_DAILY_GOAL: u32 = 12;
pub const MIN_DURATION_SECS: u32 = 5 * 60;
pub const MAX_DURATION_SECS: u32 = 120 * 60;
pub const MAX_UNDO: usize = 16;

/// Pure-integer Gregorian calendar date (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Date {
    pub const fn new(year: i32, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    pub const fn is_leap(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
    }

    pub const fn days_in_month(year: i32, month: u8) -> u8 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if Self::is_leap(year) {
                    29
                } else {
                    28
                }
            }
            _ => 30,
        }
    }

    pub fn add_days(self, mut delta: i32) -> Self {
        let mut y = self.year;
        let mut m = self.month;
        let mut d = self.day as i32;
        while delta > 0 {
            let dim = Self::days_in_month(y, m) as i32;
            let rem = dim - d;
            if delta <= rem {
                d += delta;
                delta = 0;
            } else {
                delta -= rem + 1;
                d = 1;
                if m == 12 {
                    m = 1;
                    y += 1;
                } else {
                    m += 1;
                }
            }
        }
        while delta < 0 {
            if d + delta >= 1 {
                d += delta;
                delta = 0;
            } else {
                delta += d;
                if m == 1 {
                    m = 12;
                    y -= 1;
                } else {
                    m -= 1;
                }
                d = Self::days_in_month(y, m) as i32;
            }
        }
        Self {
            year: y,
            month: m,
            day: d as u8,
        }
    }

    pub fn iso_string(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn short_md(self) -> String {
        format!("{:02}-{:02}", self.month, self.day)
    }
}

/// Day 0 of the 12-week heatmap: Sunday `2026-10-04`. Day 83 (`TODAY_IDX`) is Saturday `2026-12-26`.
pub const WINDOW_START_DATE: Date = Date::new(2026, 10, 4);

pub fn date_for_day(day_idx: usize) -> Date {
    WINDOW_START_DATE.add_days(day_idx.min(TODAY_IDX) as i32)
}

pub const fn weekday_short(day_idx: usize) -> &'static str {
    match day_idx % 7 {
        0 => "Su",
        1 => "Mo",
        2 => "Tu",
        3 => "We",
        4 => "Th",
        5 => "Fr",
        _ => "Sa",
    }
}

pub const fn weekday_name(day_idx: usize) -> &'static str {
    match day_idx % 7 {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    }
}

/// Pomodoro timer preset mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerMode {
    Focus,
    DeepWork,
    ShortBreak,
    LongBreak,
}

impl TimerMode {
    pub const ALL: [Self; 4] = [Self::Focus, Self::DeepWork, Self::ShortBreak, Self::LongBreak];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Focus,
            1 => Self::DeepWork,
            2 => Self::ShortBreak,
            _ => Self::LongBreak,
        }
    }

    pub const fn default_secs(self) -> u32 {
        match self {
            Self::Focus => 25 * 60,
            Self::DeepWork => 50 * 60,
            Self::ShortBreak => 5 * 60,
            Self::LongBreak => 15 * 60,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::DeepWork => "Deep Work",
            Self::ShortBreak => "Short Break",
            Self::LongBreak => "Long Break",
        }
    }

    pub const fn tab_label(self) -> &'static str {
        match self {
            Self::Focus => "Focus 25m",
            Self::DeepWork => "Deep 50m",
            Self::ShortBreak => "Short 5m",
            Self::LongBreak => "Long 15m",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::DeepWork => "Deep",
            Self::ShortBreak => "Break",
            Self::LongBreak => "Long",
        }
    }

    pub const fn accent_rgb(self) -> u32 {
        match self {
            Self::Focus => 0x10B981,      // Emerald
            Self::DeepWork => 0x8B5CF6,   // Violet
            Self::ShortBreak => 0x38BDF8, // Sky Cyan
            Self::LongBreak => 0xF59E0B,  // Amber Gold
        }
    }

    pub const fn is_focus(self) -> bool {
        matches!(self, Self::Focus | Self::DeepWork)
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::DeepWork => "deep_work",
            Self::ShortBreak => "short_break",
            Self::LongBreak => "long_break",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        match s.trim() {
            "focus" | "Focus" => Some(Self::Focus),
            "deep_work" | "Deep Work" | "Deep" => Some(Self::DeepWork),
            "short_break" | "Short Break" | "Break" => Some(Self::ShortBreak),
            "long_break" | "Long Break" | "Long" => Some(Self::LongBreak),
            _ => None,
        }
    }
}

/// Static project metadata for the 5 built-in color-coded focus projects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectDef {
    pub name: &'static str,
    pub short_name: &'static str,
    pub color_rgb: u32,
}

pub const PROJECTS: [ProjectDef; PROJECT_COUNT] = [
    ProjectDef {
        name: "FreeModOS Core",
        short_name: "FMOS Core",
        color_rgb: 0x10B981, // Emerald
    },
    ProjectDef {
        name: "Creator Apps",
        short_name: "Creator",
        color_rgb: 0x38BDF8, // Sky Cyan
    },
    ProjectDef {
        name: "Design & QA",
        short_name: "Design/QA",
        color_rgb: 0xA78BFA, // Violet
    },
    ProjectDef {
        name: "Docs & Specs",
        short_name: "Docs",
        color_rgb: 0xF59E0B, // Amber
    },
    ProjectDef {
        name: "Research",
        short_name: "Research",
        color_rgb: 0xFB7185, // Rose
    },
];

/// Historical per-day archive bucket for days prior to the live session list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayArchive {
    pub proj_minutes: [u32; PROJECT_COUNT],
    pub sessions: u16,
}

impl DayArchive {
    pub const EMPTY: Self = Self {
        proj_minutes: [0; PROJECT_COUNT],
        sessions: 0,
    };

    pub fn total_minutes(&self) -> u32 {
        self.proj_minutes.iter().copied().sum()
    }
}

/// Individual completed Pomodoro or quick-logged session entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEntry {
    pub id: u32,
    pub day_idx: usize,
    pub time_hm: String,
    pub project_idx: usize,
    pub task: String,
    pub duration_min: u32,
    pub mode: TimerMode,
}

/// Input focus target inside FocusTimer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    TaskNote,
}

/// Undo/Redo state snapshot (heap-stored inside bounded 16-level stacks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoSnapshot {
    pub mode: TimerMode,
    pub duration_secs: u32,
    pub remaining_secs: u32,
    pub active_project: usize,
    pub daily_goal: u32,
    pub task_note: String,
    pub archive_days: Vec<DayArchive>,
    pub sessions: Vec<SessionEntry>,
    pub next_session_id: u32,
}

/// Format seconds as `MM:SS` (e.g., `18:20`, `50:00`, `120:00`).
pub fn format_mmss(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{:02}:{:02}", m, s)
}

/// Format minutes concisely as `Xh Ym` or `Ym`.
pub fn format_hours_mins(total_mins: u32) -> String {
    let h = total_mins / 60;
    let m = total_mins % 60;
    if h == 0 {
        format!("{}m", m)
    } else if m == 0 {
        format!("{}h", h)
    } else {
        format!("{}h {:02}m", h, m)
    }
}

/// Format minutes as decimal hours with 1 fractional digit using pure integer arithmetic (`13.3h`).
pub fn format_hours_tenth(total_mins: u32) -> String {
    let tenths = (total_mins * 10 + 30) / 60;
    format!("{}.{}h", tenths / 10, tenths % 10)
}

/// Map daily focus minutes to GitHub-style 5-level emerald intensity (`0..=4`).
pub const fn heatmap_level(minutes: u32) -> u8 {
    if minutes == 0 {
        0
    } else if minutes <= 25 {
        1
    } else if minutes <= 60 {
        2
    } else if minutes <= 110 {
        3
    } else {
        4
    }
}

/// Build the rich preloaded 12-week showcase archive & recent session log:
/// - Exact **9-day Current Streak** (`days 75..=83` non-zero, `day 74 == 0`).
/// - Exact **12-day Best Streak** (`days 32..=43` non-zero, `day 31 == 0`, `day 44 == 0`).
/// - Today (`day 83`) has **4 completed focus sessions** (`125m`, `4 / 6` daily goal).
/// - All 5 projects have rich realistic focus totals and distribution bars.
pub fn build_showcase_data() -> (Vec<DayArchive>, Vec<SessionEntry>, u32) {
    // 84-day planned total minutes for days 0..=80 (days 81..=83 come directly from `sessions`).
    // Notice:
    // - Days 32..=43 (12 days): all > 0; day 31 == 0 and day 44 == 0 -> Best Streak = 12!
    // - Days 75..=80 (6 days) + days 81..=83 (3 days from sessions) = 9 days; day 74 == 0 -> Current Streak = 9!
    // - No other contiguous run exceeds 8 days.
    const ARCHIVE_MINS: [u32; 81] = [
        // Wk 1 (days 0..6)
        50, 75, 100, 50, 125, 25, 0,
        // Wk 2 (days 7..13)
        25, 75, 100, 0, 50, 125, 75,
        // Wk 3 (days 14..20)
        0, 50, 75, 125, 100, 50, 25,
        // Wk 4 (days 21..27)
        0, 75, 100, 150, 75, 50, 0,
        // Wk 5 (days 28..34) — day 31 is 0; Best Streak starts at day 32!
        50, 75, 25, 0, 75, 100, 125,
        // Wk 6 (days 35..41) — Best Streak continues (days 35..41)
        50, 100, 150, 125, 75, 100, 50,
        // Wk 7 (days 42..48) — Best Streak ends at day 43 (12d), day 44 == 0
        75, 125, 0, 50, 75, 100, 25,
        // Wk 8 (days 49..55)
        0, 75, 125, 100, 50, 75, 0,
        // Wk 9 (days 56..62)
        25, 100, 125, 75, 0, 50, 75,
        // Wk 10 (days 63..69)
        50, 125, 150, 100, 75, 0, 25,
        // Wk 11 (days 70..76) — day 74 == 0; Current Streak starts at day 75!
        75, 100, 50, 25, 0, 75, 100,
        // Wk 12 first 4 days (days 77..80): Sun..Wed
        75, 125, 150, 100,
    ];

    let mut archive = alloc::vec![DayArchive::EMPTY; HEATMAP_DAYS];
    for (day, &mins) in ARCHIVE_MINS.iter().enumerate() {
        if mins == 0 {
            continue;
        }
        let sessions = ((mins + 24) / 25).max(1) as u16;
        // Distribute each day's minutes cleanly across 2 projects with deterministic weights
        // so FreeModOS Core > Creator Apps > Design & QA > Docs & Specs > Research.
        let primary = match day % 10 {
            0 | 3 | 6 | 9 => 0, // FreeModOS Core
            1 | 4 | 7 => 1,     // Creator Apps
            2 | 8 => 2,         // Design & QA
            _ => 3,             // Docs & Specs
        };
        let secondary = match day % 5 {
            0 => 4, // Research
            1 => 3, // Docs & Specs
            2 => 1, // Creator Apps
            3 => 2, // Design & QA
            _ => 0, // FreeModOS Core
        };
        if mins >= 75 && primary != secondary {
            let split_sec = 25;
            archive[day].proj_minutes[primary] += mins - split_sec;
            archive[day].proj_minutes[secondary] += split_sec;
        } else {
            archive[day].proj_minutes[primary] += mins;
        }
        archive[day].sessions = sessions;
    }

    // Recent detailed session log covering days 81, 82, and 83 (today has 4 focus sessions).
    let entries: &[(usize, &str, usize, &str, u32, TimerMode)] = &[
        (81, "09:20", 0, "ShmWindow damage coalescing", 50, TimerMode::DeepWork),
        (81, "11:10", 3, "Semantic UI spec & node audit", 25, TimerMode::Focus),
        (81, "14:40", 4, "Zero-float atan2 LUT benchmarks", 25, TimerMode::Focus),
        (82, "09:00", 1, "Wave v08 studio icon pass", 50, TimerMode::DeepWork),
        (82, "10:15", 2, "Dark-glass palette harmony check", 25, TimerMode::Focus),
        (82, "13:20", 0, "Idle ack barrier stress test", 25, TimerMode::Focus),
        (82, "15:05", 3, "CSV & Markdown export schema", 25, TimerMode::Focus),
        // Today (day 83 = 2026-12-26): 4 completed focus sessions -> 4 / 6 daily goal!
        (83, "09:10", 0, "Compositor frame pacing & ring", 50, TimerMode::DeepWork),
        (83, "10:25", 1, "PDF 1.4 vector heatmap export", 25, TimerMode::Focus),
        (83, "11:05", 2, "Dark-glass contrast & truncation", 25, TimerMode::Focus),
        (83, "13:30", 0, "Integer LUT circular arc math", 25, TimerMode::Focus),
    ];

    let mut sessions = Vec::with_capacity(entries.len() + 8);
    let mut next_id = 1u32;
    for &(day_idx, hm, proj, task, mins, mode) in entries {
        sessions.push(SessionEntry {
            id: next_id,
            day_idx,
            time_hm: String::from(hm),
            project_idx: proj,
            task: String::from(task),
            duration_min: mins,
            mode,
        });
        next_id += 1;
    }

    (archive, sessions, next_id)
}
