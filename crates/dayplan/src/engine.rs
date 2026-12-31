//! Pure `no_std + alloc` domain engine for DayPlan:
//! - Gregorian calendar math (leap years, weekdays, 42-cell month grids, date arithmetic)
//! - Prioritized task & event checklist with smart `HH:MM` quick-add parsing, filtering, sorting
//! - Pomodoro focus timer (nanosecond monotonic ticks, presets, auto-phase transitions, logging)
//! - RFC 5545 `.ics` (`VCALENDAR` / `VEVENT` / `VTODO`) generator with escaping and 75-octet folding
//! - Resilient line-based persistence format for `/home/.appdata/dayplan/planner.txt`

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use app_semantic::SemanticLogger;

pub const DEFAULT_TODAY: Date = Date {
    year: 2026,
    month: 12,
    day: 25,
};

pub const MAX_TITLE_LEN: usize = 96;
pub const MAX_TASKS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Date {
    pub const fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        if year < 1970 || year > 2199 || month < 1 || month > 12 {
            return None;
        }
        let max_d = days_in_month(year, month);
        if day < 1 || day > max_d {
            return None;
        }
        Some(Self { year, month, day })
    }

    pub fn from_rtc_or_default(year: u16, month: u8, day: u8) -> Self {
        let y = i32::from(year);
        if (2020..=2099).contains(&y) {
            if let Some(d) = Self::new(y, month, day) {
                return d;
            }
        }
        DEFAULT_TODAY
    }

    /// Days since Unix epoch (1970-01-01 = 0), using Howard Hinnant's civil algorithm.
    pub fn to_days(self) -> i64 {
        let y = i64::from(self.year) - if self.month <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = (y - era * 400) as u64;
        let m = u64::from(self.month);
        let d = u64::from(self.day);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe as i64 - 719_468
    }

    /// Inverse of `to_days`: civil Gregorian date from Unix epoch day count.
    pub fn from_days(z: i64) -> Self {
        let z = z + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = (y + if m <= 2 { 1 } else { 0 }).clamp(1970, 2199) as i32;
        Self {
            year,
            month: m as u8,
            day: d as u8,
        }
    }

    pub fn add_days(self, delta: i64) -> Self {
        Self::from_days(self.to_days().saturating_add(delta))
    }

    /// Weekday: 0 = Sunday, 1 = Monday, ..., 6 = Saturday.
    /// 1970-01-01 was Thursday (4).
    pub fn weekday(self) -> u8 {
        let rem = (self.to_days() + 4).rem_euclid(7);
        rem as u8
    }

    pub fn format_iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn format_ics_date(self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    pub fn format_header(self) -> String {
        format!(
            "{}, {} {}, {}",
            weekday_short(self.weekday()),
            month_short(self.month),
            self.day,
            self.year
        )
    }

    pub fn format_day_title(self) -> String {
        format!(
            "{}, {} {}",
            weekday_full(self.weekday()),
            month_short(self.month),
            self.day
        )
    }

    pub fn parse_iso(s: &str) -> Option<Self> {
        let mut parts = s.trim().split('-');
        let y = parts.next()?.parse::<i32>().ok()?;
        let m = parts.next()?.parse::<u8>().ok()?;
        let d = parts.next()?.parse::<u8>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Self::new(y, m, d)
    }
}

pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

pub fn add_months(year: i32, month: u8, delta: i32) -> (i32, u8) {
    let total = (year * 12 + i32::from(month) - 1).saturating_add(delta);
    let clamped = total.clamp(1970 * 12, 2199 * 12 + 11);
    let new_y = clamped.div_euclid(12);
    let new_m = (clamped.rem_euclid(12) + 1) as u8;
    (new_y, new_m)
}

pub const fn month_name(month: u8) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    }
}

pub const fn month_short(month: u8) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "???",
    }
}

pub const fn weekday_short(wd: u8) -> &'static str {
    match wd {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        6 => "Sat",
        _ => "???",
    }
}

pub const fn weekday_full(wd: u8) -> &'static str {
    match wd {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        _ => "Day",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarCell {
    pub date: Date,
    pub in_month: bool,
}

/// Builds the 6x7 (42-cell) calendar grid starting on Sunday for `(year, month)`.
pub fn month_grid(year: i32, month: u8) -> [CalendarCell; 42] {
    let first = Date::new(year, month, 1).unwrap_or(DEFAULT_TODAY);
    let lead = i64::from(first.weekday());
    let start = first.add_days(-lead);
    core::array::from_fn(|i| {
        let d = start.add_days(i as i64);
        CalendarCell {
            date: d,
            in_month: d.year == year && d.month == month,
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    High = 0,
    Medium = 1,
    Low = 2,
}

impl Priority {
    pub const fn label(self) -> &'static str {
        match self {
            Self::High => "HIGH",
            Self::Medium => "MED",
            Self::Low => "LOW",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::High => Self::Medium,
            Self::Medium => Self::Low,
            Self::Low => Self::High,
        }
    }

    pub const fn ics_priority(self) -> u8 {
        match self {
            Self::High => 1,
            Self::Medium => 5,
            Self::Low => 9,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::High => "H",
            Self::Medium => "M",
            Self::Low => "L",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim() {
            "H" | "HIGH" | "0" | "1" => Self::High,
            "L" | "LOW" | "2" | "9" => Self::Low,
            _ => Self::Medium,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Work,
    Dev,
    Study,
    Life,
}

impl Category {
    pub const ALL: [Self; 4] = [Self::Work, Self::Dev, Self::Study, Self::Life];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Work => "Work",
            Self::Dev => "Dev",
            Self::Study => "Study",
            Self::Life => "Life",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Work => Self::Dev,
            Self::Dev => Self::Study,
            Self::Study => Self::Life,
            Self::Life => Self::Work,
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "Dev" | "DEV" => Self::Dev,
            "Study" | "STUDY" => Self::Study,
            "Life" | "LIFE" => Self::Life,
            _ => Self::Work,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskFilter {
    All,
    Open,
    High,
    Done,
}

impl TaskFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Open, Self::High, Self::Done];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Open => "Open",
            Self::High => "High",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewTab {
    Planner,
    Focus,
    Export,
}

impl ViewTab {
    pub const ALL: [Self; 3] = [Self::Planner, Self::Focus, Self::Export];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Planner => "Planner",
            Self::Focus => "Focus",
            Self::Export => "Export .ICS",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Planner => Self::Focus,
            Self::Focus => Self::Export,
            Self::Export => Self::Planner,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Planner => Self::Export,
            Self::Focus => Self::Planner,
            Self::Export => Self::Focus,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: u32,
    pub date: Date,
    /// Optional scheduled start time in minutes from midnight (0..1440). `None` = untimed TODO.
    pub start_min: Option<u16>,
    /// Scheduled duration in minutes (15..480).
    pub duration_min: u16,
    pub priority: Priority,
    pub category: Category,
    pub done: bool,
    pub pomodoros_done: u8,
    pub pomodoros_est: u8,
    pub title: String,
}

impl Task {
    pub fn format_time_slot(&self) -> String {
        match self.start_min {
            Some(m) => format_hhmm(m),
            None => String::from("TODO"),
        }
    }
}

pub fn format_hhmm(mins: u16) -> String {
    let clamped = mins % 1440;
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

/// Parses an optional leading `HH:MM ` prefix from quick-add input.
/// Example: `"14:30 Review PR"` -> `(Some(870), "Review PR")`.
pub fn parse_quick_add(raw: &str) -> (Option<u16>, String) {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 6
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b':'
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && bytes[5] == b' '
    {
        let h = u16::from(bytes[0] - b'0') * 10 + u16::from(bytes[1] - b'0');
        let m = u16::from(bytes[3] - b'0') * 10 + u16::from(bytes[4] - b'0');
        if h < 24 && m < 60 {
            let rest = trimmed[6..].trim();
            if !rest.is_empty() {
                return (Some(h * 60 + m), truncate_chars(rest, MAX_TITLE_LEN));
            }
        }
    }
    (None, truncate_chars(trimmed, MAX_TITLE_LEN))
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

pub const TIME_SLOTS: [Option<u16>; 7] = [
    Some(9 * 60),
    Some(10 * 60 + 30),
    Some(13 * 60),
    Some(14 * 60 + 30),
    Some(16 * 60),
    Some(18 * 60),
    None,
];

pub fn next_time_slot(current: Option<u16>) -> Option<u16> {
    let pos = TIME_SLOTS.iter().position(|&s| s == current);
    match pos {
        Some(i) => TIME_SLOTS[(i + 1) % TIME_SLOTS.len()],
        None => TIME_SLOTS[0],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PomodoroPhase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl PomodoroPhase {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Focus => "FOCUS",
            Self::ShortBreak => "SHORT BREAK",
            Self::LongBreak => "LONG BREAK",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Focus => "FOCUS",
            Self::ShortBreak => "SHORT",
            Self::LongBreak => "LONG",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Focus => Self::ShortBreak,
            Self::ShortBreak => Self::LongBreak,
            Self::LongBreak => Self::Focus,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Focus => Self::LongBreak,
            Self::ShortBreak => Self::Focus,
            Self::LongBreak => Self::ShortBreak,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PomodoroPreset {
    Classic, // 25 / 5 / 15
    Deep,    // 50 / 10 / 20
    Sprint,  // 15 / 3 / 10
}

impl PomodoroPreset {
    pub const ALL: [Self; 3] = [Self::Classic, Self::Deep, Self::Sprint];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic 25/5",
            Self::Deep => "Deep 50/10",
            Self::Sprint => "Sprint 15/3",
        }
    }

    pub const fn durations_min(self) -> (u16, u16, u16) {
        match self {
            Self::Classic => (25, 5, 15),
            Self::Deep => (50, 10, 20),
            Self::Sprint => (15, 3, 10),
        }
    }

    pub const fn code(self) -> u8 {
        match self {
            Self::Classic => 0,
            Self::Deep => 1,
            Self::Sprint => 2,
        }
    }

    pub const fn from_code(v: u8) -> Self {
        match v {
            1 => Self::Deep,
            2 => Self::Sprint,
            _ => Self::Classic,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionEntry {
    pub task_title: String,
    pub minutes: u16,
}

#[derive(Clone, Debug)]
pub struct PomodoroState {
    pub preset: PomodoroPreset,
    pub focus_min: u16,
    pub short_min: u16,
    pub long_min: u16,
    pub phase: PomodoroPhase,
    pub remaining_secs: u32,
    pub subsec_ns: u64,
    pub running: bool,
    pub completed_today: u32,
    pub focus_minutes_today: u32,
    pub cycle_count: u8,
    pub active_task_id: Option<u32>,
    pub log: Vec<SessionEntry>,
}

impl PomodoroState {
    pub fn new(active_task_id: Option<u32>) -> Self {
        let (f, s, l) = PomodoroPreset::Classic.durations_min();
        Self {
            preset: PomodoroPreset::Classic,
            focus_min: f,
            short_min: s,
            long_min: l,
            phase: PomodoroPhase::Focus,
            remaining_secs: u32::from(f) * 60,
            subsec_ns: 0,
            running: false,
            completed_today: 2,
            focus_minutes_today: 50,
            cycle_count: 2,
            active_task_id,
            log: vec![
                SessionEntry {
                    task_title: String::from("Architecture standup & sync"),
                    minutes: 25,
                },
                SessionEntry {
                    task_title: String::from("Review compositor damage patches"),
                    minutes: 25,
                },
            ],
        }
    }

    pub fn phase_total_secs(&self) -> u32 {
        let mins = match self.phase {
            PomodoroPhase::Focus => self.focus_min,
            PomodoroPhase::ShortBreak => self.short_min,
            PomodoroPhase::LongBreak => self.long_min,
        };
        u32::from(mins.max(1)) * 60
    }

    /// Progress in permille (`0..=1000`), where 0 = just started, 1000 = finished.
    pub fn progress_permille(&self) -> u32 {
        let total = self.phase_total_secs().max(1);
        let elapsed = total.saturating_sub(self.remaining_secs);
        ((u64::from(elapsed) * 1000) / u64::from(total)).min(1000) as u32
    }

    pub fn format_mmss(&self) -> String {
        let m = self.remaining_secs / 60;
        let s = self.remaining_secs % 60;
        format!("{m:02}:{s:02}")
    }

    pub fn set_phase(&mut self, phase: PomodoroPhase) {
        self.phase = phase;
        self.remaining_secs = self.phase_total_secs();
        self.subsec_ns = 0;
        self.running = false;
    }

    pub fn apply_preset(&mut self, preset: PomodoroPreset) {
        self.preset = preset;
        let (f, s, l) = preset.durations_min();
        self.focus_min = f;
        self.short_min = s;
        self.long_min = l;
        self.remaining_secs = self.phase_total_secs();
        self.subsec_ns = 0;
        self.running = false;
    }

    pub fn adjust_current_minutes(&mut self, delta_min: i16) {
        let target = match self.phase {
            PomodoroPhase::Focus => &mut self.focus_min,
            PomodoroPhase::ShortBreak => &mut self.short_min,
            PomodoroPhase::LongBreak => &mut self.long_min,
        };
        let next = (i32::from(*target) + i32::from(delta_min)).clamp(1, 90) as u16;
        *target = next;
        self.remaining_secs = u32::from(next) * 60;
        self.subsec_ns = 0;
    }

    pub fn toggle_run(&mut self) {
        if self.remaining_secs == 0 {
            self.remaining_secs = self.phase_total_secs();
        }
        self.running = !self.running;
        self.subsec_ns = 0;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.remaining_secs = self.phase_total_secs();
        self.subsec_ns = 0;
    }

    /// Advances timer by `delta_ns`. Returns `(changed_second, completed_focus_minutes)`.
    pub fn tick_ns(&mut self, delta_ns: u64, linked_title: &str) -> (bool, Option<u16>) {
        if !self.running {
            return (false, None);
        }
        // Cap single step to 5 seconds so suspend/resume never jumps multiple phases at once.
        let capped = delta_ns.min(5_000_000_000);
        self.subsec_ns = self.subsec_ns.saturating_add(capped);
        let secs = (self.subsec_ns / 1_000_000_000) as u32;
        if secs == 0 {
            return (false, None);
        }
        self.subsec_ns %= 1_000_000_000;
        if secs < self.remaining_secs {
            self.remaining_secs -= secs;
            return (true, None);
        }
        // Phase reached 00:00!
        self.remaining_secs = 0;
        self.running = false;
        let finished_focus = self.complete_current_phase(linked_title);
        (true, finished_focus)
    }

    /// Completes or skips the current phase. Returns `Some(focus_min)` if a Focus phase completed.
    pub fn complete_current_phase(&mut self, linked_title: &str) -> Option<u16> {
        match self.phase {
            PomodoroPhase::Focus => {
                let mins = self.focus_min;
                self.completed_today = self.completed_today.saturating_add(1);
                self.focus_minutes_today = self.focus_minutes_today.saturating_add(u32::from(mins));
                self.cycle_count = (self.cycle_count % 4) + 1;
                let title = if linked_title.is_empty() {
                    String::from("Deep focus session")
                } else {
                    truncate_chars(linked_title, 44)
                };
                self.log.insert(
                    0,
                    SessionEntry {
                        task_title: title,
                        minutes: mins,
                    },
                );
                if self.log.len() > 16 {
                    self.log.truncate(16);
                }
                let next_phase = if self.cycle_count >= 4 {
                    PomodoroPhase::LongBreak
                } else {
                    PomodoroPhase::ShortBreak
                };
                self.set_phase(next_phase);
                Some(mins)
            }
            PomodoroPhase::ShortBreak | PomodoroPhase::LongBreak => {
                if self.phase == PomodoroPhase::LongBreak {
                    self.cycle_count = 0;
                }
                self.set_phase(PomodoroPhase::Focus);
                None
            }
        }
    }

    pub fn skip_phase(&mut self) {
        let next = match self.phase {
            PomodoroPhase::Focus => {
                if self.cycle_count >= 3 {
                    PomodoroPhase::LongBreak
                } else {
                    PomodoroPhase::ShortBreak
                }
            }
            PomodoroPhase::ShortBreak | PomodoroPhase::LongBreak => PomodoroPhase::Focus,
        };
        self.set_phase(next);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IcsScope {
    All,
    CurrentMonth,
    SelectedDay,
}

impl IcsScope {
    pub const ALL: [Self; 3] = [Self::All, Self::CurrentMonth, Self::SelectedDay];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All Scheduled Items",
            Self::CurrentMonth => "Current Calendar Month",
            Self::SelectedDay => "Selected Day Only",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcsOptions {
    pub scope: IcsScope,
    pub include_vevent: bool,
    pub include_vtodo: bool,
    pub include_completed: bool,
}

impl Default for IcsOptions {
    fn default() -> Self {
        Self {
            scope: IcsScope::All,
            include_vevent: true,
            include_vtodo: true,
            include_completed: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcsStats {
    pub vevent_count: usize,
    pub vtodo_count: usize,
    pub byte_len: usize,
}

/// Escapes RFC 5545 TEXT property values (`\`, `;`, `,`, newlines).
pub fn ics_escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Appends an RFC 5545 content line folded at 75 octets with `\r\n ` continuation.
pub fn push_ics_folded(out: &mut String, line: &str) {
    let mut cur_bytes = 0usize;
    let mut first = true;
    for ch in line.chars() {
        let len = ch.len_utf8();
        let limit = if first { 75 } else { 74 };
        if cur_bytes + len > limit {
            out.push_str("\r\n ");
            cur_bytes = 0;
            first = false;
        }
        out.push(ch);
        cur_bytes += len;
    }
    out.push_str("\r\n");
}

/// Generates a standards-compliant RFC 5545 `.ics` calendar document.
pub fn generate_ics(
    tasks: &[Task],
    view_year: i32,
    view_month: u8,
    selected_date: Date,
    stamp_date: Date,
    opts: IcsOptions,
) -> (String, IcsStats) {
    let mut out = String::with_capacity(1024);
    push_ics_folded(&mut out, "BEGIN:VCALENDAR");
    push_ics_folded(&mut out, "VERSION:2.0");
    push_ics_folded(&mut out, "PRODID:-//FreeModOS//DayPlan 0.2.0//EN");
    push_ics_folded(&mut out, "CALSCALE:GREGORIAN");
    push_ics_folded(&mut out, "METHOD:PUBLISH");
    push_ics_folded(&mut out, "X-WR-CALNAME:DayPlan Schedule");

    let dtstamp = format!("{}T090000Z", stamp_date.format_ics_date());
    let mut vevent_count = 0usize;
    let mut vtodo_count = 0usize;

    let mut filtered: Vec<&Task> = tasks
        .iter()
        .filter(|t| {
            if !opts.include_completed && t.done {
                return false;
            }
            match opts.scope {
                IcsScope::All => true,
                IcsScope::CurrentMonth => t.date.year == view_year && t.date.month == view_month,
                IcsScope::SelectedDay => t.date == selected_date,
            }
        })
        .collect();
    filtered.sort_by_key(|t| (t.date, t.start_min.unwrap_or(u16::MAX), t.priority, t.id));

    for t in filtered {
        let summary = ics_escape_text(&t.title);
        let desc = ics_escape_text(&format!(
            "Category: {} | Priority: {} | Pomodoros: {}/{}",
            t.category.label(),
            t.priority.label(),
            t.pomodoros_done,
            t.pomodoros_est
        ));
        match t.start_min {
            Some(start_min) if opts.include_vevent => {
                let start_h = start_min / 60;
                let start_m = start_min % 60;
                let total_end = u32::from(start_min) + u32::from(t.duration_min.max(15));
                let day_carry = i64::from(total_end / 1440);
                let end_min = (total_end % 1440) as u16;
                let end_date = t.date.add_days(day_carry);
                let end_h = end_min / 60;
                let end_m = end_min % 60;

                push_ics_folded(&mut out, "BEGIN:VEVENT");
                push_ics_folded(&mut out, &format!("UID:dayplan-ev-{}@freemodos.local", t.id));
                push_ics_folded(&mut out, &format!("DTSTAMP:{dtstamp}"));
                push_ics_folded(
                    &mut out,
                    &format!("DTSTART:{}T{:02}{:02}00", t.date.format_ics_date(), start_h, start_m),
                );
                push_ics_folded(
                    &mut out,
                    &format!("DTEND:{}T{:02}{:02}00", end_date.format_ics_date(), end_h, end_m),
                );
                push_ics_folded(&mut out, &format!("SUMMARY:{summary}"));
                push_ics_folded(&mut out, &format!("PRIORITY:{}", t.priority.ics_priority()));
                push_ics_folded(&mut out, &format!("CATEGORIES:{}", t.category.label().to_ascii_uppercase()));
                push_ics_folded(
                    &mut out,
                    if t.done { "STATUS:CONFIRMED" } else { "STATUS:TENTATIVE" },
                );
                push_ics_folded(&mut out, &format!("DESCRIPTION:{desc}"));
                push_ics_folded(&mut out, "END:VEVENT");
                vevent_count += 1;
            }
            None if opts.include_vtodo => {
                push_ics_folded(&mut out, "BEGIN:VTODO");
                push_ics_folded(&mut out, &format!("UID:dayplan-td-{}@freemodos.local", t.id));
                push_ics_folded(&mut out, &format!("DTSTAMP:{dtstamp}"));
                push_ics_folded(&mut out, &format!("DUE:{}T235900", t.date.format_ics_date()));
                push_ics_folded(&mut out, &format!("SUMMARY:{summary}"));
                push_ics_folded(&mut out, &format!("PRIORITY:{}", t.priority.ics_priority()));
                push_ics_folded(&mut out, &format!("CATEGORIES:{}", t.category.label().to_ascii_uppercase()));
                push_ics_folded(
                    &mut out,
                    if t.done {
                        "STATUS:COMPLETED"
                    } else {
                        "STATUS:NEEDS-ACTION"
                    },
                );
                push_ics_folded(
                    &mut out,
                    if t.done {
                        "PERCENT-COMPLETE:100"
                    } else {
                        "PERCENT-COMPLETE:0"
                    },
                );
                push_ics_folded(&mut out, &format!("DESCRIPTION:{desc}"));
                push_ics_folded(&mut out, "END:VTODO");
                vtodo_count += 1;
            }
            _ => {}
        }
    }

    push_ics_folded(&mut out, "END:VCALENDAR");
    let stats = IcsStats {
        vevent_count,
        vtodo_count,
        byte_len: out.len(),
    };
    (out, stats)
}

#[derive(Clone, Debug)]
pub struct SavedFileInfo {
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct PlannerState {
    pub today: Date,
    pub selected_date: Date,
    pub view_year: i32,
    pub view_month: u8,
    pub tab: ViewTab,
    pub filter: TaskFilter,
    pub tasks: Vec<Task>,
    pub next_id: u32,
    pub selected_task_id: Option<u32>,
    pub task_scroll: usize,

    // Quick-add draft fields
    pub draft_title: String,
    pub draft_focused: bool,
    pub draft_time: Option<u16>,
    pub draft_priority: Priority,
    pub draft_category: Category,

    // Pomodoro focus timer
    pub pomodoro: PomodoroState,

    // ICS export state
    pub ics_options: IcsOptions,
    pub ics_scroll: usize,
    pub saved_files: Vec<SavedFileInfo>,

    // UI status, persistence dirty flag, & bounded semantic log v1
    pub status: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,
}

impl PlannerState {
    pub fn with_sample_data(today: Date) -> Self {
        let mut tasks = Vec::new();
        let mut id = 1u32;
        let mut push = |delta: i64,
                        start_min: Option<u16>,
                        duration_min: u16,
                        priority: Priority,
                        category: Category,
                        done: bool,
                        p_done: u8,
                        p_est: u8,
                        title: &str| {
            tasks.push(Task {
                id,
                date: today.add_days(delta),
                start_min,
                duration_min,
                priority,
                category,
                done,
                pomodoros_done: p_done,
                pomodoros_est: p_est,
                title: String::from(title),
            });
            id += 1;
        };

        // Rich today agenda (6 varied items: timed + checklist, mix of done/open and priorities)
        push(
            0,
            Some(9 * 60),
            45,
            Priority::High,
            Category::Work,
            true,
            1,
            1,
            "Architecture standup & sync",
        );
        push(
            0,
            Some(10 * 60 + 30),
            60,
            Priority::High,
            Category::Dev,
            false,
            2,
            3,
            "Review compositor damage patches",
        );
        push(
            0,
            Some(13 * 60 + 30),
            45,
            Priority::Medium,
            Category::Work,
            false,
            0,
            2,
            "Draft App Store release notes",
        );
        push(
            0,
            Some(15 * 60),
            60,
            Priority::High,
            Category::Dev,
            false,
            1,
            2,
            "Verify storage & .ics export",
        );
        push(
            0,
            Some(17 * 60 + 30),
            30,
            Priority::Low,
            Category::Life,
            true,
            0,
            1,
            "Evening walk & stretch routine",
        );
        push(
            0,
            None,
            30,
            Priority::Medium,
            Category::Study,
            false,
            0,
            1,
            "Read RFC 5545 folding guide",
        );

        // Nearby dates so the monthly calendar shows colorful indicator dots across the month
        push(
            1,
            Some(9 * 60 + 30),
            60,
            Priority::High,
            Category::Work,
            false,
            0,
            2,
            "Weekly sprint demo & roadmap check-in",
        );
        push(
            1,
            Some(14 * 60),
            45,
            Priority::Medium,
            Category::Dev,
            false,
            0,
            2,
            "Benchmark bare-metal boot & SHM commits",
        );
        push(
            2,
            Some(11 * 60),
            30,
            Priority::Low,
            Category::Life,
            false,
            0,
            1,
            "Refill coffee beans & tidy desk",
        );
        push(
            3,
            Some(10 * 60),
            90,
            Priority::High,
            Category::Dev,
            false,
            0,
            3,
            "Kernel VFS stress test & audit",
        );
        push(
            -1,
            Some(10 * 60),
            60,
            Priority::Medium,
            Category::Dev,
            true,
            2,
            2,
            "Finalize uitk typography spacing pass",
        );
        push(
            -2,
            None,
            30,
            Priority::Low,
            Category::Study,
            true,
            1,
            1,
            "Review Rust no_std allocator invariants",
        );
        push(
            5,
            Some(15 * 60),
            45,
            Priority::Medium,
            Category::Work,
            false,
            0,
            1,
            "Quarterly planning & archive export",
        );

        let active_id = Some(2);
        let mut st = Self {
            today,
            selected_date: today,
            view_year: today.year,
            view_month: today.month,
            tab: ViewTab::Planner,
            filter: TaskFilter::All,
            tasks,
            next_id: id,
            selected_task_id: active_id,
            task_scroll: 0,
            draft_title: String::new(),
            draft_focused: false,
            draft_time: Some(14 * 60 + 30),
            draft_priority: Priority::Medium,
            draft_category: Category::Work,
            pomodoro: PomodoroState::new(active_id),
            ics_options: IcsOptions::default(),
            ics_scroll: 0,
            saved_files: Vec::new(),
            status: String::from("Ready · Select a date, add tasks, or start a Pomodoro"),
            dirty: false,
            sem_log: SemanticLogger::new("dayplan"),
        };
        st.ensure_valid_selection();
        st
    }

    pub fn select_date(&mut self, date: Date) {
        self.selected_date = date;
        self.view_year = date.year;
        self.view_month = date.month;
        self.task_scroll = 0;
        self.ensure_valid_selection();
    }

    pub fn goto_today(&mut self) {
        self.select_date(self.today);
        self.status = format!("Jumped to Today ({})", self.today.format_header());
    }

    pub fn step_month(&mut self, delta: i32) {
        let (y, m) = add_months(self.view_year, self.view_month, delta);
        self.view_year = y;
        self.view_month = m;
        self.status = format!("Viewing {} {}", month_name(m), y);
    }

    pub fn step_day(&mut self, delta: i64) {
        let next = self.selected_date.add_days(delta);
        self.select_date(next);
        self.status = format!("Selected {}", self.selected_date.format_header());
    }

    /// Returns filtered & sorted task indices for `selected_date`.
    pub fn visible_task_indices(&self) -> Vec<usize> {
        let mut list: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                if t.date != self.selected_date {
                    return false;
                }
                match self.filter {
                    TaskFilter::All => true,
                    TaskFilter::Open => !t.done,
                    TaskFilter::High => t.priority == Priority::High,
                    TaskFilter::Done => t.done,
                }
            })
            .map(|(i, _)| i)
            .collect();

        list.sort_by_key(|&i| {
            let t = &self.tasks[i];
            (
                t.done,
                t.start_min.unwrap_or(u16::MAX),
                t.priority,
                t.id,
            )
        });
        list
    }

    /// Returns open tasks for `selected_date` (or across all dates if none open today) for Focus tab.
    pub fn focus_picker_indices(&self) -> Vec<usize> {
        let mut list: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.date == self.selected_date && !t.done)
            .map(|(i, _)| i)
            .collect();
        if list.is_empty() {
            list = self
                .tasks
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.done)
                .map(|(i, _)| i)
                .collect();
        }
        list.sort_by_key(|&i| {
            let t = &self.tasks[i];
            (t.date, t.priority, t.start_min.unwrap_or(u16::MAX), t.id)
        });
        list
    }

    /// Returns `(total, done, total_minutes)` for `date`.
    pub fn day_counts(&self, date: Date) -> (usize, usize, u32) {
        let mut total = 0usize;
        let mut done = 0usize;
        let mut mins = 0u32;
        for t in &self.tasks {
            if t.date == date {
                total += 1;
                if t.done {
                    done += 1;
                }
                mins += u32::from(t.duration_min);
            }
        }
        (total, done, mins)
    }

    /// Returns up to 3 dot tags for a calendar cell: 0=High, 1=Med, 2=Low, 3=Done.
    pub fn day_dots(&self, date: Date) -> ([u8; 3], usize) {
        let mut dots = [0u8; 3];
        let mut n = 0usize;
        let mut has_high = false;
        let mut has_med = false;
        let mut has_low = false;
        let mut has_done = false;
        for t in &self.tasks {
            if t.date != date {
                continue;
            }
            if t.done {
                has_done = true;
            } else {
                match t.priority {
                    Priority::High => has_high = true,
                    Priority::Medium => has_med = true,
                    Priority::Low => has_low = true,
                }
            }
        }
        if has_high && n < 3 {
            dots[n] = 0;
            n += 1;
        }
        if has_med && n < 3 {
            dots[n] = 1;
            n += 1;
        }
        if has_low && n < 3 {
            dots[n] = 2;
            n += 1;
        }
        if has_done && n < 3 {
            dots[n] = 3;
            n += 1;
        }
        (dots, n)
    }

    pub fn ensure_valid_selection(&mut self) {
        let vis = self.visible_task_indices();
        let max_scroll = vis.len().saturating_sub(crate::layout::TASK_VISIBLE_ROWS);
        if self.task_scroll > max_scroll {
            self.task_scroll = max_scroll;
        }
        if let Some(sel) = self.selected_task_id {
            if vis.iter().any(|&i| self.tasks[i].id == sel) {
                return;
            }
        }
        self.selected_task_id = vis.first().map(|&i| self.tasks[i].id);
        self.task_scroll = 0;
    }

    pub fn ensure_selection_visible(&mut self, visible_rows: usize) {
        let vis = self.visible_task_indices();
        if let Some(sel) = self.selected_task_id {
            if let Some(pos) = vis.iter().position(|&i| self.tasks[i].id == sel) {
                if pos < self.task_scroll {
                    self.task_scroll = pos;
                } else if visible_rows > 0 && pos >= self.task_scroll + visible_rows {
                    self.task_scroll = pos + 1 - visible_rows;
                }
            }
        }
        let max_scroll = vis.len().saturating_sub(visible_rows);
        if self.task_scroll > max_scroll {
            self.task_scroll = max_scroll;
        }
    }

    pub fn selected_task(&self) -> Option<&Task> {
        let id = self.selected_task_id?;
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn active_focus_task(&self) -> Option<&Task> {
        let id = self.pomodoro.active_task_id?;
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn active_focus_title(&self) -> &str {
        self.active_focus_task()
            .map(|t| t.title.as_str())
            .unwrap_or("Unlinked focus session")
    }

    pub fn add_draft_task(&mut self) -> bool {
        if self.tasks.len() >= MAX_TASKS {
            self.status = String::from("Task limit reached (256 tasks)");
            return false;
        }
        let (parsed_time, title) = parse_quick_add(&self.draft_title);
        if title.is_empty() {
            self.status = String::from("Type a task title before adding");
            return false;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let start_min = parsed_time.or(self.draft_time);
        let task = Task {
            id,
            date: self.selected_date,
            start_min,
            duration_min: 45,
            priority: self.draft_priority,
            category: self.draft_category,
            done: false,
            pomodoros_done: 0,
            pomodoros_est: 2,
            title: title.clone(),
        };
        let need_reset_filter = match self.filter {
            TaskFilter::Done => true,
            TaskFilter::High => task.priority != Priority::High,
            _ => false,
        };
        self.tasks.push(task);
        if need_reset_filter {
            self.filter = TaskFilter::All;
        }
        self.draft_title.clear();
        self.selected_task_id = Some(id);
        self.ensure_selection_visible(crate::layout::TASK_VISIBLE_ROWS);
        if self.pomodoro.active_task_id.is_none() {
            self.pomodoro.active_task_id = Some(id);
        }
        self.dirty = true;
        self.status = format!("Added task: {}", truncate_chars(&title, 42));
        true
    }

    pub fn toggle_task_done(&mut self, task_id: u32) -> bool {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
            return false;
        };
        t.done = !t.done;
        let done = t.done;
        let title = truncate_chars(&t.title, 36);
        self.dirty = true;
        self.ensure_valid_selection();
        self.ensure_selection_visible(crate::layout::TASK_VISIBLE_ROWS);
        self.status = if done {
            format!("Completed: {title}")
        } else {
            format!("Reopened: {title}")
        };
        true
    }

    pub fn cycle_task_priority(&mut self, task_id: u32) -> bool {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
            return false;
        };
        t.priority = t.priority.next();
        let label = t.priority.label();
        self.dirty = true;
        self.ensure_valid_selection();
        self.ensure_selection_visible(crate::layout::TASK_VISIBLE_ROWS);
        self.status = format!("Priority set to {label}");
        true
    }

    pub fn cycle_task_category(&mut self, task_id: u32) -> bool {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
            return false;
        };
        t.category = t.category.next();
        self.dirty = true;
        self.status = format!("Tag set to {}", t.category.label());
        true
    }

    pub fn cycle_task_time(&mut self, task_id: u32) -> bool {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
            return false;
        };
        t.start_min = next_time_slot(t.start_min);
        let slot = t.format_time_slot();
        self.dirty = true;
        self.status = format!("Time slot set to {slot}");
        true
    }

    pub fn adjust_task_duration(&mut self, task_id: u32, delta_min: i16) -> bool {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
            return false;
        };
        let next = (i32::from(t.duration_min) + i32::from(delta_min)).clamp(15, 360) as u16;
        t.duration_min = next;
        self.dirty = true;
        self.status = format!("Duration set to {next}m");
        true
    }

    pub fn reschedule_task_next_day(&mut self, task_id: u32) -> bool {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == task_id) else {
            return false;
        };
        t.date = t.date.add_days(1);
        let target = t.date.format_iso();
        self.dirty = true;
        self.ensure_valid_selection();
        self.status = format!("Rescheduled task to {target}");
        true
    }

    pub fn delete_task(&mut self, task_id: u32) -> bool {
        let Some(pos) = self.tasks.iter().position(|t| t.id == task_id) else {
            return false;
        };
        let removed = self.tasks.remove(pos);
        if self.pomodoro.active_task_id == Some(task_id) {
            self.pomodoro.active_task_id = self.tasks.iter().find(|t| !t.done).map(|t| t.id);
        }
        self.dirty = true;
        self.ensure_valid_selection();
        self.status = format!("Removed: {}", truncate_chars(&removed.title, 36));
        true
    }

    pub fn focus_task(&mut self, task_id: u32, switch_tab: bool) {
        if let Some(t) = self.tasks.iter().find(|t| t.id == task_id) {
            self.pomodoro.active_task_id = Some(task_id);
            let title = truncate_chars(&t.title, 36);
            if switch_tab {
                self.tab = ViewTab::Focus;
                self.draft_focused = false;
            }
            self.status = format!("Linked focus timer to: {title}");
        }
    }

    pub fn log_manual_pomodoro(&mut self) {
        let title = self.active_focus_title().to_string();
        if let Some(id) = self.pomodoro.active_task_id {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.pomodoros_done = t.pomodoros_done.saturating_add(1);
            }
        }
        let mins = self.pomodoro.focus_min;
        self.pomodoro.completed_today = self.pomodoro.completed_today.saturating_add(1);
        self.pomodoro.focus_minutes_today = self
            .pomodoro
            .focus_minutes_today
            .saturating_add(u32::from(mins));
        self.pomodoro.cycle_count = (self.pomodoro.cycle_count % 4) + 1;
        self.pomodoro.log.insert(
            0,
            SessionEntry {
                task_title: truncate_chars(&title, 44),
                minutes: mins,
            },
        );
        if self.pomodoro.log.len() > 16 {
            self.pomodoro.log.truncate(16);
        }
        self.dirty = true;
        self.status = format!("Logged +1 Pomodoro ({mins}m) for {}", truncate_chars(&title, 28));
    }

    pub fn tick_pomodoro_ns(&mut self, delta_ns: u64) -> bool {
        let title = self.active_focus_title().to_string();
        let (changed, finished_mins) = self.pomodoro.tick_ns(delta_ns, &title);
        if let Some(mins) = finished_mins {
            if let Some(id) = self.pomodoro.active_task_id {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                    t.pomodoros_done = t.pomodoros_done.saturating_add(1);
                }
            }
            self.dirty = true;
            self.status = format!(
                "Pomodoro complete ({mins}m)! Next: {}",
                self.pomodoro.phase.label()
            );
        }
        changed
    }

    pub fn select_task_offset(&mut self, delta: isize, visible_rows: usize) {
        let vis = self.visible_task_indices();
        if vis.is_empty() {
            self.selected_task_id = None;
            return;
        }
        let cur = self
            .selected_task_id
            .and_then(|id| vis.iter().position(|&i| self.tasks[i].id == id))
            .unwrap_or(0);
        let next = (cur as isize + delta).clamp(0, (vis.len() - 1) as isize) as usize;
        let task = &self.tasks[vis[next]];
        let id = task.id;
        let title = truncate_chars(&task.title, 40);
        self.selected_task_id = Some(id);
        if next < self.task_scroll {
            self.task_scroll = next;
        } else if visible_rows > 0 && next >= self.task_scroll + visible_rows {
            self.task_scroll = next + 1 - visible_rows;
        }
        self.status = format!("Selected: {title}");
    }

    pub fn select_focus_picker_offset(&mut self, delta: isize) -> bool {
        let picker = self.focus_picker_indices();
        let count = picker.len().min(crate::layout::FOCUS_PICKER_ROWS);
        if count == 0 {
            return false;
        }
        let cur = self
            .pomodoro
            .active_task_id
            .and_then(|id| picker[..count].iter().position(|&i| self.tasks[i].id == id))
            .unwrap_or(0);
        let next = (cur as isize + delta).clamp(0, (count - 1) as isize) as usize;
        let id = self.tasks[picker[next]].id;
        self.focus_task(id, false);
        true
    }

    pub fn scroll_tasks(&mut self, delta: isize, visible_rows: usize) {
        let total = self.visible_task_indices().len();
        let max_scroll = total.saturating_sub(visible_rows);
        let next = (self.task_scroll as isize + delta).clamp(0, max_scroll as isize) as usize;
        self.task_scroll = next;
    }

    pub fn ics_line_count(&self) -> usize {
        let (ics, _) = self.build_ics();
        ics.split("\r\n").filter(|l| !l.is_empty()).count()
    }

    pub fn build_ics(&self) -> (String, IcsStats) {
        generate_ics(
            &self.tasks,
            self.view_year,
            self.view_month,
            self.selected_date,
            self.today,
            self.ics_options,
        )
    }

    pub fn serialize(&self) -> String {
        let mut out = String::with_capacity(1024);
        out.push_str("DAYPLAN_V1\n");
        out.push_str(&format!(
            "POMO|{}|{}|{}|{}|{}|{}|{}|{}\n",
            self.pomodoro.preset.code(),
            self.pomodoro.focus_min,
            self.pomodoro.short_min,
            self.pomodoro.long_min,
            self.today.format_iso(),
            self.pomodoro.completed_today,
            self.pomodoro.focus_minutes_today,
            self.pomodoro.active_task_id.unwrap_or(0),
        ));
        for t in &self.tasks {
            let start = match t.start_min {
                Some(m) => format!("{m}"),
                None => String::from("-"),
            };
            let title = escape_field(&t.title);
            out.push_str(&format!(
                "TASK|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                t.id,
                t.date.format_iso(),
                start,
                t.duration_min,
                t.priority.code(),
                t.category.label(),
                if t.done { 1 } else { 0 },
                t.pomodoros_done,
                t.pomodoros_est,
                title,
            ));
        }
        out
    }

    pub fn deserialize(raw: &str, today: Date) -> Option<Self> {
        let mut lines = raw.lines();
        if lines.next()?.trim() != "DAYPLAN_V1" {
            return None;
        }
        let mut tasks = Vec::new();
        let mut max_id = 0u32;
        let mut pomo = PomodoroState::new(None);
        pomo.completed_today = 0;
        pomo.focus_minutes_today = 0;
        pomo.cycle_count = 0;
        pomo.log.clear();

        for line in lines {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.splitn(11, '|').collect();
            match cols.first().copied() {
                Some("POMO") if cols.len() >= 9 => {
                    let preset = cols[1].parse::<u8>().map(PomodoroPreset::from_code).unwrap_or(PomodoroPreset::Classic);
                    pomo.preset = preset;
                    pomo.focus_min = cols[2].parse::<u16>().unwrap_or(25).clamp(1, 90);
                    pomo.short_min = cols[3].parse::<u16>().unwrap_or(5).clamp(1, 60);
                    pomo.long_min = cols[4].parse::<u16>().unwrap_or(15).clamp(1, 60);
                    pomo.remaining_secs = u32::from(pomo.focus_min) * 60;
                    let saved_day = Date::parse_iso(cols[5]);
                    if saved_day == Some(today) {
                        pomo.completed_today = cols[6].parse::<u32>().unwrap_or(0).min(99);
                        pomo.focus_minutes_today = cols[7].parse::<u32>().unwrap_or(0).min(1440);
                        pomo.cycle_count = (pomo.completed_today % 4) as u8;
                    }
                    let aid = cols[8].parse::<u32>().unwrap_or(0);
                    pomo.active_task_id = if aid > 0 { Some(aid) } else { None };
                }
                Some("TASK") if cols.len() >= 11 => {
                    if tasks.len() >= MAX_TASKS {
                        continue;
                    }
                    let Some(id) = cols[1].parse::<u32>().ok().filter(|&v| v > 0) else {
                        continue;
                    };
                    let Some(date) = Date::parse_iso(cols[2]) else {
                        continue;
                    };
                    let start_min = if cols[3] == "-" {
                        None
                    } else {
                        cols[3].parse::<u16>().ok().filter(|&m| m < 1440)
                    };
                    let duration_min = cols[4].parse::<u16>().unwrap_or(45).clamp(15, 360);
                    let priority = Priority::from_code(cols[5]);
                    let category = Category::from_str(cols[6]);
                    let done = cols[7] == "1";
                    let pomodoros_done = cols[8].parse::<u8>().unwrap_or(0).min(99);
                    let pomodoros_est = cols[9].parse::<u8>().unwrap_or(1).clamp(1, 20);
                    let title = truncate_chars(&unescape_field(cols[10]), MAX_TITLE_LEN);
                    if title.is_empty() {
                        continue;
                    }
                    max_id = max_id.max(id);
                    tasks.push(Task {
                        id,
                        date,
                        start_min,
                        duration_min,
                        priority,
                        category,
                        done,
                        pomodoros_done,
                        pomodoros_est,
                        title,
                    });
                }
                _ => {}
            }
        }

        if tasks.is_empty() {
            return None;
        }
        if let Some(aid) = pomo.active_task_id {
            if !tasks.iter().any(|t| t.id == aid) {
                pomo.active_task_id = tasks.iter().find(|t| !t.done).map(|t| t.id);
            }
        } else {
            pomo.active_task_id = tasks.iter().find(|t| !t.done).map(|t| t.id);
        }

        let mut st = Self {
            today,
            selected_date: today,
            view_year: today.year,
            view_month: today.month,
            tab: ViewTab::Planner,
            filter: TaskFilter::All,
            tasks,
            next_id: max_id.saturating_add(1),
            selected_task_id: None,
            task_scroll: 0,
            draft_title: String::new(),
            draft_focused: false,
            draft_time: Some(14 * 60 + 30),
            draft_priority: Priority::Medium,
            draft_category: Category::Work,
            pomodoro: pomo,
            ics_options: IcsOptions::default(),
            ics_scroll: 0,
            saved_files: Vec::new(),
            status: String::from("Loaded saved schedule from /home/.appdata/dayplan/planner.txt"),
            dirty: false,
            sem_log: SemanticLogger::new("dayplan"),
        };
        st.ensure_valid_selection();
        Some(st)
    }
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\p"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('p') => out.push('|'),
                Some('n') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_leap_year_and_weekday_accuracy() {
        assert!(is_leap_year(2000));
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(1900));
        assert!(!is_leap_year(2026));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(Date::new(2026, 2, 29), None);
        assert!(Date::new(2024, 2, 29).is_some());

        // Known historical/calendar weekdays:
        // 1970-01-01 = Thursday (4), 2024-02-29 = Thursday (4), 2026-12-25 = Friday (5)
        assert_eq!(Date::new(1970, 1, 1).unwrap().weekday(), 4);
        assert_eq!(Date::new(2024, 2, 29).unwrap().weekday(), 4);
        assert_eq!(Date::new(2026, 12, 25).unwrap().weekday(), 5);
        assert_eq!(Date::new(2026, 12, 27).unwrap().weekday(), 0); // Sunday
    }

    #[test]
    fn calendar_date_roundtrip_and_month_grid() {
        let base = Date::new(2026, 12, 25).unwrap();
        for delta in -800..=800 {
            let d = base.add_days(delta);
            assert_eq!(Date::from_days(d.to_days()), d);
        }
        let grid = month_grid(2026, 12);
        // Dec 1, 2026 is Tuesday (2), so grid[0] is Sunday Nov 29, 2026
        assert_eq!(grid[0].date, Date::new(2026, 11, 29).unwrap());
        assert!(!grid[0].in_month);
        assert_eq!(grid[2].date, Date::new(2026, 12, 1).unwrap());
        assert!(grid[2].in_month);
        assert_eq!(grid[32].date, Date::new(2026, 12, 31).unwrap());
        assert!(grid[32].in_month);
        assert_eq!(grid[33].date, Date::new(2027, 1, 1).unwrap());
        assert!(!grid[33].in_month);
        assert_eq!(add_months(2026, 12, 1), (2027, 1));
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
    }

    #[test]
    fn quick_add_parses_hhmm_prefix_and_adds_sorted_task() {
        assert_eq!(
            parse_quick_add("14:30 Ship release"),
            (Some(14 * 60 + 30), String::from("Ship release"))
        );
        assert_eq!(
            parse_quick_add("25:99 Invalid time stays title"),
            (None, String::from("25:99 Invalid time stays title"))
        );
        assert_eq!(
            parse_quick_add("  Buy groceries  "),
            (None, String::from("Buy groceries"))
        );

        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        let before = st.tasks.len();
        st.draft_title = String::from("08:15 Morning coffee & triage");
        st.draft_priority = Priority::High;
        assert!(st.add_draft_task());
        assert_eq!(st.tasks.len(), before + 1);
        let vis = st.visible_task_indices();
        // Should sort first among open items because 08:15 is earliest!
        assert_eq!(st.tasks[vis[0]].title, "Morning coffee & triage");
        assert_eq!(st.tasks[vis[0]].start_min, Some(8 * 60 + 15));
    }

    #[test]
    fn task_filtering_toggling_rescheduling_and_deleting() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        let (total, done_before, _) = st.day_counts(DEFAULT_TODAY);
        assert_eq!(total, 6);
        assert_eq!(done_before, 2);

        st.filter = TaskFilter::High;
        let highs = st.visible_task_indices();
        assert!(highs.iter().all(|&i| st.tasks[i].priority == Priority::High));

        st.filter = TaskFilter::All;
        let first_open_id = st.tasks[st.visible_task_indices()[0]].id;
        assert!(st.toggle_task_done(first_open_id));
        assert_eq!(st.day_counts(DEFAULT_TODAY).1, done_before + 1);

        assert!(st.reschedule_task_next_day(first_open_id));
        assert_eq!(st.day_counts(DEFAULT_TODAY).0, total - 1);
        assert_eq!(st.tasks.iter().find(|t| t.id == first_open_id).unwrap().date, DEFAULT_TODAY.add_days(1));

        assert!(st.delete_task(first_open_id));
        assert!(st.tasks.iter().all(|t| t.id != first_open_id));
    }

    #[test]
    fn pomodoro_countdown_transitions_and_logs_focus_minutes() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        st.pomodoro.apply_preset(PomodoroPreset::Sprint);
        assert_eq!(st.pomodoro.focus_min, 15);
        st.pomodoro.remaining_secs = 3;
        st.pomodoro.cycle_count = 3; // Next completion triggers LongBreak!
        let before_done = st.pomodoro.completed_today;
        let active_id = st.pomodoro.active_task_id.unwrap();
        let before_task_poms = st.tasks.iter().find(|t| t.id == active_id).unwrap().pomodoros_done;

        st.pomodoro.toggle_run();
        assert!(st.pomodoro.running);
        assert!(!st.tick_pomodoro_ns(500_000_000)); // 0.5s -> still 3s
        assert!(st.tick_pomodoro_ns(600_000_000));  // 1.1s -> 2s left
        assert_eq!(st.pomodoro.remaining_secs, 2);
        assert!(st.tick_pomodoro_ns(2_000_000_000)); // hits 0 -> completes!
        assert!(!st.pomodoro.running);
        assert_eq!(st.pomodoro.phase, PomodoroPhase::LongBreak);
        assert_eq!(st.pomodoro.completed_today, before_done + 1);
        let after_task_poms = st.tasks.iter().find(|t| t.id == active_id).unwrap().pomodoros_done;
        assert_eq!(after_task_poms, before_task_poms + 1);
    }

    #[test]
    fn rfc5545_ics_export_escaping_folding_and_midnight_rollover() {
        let tasks = vec![
            Task {
                id: 42,
                date: Date::new(2026, 12, 31).unwrap(),
                start_min: Some(23 * 60 + 30),
                duration_min: 60, // crosses midnight into 2027-01-01 00:30!
                priority: Priority::High,
                category: Category::Work,
                done: false,
                pomodoros_done: 1,
                pomodoros_est: 2,
                title: String::from("Sync, review; deploy\\verify with a very long RFC 5545 folding summary line"),
            },
            Task {
                id: 43,
                date: Date::new(2026, 12, 31).unwrap(),
                start_min: None,
                duration_min: 30,
                priority: Priority::Low,
                category: Category::Study,
                done: true,
                pomodoros_done: 1,
                pomodoros_est: 1,
                title: String::from("Archive notes"),
            },
        ];
        let (ics, stats) = generate_ics(
            &tasks,
            2026,
            12,
            Date::new(2026, 12, 31).unwrap(),
            DEFAULT_TODAY,
            IcsOptions::default(),
        );
        assert_eq!(stats.vevent_count, 1);
        assert_eq!(stats.vtodo_count, 1);
        assert!(ics.contains("BEGIN:VCALENDAR\r\n"));
        assert!(ics.contains("DTSTART:20261231T233000\r\n"));
        assert!(ics.contains("DTEND:20270101T003000\r\n"));
        assert!(ics.contains("Sync\\, review\\; deploy\\\\verify"));
        assert!(ics.contains("BEGIN:VTODO\r\n"));
        assert!(ics.contains("STATUS:COMPLETED\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));

        // Verify every folded line is <= 75 bytes (excluding CRLF).
        for line in ics.split("\r\n") {
            assert!(line.len() <= 75, "ICS line exceeded 75 octets: {}", line);
        }
    }

    #[test]
    fn persistence_round_trip_and_corrupt_input_resilience() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        st.draft_title = String::from("11:15 Pipe|Backslash\\Test");
        assert!(st.add_draft_task());
        st.pomodoro.apply_preset(PomodoroPreset::Deep);
        st.pomodoro.completed_today = 5;
        st.pomodoro.focus_minutes_today = 250;

        let serialized = st.serialize();
        let restored = PlannerState::deserialize(&serialized, DEFAULT_TODAY).expect("valid reload");
        assert_eq!(restored.tasks.len(), st.tasks.len());
        assert_eq!(restored.pomodoro.preset, PomodoroPreset::Deep);
        assert_eq!(restored.pomodoro.completed_today, 5);
        assert!(restored
            .tasks
            .iter()
            .any(|t| t.title == "Pipe|Backslash\\Test" && t.start_min == Some(11 * 60 + 15)));

        // Corrupt / malformed data returns None cleanly and never panics
        assert!(PlannerState::deserialize("", DEFAULT_TODAY).is_none());
        assert!(PlannerState::deserialize("GARBAGE\nTASK|x|y", DEFAULT_TODAY).is_none());
        let partial = "DAYPLAN_V1\nTASK|bad|2026-99-99|-|-|-|-|-|-|-|x\nTASK|7|2026-12-25|540|30|H|Dev|0|1|2|Recovered\n";
        let recovered = PlannerState::deserialize(partial, DEFAULT_TODAY).expect("recovers valid line");
        assert_eq!(recovered.tasks.len(), 1);
        assert_eq!(recovered.tasks[0].title, "Recovered");
    }

    #[test]
    fn ics_scopes_and_component_filters_work_correctly() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        st.ics_options = IcsOptions {
            scope: IcsScope::SelectedDay,
            include_vevent: true,
            include_vtodo: false,
            include_completed: false,
        };
        let (ics, stats) = st.build_ics();
        // Today has 6 items: 2 done, 1 open untimed VTODO, 3 open timed VEVENTs
        assert_eq!(stats.vevent_count, 3);
        assert_eq!(stats.vtodo_count, 0);
        assert!(!ics.contains("BEGIN:VTODO"));

        st.ics_options.include_vtodo = true;
        let (_, stats2) = st.build_ics();
        assert_eq!(stats2.vevent_count, 3);
        assert_eq!(stats2.vtodo_count, 1);
    }

    #[test]
    fn task_edits_and_day_dots_update_cleanly() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        let (dots, count) = st.day_dots(DEFAULT_TODAY);
        assert_eq!(count, 3);
        assert_eq!(dots[0], 0); // High open
        assert_eq!(dots[1], 1); // Med open

        let id = st.selected_task_id.unwrap();
        let orig_dur = st.selected_task().unwrap().duration_min;
        assert!(st.adjust_task_duration(id, 15));
        assert_eq!(st.selected_task().unwrap().duration_min, orig_dur + 15);
        assert!(st.cycle_task_priority(id));
        assert!(st.cycle_task_category(id));
        assert!(st.cycle_task_time(id));

        let before_poms = st.pomodoro.completed_today;
        st.log_manual_pomodoro();
        assert_eq!(st.pomodoro.completed_today, before_poms + 1);
    }

    #[test]
    fn rtc_validation_and_timer_clamping() {
        assert_eq!(Date::from_rtc_or_default(1999, 1, 1), DEFAULT_TODAY);
        assert_eq!(Date::from_rtc_or_default(2026, 2, 30), DEFAULT_TODAY);
        assert_eq!(
            Date::from_rtc_or_default(2026, 7, 14),
            Date::new(2026, 7, 14).unwrap()
        );

        let mut pomo = PomodoroState::new(None);
        pomo.adjust_current_minutes(-100);
        assert_eq!(pomo.focus_min, 1);
        pomo.adjust_current_minutes(200);
        assert_eq!(pomo.focus_min, 90);
        assert_eq!(pomo.format_mmss(), "90:00");
        pomo.skip_phase();
        assert_eq!(pomo.phase, PomodoroPhase::ShortBreak);
    }
}
