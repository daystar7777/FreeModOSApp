//! FocusTimer core state engine: Pomodoro countdown, multi-project tracking,
//! 12-week (84-day) focus heatmap analytics, streaks, session history, and 16-level Undo/Redo.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};

use crate::layout::VISIBLE_SESSION_ROWS;
use crate::model::{
    build_showcase_data, date_for_day, format_hours_mins, format_mmss, heatmap_level,
    weekday_name, DayArchive, FocusField, SessionEntry, TimerMode, UndoSnapshot, HEATMAP_DAYS,
    HEATMAP_WEEKS, MAX_DAILY_GOAL, MAX_DURATION_SECS, MAX_UNDO, MIN_DAILY_GOAL, MIN_DURATION_SECS,
    PROJECTS, PROJECT_COUNT, TODAY_IDX,
};

/// Monotonic millisecond timestamp usable on both bare-metal FreeModOS and host tests.
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use core::sync::atomic::{AtomicU64, Ordering};
        static HOST_MS: AtomicU64 = AtomicU64::new(1000);
        HOST_MS.fetch_add(17, Ordering::Relaxed)
    }
}

/// Default paths for FocusTimer exports and persistence.
pub const CSV_EXPORT_PATH: &str = "/home/timesheet.csv";
pub const MD_EXPORT_PATH: &str = "/home/focus_report.md";
pub const PDF_EXPORT_PATH: &str = "/home/focus_report.pdf";
pub const HISTORY_JSON_PATH: &str = "/home/.appdata/focustimer/history.json";

/// Complete FocusTimer application document (heap-boxed inside `App` on bare-metal).
pub struct FocusDoc {
    pub mode: TimerMode,
    pub duration_secs: u32,
    pub remaining_secs: u32,
    pub running: bool,
    pub active_project: usize,
    pub daily_goal: u32,
    pub task_note: String,
    pub focus: FocusField,
    pub archive_days: Vec<DayArchive>,
    pub sessions: Vec<SessionEntry>,
    pub next_session_id: u32,
    pub selected_day: usize,
    pub selected_session_id: Option<u32>,
    pub session_scroll: usize,
    pub undo_stack: Vec<UndoSnapshot>,
    pub redo_stack: Vec<UndoSnapshot>,
    pub sem_log: SemanticLogger,
    pub status: String,
    pub dirty: bool,
}

impl FocusDoc {
    /// Initialize FocusTimer **PAUSED** on the rich preloaded focus showcase:
    /// - Pomodoro Focus ring at `18:20 / 25:00`
    /// - Active project `FreeModOS Core`
    /// - Daily goal `4 / 6 sessions`
    /// - 12-week emerald focus heatmap with exact 9-day current streak & 12-day best streak
    pub fn new() -> Self {
        let (archive_days, sessions, next_session_id) = build_showcase_data();
        let mut sem_log = SemanticLogger::new("focustimer");
        sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "focustimer",
            "18:20/25:00 paused showcase",
        );
        Self {
            mode: TimerMode::Focus,
            duration_secs: TimerMode::Focus.default_secs(), // 25:00 (1500s)
            remaining_secs: 18 * 60 + 20,                  // 18:20 (1100s)
            running: false,
            active_project: 0, // FreeModOS Core
            daily_goal: 6,
            task_note: String::from("Ring renderer & IPC frame pacing"),
            focus: FocusField::None,
            archive_days,
            sessions,
            next_session_id,
            selected_day: TODAY_IDX,
            selected_session_id: None,
            session_scroll: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            sem_log,
            status: String::from("Ready (Paused) — Space: Start, Enter: Complete & Log"),
            dirty: false,
        }
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        let (archive_days, sessions, next_session_id) = build_showcase_data();
        self.mode = TimerMode::Focus;
        self.duration_secs = TimerMode::Focus.default_secs();
        self.remaining_secs = 18 * 60 + 20;
        self.running = false;
        self.active_project = 0;
        self.daily_goal = 6;
        self.task_note = String::from("Ring renderer & IPC frame pacing");
        self.focus = FocusField::None;
        self.archive_days = archive_days;
        self.sessions = sessions;
        self.next_session_id = next_session_id;
        self.selected_day = TODAY_IDX;
        self.selected_session_id = None;
        self.session_scroll = 0;
        self.dirty = false;
        self.status = String::from("Reloaded preloaded 12-week focus showcase (18:20 / 25:00)");
    }

    fn snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            mode: self.mode,
            duration_secs: self.duration_secs,
            remaining_secs: self.remaining_secs,
            active_project: self.active_project,
            daily_goal: self.daily_goal,
            task_note: self.task_note.clone(),
            archive_days: self.archive_days.clone(),
            sessions: self.sessions.clone(),
            next_session_id: self.next_session_id,
        }
    }

    fn restore_snapshot(&mut self, snap: UndoSnapshot) {
        self.mode = snap.mode;
        self.duration_secs = snap.duration_secs;
        self.remaining_secs = snap.remaining_secs;
        self.running = false;
        self.active_project = snap.active_project.min(PROJECT_COUNT - 1);
        self.daily_goal = snap.daily_goal.clamp(MIN_DAILY_GOAL, MAX_DAILY_GOAL);
        self.task_note = snap.task_note;
        self.archive_days = snap.archive_days;
        self.sessions = snap.sessions;
        self.next_session_id = snap.next_session_id;
        self.selected_session_id = None;
        self.clamp_session_scroll();
        self.dirty = true;
    }

    pub fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore_snapshot(snap);
        self.status = format!("Undo ({} remaining)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore_snapshot(snap);
        self.status = format!("Redo ({} remaining)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Pomodoro Timer Controls
    // ========================================================================

    pub fn set_mode(&mut self, mode: TimerMode) {
        self.mode = mode;
        self.duration_secs = mode.default_secs();
        self.remaining_secs = mode.default_secs();
        self.running = false;
        self.focus = FocusField::None;
        self.status = format!(
            "Mode: {} ({})",
            mode.label(),
            format_mmss(self.duration_secs)
        );
    }

    pub fn adjust_duration_minutes(&mut self, delta_min: i32) {
        let delta_secs = delta_min * 60;
        let new_dur = (self.duration_secs as i32 + delta_secs)
            .clamp(MIN_DURATION_SECS as i32, MAX_DURATION_SECS as i32) as u32;
        if new_dur == self.duration_secs {
            self.status = format!(
                "Duration already at limit ({})",
                format_mmss(self.duration_secs)
            );
            return;
        }
        if self.remaining_secs == self.duration_secs {
            self.duration_secs = new_dur;
            self.remaining_secs = new_dur;
        } else {
            self.duration_secs = new_dur;
            self.remaining_secs = (self.remaining_secs as i32 + delta_secs)
                .clamp(60, new_dur as i32) as u32;
        }
        self.status = format!(
            "Timer duration: {} (remaining {})",
            format_mmss(self.duration_secs),
            format_mmss(self.remaining_secs)
        );
    }

    pub fn toggle_running(&mut self) {
        self.focus = FocusField::None;
        if self.running {
            self.running = false;
            self.status = format!(
                "Paused {} at {}",
                self.mode.label(),
                format_mmss(self.remaining_secs)
            );
        } else {
            if self.remaining_secs == 0 {
                self.remaining_secs = self.duration_secs;
            }
            self.running = true;
            self.status = format!(
                "Running {} — {}",
                self.mode.label(),
                PROJECTS[self.active_project].name
            );
        }
    }

    pub fn reset_timer(&mut self) {
        self.running = false;
        self.remaining_secs = self.duration_secs;
        self.focus = FocusField::None;
        self.status = format!(
            "Reset {} to {}",
            self.mode.label(),
            format_mmss(self.duration_secs)
        );
    }

    pub fn set_running(&mut self, run: bool) {
        self.focus = FocusField::None;
        if run {
            if self.remaining_secs == 0 {
                self.remaining_secs = self.duration_secs;
            }
            self.running = true;
            self.status = format!(
                "Running {} — {}",
                self.mode.label(),
                PROJECTS[self.active_project].name
            );
        } else {
            self.running = false;
            self.status = format!(
                "Paused {} at {}",
                self.mode.label(),
                format_mmss(self.remaining_secs)
            );
        }
    }

    /// Skip current Pomodoro phase cleanly (Focus/DeepWork -> Break, Break -> Focus).
    pub fn skip_phase(&mut self) {
        let next = match self.mode {
            TimerMode::Focus | TimerMode::DeepWork => {
                let done = self.today_focus_sessions();
                if done > 0 && done % 4 == 0 {
                    TimerMode::LongBreak
                } else {
                    TimerMode::ShortBreak
                }
            }
            TimerMode::ShortBreak | TimerMode::LongBreak => TimerMode::Focus,
        };
        self.set_mode(next);
        self.status = format!(
            "Skipped to {} ({})",
            next.label(),
            format_mmss(self.duration_secs)
        );
        self.sem_log
            .log_state(now_ms(), "timer.skip", next.id_str(), &format_mmss(self.duration_secs));
    }

    pub fn set_duration_minutes(&mut self, mins: u32) {
        let clamped_secs = (mins * 60).clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);
        let delta_min = (clamped_secs as i32 - self.duration_secs as i32) / 60;
        if delta_min != 0 {
            self.adjust_duration_minutes(delta_min);
        } else {
            self.status = format!(
                "Timer duration: {} (remaining {})",
                format_mmss(self.duration_secs),
                format_mmss(self.remaining_secs)
            );
        }
    }

    pub fn set_daily_goal(&mut self, goal: u32) {
        let clamped = goal.clamp(MIN_DAILY_GOAL, MAX_DAILY_GOAL);
        let delta = clamped as i32 - self.daily_goal as i32;
        if delta != 0 {
            self.adjust_daily_goal(delta);
        } else {
            self.status = format!(
                "Daily goal set to {} sessions ({}/{})",
                self.daily_goal,
                self.today_focus_sessions(),
                self.daily_goal
            );
        }
    }

    pub fn scroll_sessions_arg(&mut self, arg: &str) -> bool {
        let s = arg.trim();
        let max_scroll = self.sessions.len().saturating_sub(VISIBLE_SESSION_ROWS);
        if s.eq_ignore_ascii_case("up") {
            self.scroll_sessions(-1);
            return true;
        }
        if s.eq_ignore_ascii_case("down") {
            self.scroll_sessions(1);
            return true;
        }
        if s.eq_ignore_ascii_case("page_up") {
            self.scroll_sessions(-(VISIBLE_SESSION_ROWS as i32));
            return true;
        }
        if s.eq_ignore_ascii_case("page_down") {
            self.scroll_sessions(VISIBLE_SESSION_ROWS as i32);
            return true;
        }
        if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            self.session_scroll = 0;
            self.scroll_sessions(0);
            return true;
        }
        if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            self.session_scroll = max_scroll;
            self.scroll_sessions(0);
            return true;
        }
        if let Some(next) = app_semantic::parse_adjust_delta(
            s,
            self.session_scroll as i32,
            1,
            0,
            max_scroll as i32,
        ) {
            self.session_scroll = next as usize;
            self.scroll_sessions(0);
            return true;
        }
        false
    }

    /// Advance the active Pomodoro countdown by 1 second (called only while `running == true`).
    /// Returns `true` if visible state changed. Auto-completes and logs when reaching `00:00`.
    pub fn tick_second(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if self.remaining_secs > 1 {
            self.remaining_secs -= 1;
            true
        } else {
            self.remaining_secs = 0;
            self.complete_and_log();
            true
        }
    }

    fn next_today_time_hm(&self) -> String {
        let mut last_min = 9 * 60 + 10; // 09:10 fallback
        for s in &self.sessions {
            if s.day_idx == TODAY_IDX {
                if let Some((h, m)) = parse_hm(&s.time_hm) {
                    last_min = h * 60 + m + s.duration_min.max(5);
                }
            }
        }
        let wrapped = last_min % (24 * 60);
        format!("{:02}:{:02}", wrapped / 60, wrapped % 60)
    }

    fn effective_task_note(&self) -> String {
        let t = self.task_note.trim();
        if t.is_empty() {
            String::from(PROJECTS[self.active_project].name)
        } else {
            String::from(t)
        }
    }

    /// Immediately complete the current Pomodoro session, log it to the active project,
    /// update the 12-week heatmap & daily goal, and reset the timer paused.
    pub fn complete_and_log(&mut self) {
        self.push_undo();
        let mins = (self.duration_secs / 60).max(1);
        let time_hm = self.next_today_time_hm();
        let task = self.effective_task_note();
        let id = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1);
        let logged_mode = self.mode;
        let proj = self.active_project;

        self.sessions.push(SessionEntry {
            id,
            day_idx: TODAY_IDX,
            time_hm,
            project_idx: proj,
            task,
            duration_min: mins,
            mode: logged_mode,
        });

        self.running = false;
        self.remaining_secs = self.duration_secs;
        self.selected_day = TODAY_IDX;
        self.selected_session_id = Some(id);
        self.session_scroll = 0;
        self.dirty = true;

        if logged_mode.is_focus() {
            self.status = format!(
                "Logged {}m {} -> {} (Goal {}/{}, Streak {}d)",
                mins,
                logged_mode.label(),
                PROJECTS[proj].name,
                self.today_focus_sessions(),
                self.daily_goal,
                self.current_streak()
            );
        } else {
            self.status = format!(
                "Logged {}m {} break — ready for next focus sprint",
                mins,
                logged_mode.label()
            );
        }
    }

    /// Quick-log a completed Focus session of `mins` minutes into the active project.
    pub fn quick_log(&mut self, mins: u32) {
        let mins = mins.clamp(5, 180);
        self.push_undo();
        let time_hm = self.next_today_time_hm();
        let task = self.effective_task_note();
        let id = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1);
        let proj = self.active_project;

        self.sessions.push(SessionEntry {
            id,
            day_idx: TODAY_IDX,
            time_hm,
            project_idx: proj,
            task,
            duration_min: mins,
            mode: TimerMode::Focus,
        });

        self.selected_day = TODAY_IDX;
        self.selected_session_id = Some(id);
        self.session_scroll = 0;
        self.dirty = true;
        self.status = format!(
            "Quick-logged +{}m -> {} (Goal {}/{})",
            mins,
            PROJECTS[proj].name,
            self.today_focus_sessions(),
            self.daily_goal
        );
    }

    // ========================================================================
    // Projects, Task Note, Daily Goal, Heatmap & Session Log Controls
    // ========================================================================

    pub fn select_project(&mut self, idx: usize) {
        if idx < PROJECT_COUNT {
            self.active_project = idx;
            self.focus = FocusField::None;
            self.status = format!(
                "Active project: {} ({})",
                PROJECTS[idx].name,
                format_hours_mins(self.project_minutes(idx))
            );
        }
    }

    pub fn set_task_note(&mut self, note: &str) {
        let mut clean = String::new();
        for ch in note.chars() {
            if matches!(ch, '\n' | '\r' | '\t') {
                clean.push(' ');
            } else if (ch as u32) >= 0x20 && (ch as u32) != 0x7F {
                if clean.len() + ch.len_utf8() <= 72 {
                    clean.push(ch);
                }
            }
        }
        self.task_note = clean;
        self.dirty = true;
        self.status = format!("Task note updated: {}", self.effective_task_note());
    }

    pub fn adjust_daily_goal(&mut self, delta: i32) {
        let next = (self.daily_goal as i32 + delta)
            .clamp(MIN_DAILY_GOAL as i32, MAX_DAILY_GOAL as i32) as u32;
        if next == self.daily_goal {
            self.status = format!("Daily goal at limit ({} sessions)", self.daily_goal);
            return;
        }
        self.push_undo();
        self.daily_goal = next;
        self.dirty = true;
        self.status = format!(
            "Daily goal set to {} sessions ({}/{})",
            self.daily_goal,
            self.today_focus_sessions(),
            self.daily_goal
        );
    }

    pub fn select_day(&mut self, day_idx: usize) {
        if day_idx < HEATMAP_DAYS {
            self.selected_day = day_idx;
            let d = date_for_day(day_idx);
            let mins = self.day_minutes(day_idx);
            let sess = self.day_sessions(day_idx);
            self.status = format!(
                "{} ({}): {}m across {} sessions (Lv{})",
                d.iso_string(),
                weekday_name(day_idx),
                mins,
                sess,
                heatmap_level(mins)
            );
        }
    }

    pub fn select_week(&mut self, week_idx: usize) {
        if week_idx < HEATMAP_WEEKS {
            let start = week_idx * 7;
            // Pick the highest-activity day in that week (defaulting to last day of week).
            let mut best_day = start + 6;
            let mut best_mins = self.day_minutes(best_day);
            for d in start..start + 7 {
                let m = self.day_minutes(d);
                if m > best_mins {
                    best_mins = m;
                    best_day = d;
                }
            }
            self.selected_day = best_day;
            let wk_mins: u32 = (start..start + 7).map(|d| self.day_minutes(d)).sum();
            let wk_sess: u32 = (start..start + 7).map(|d| self.day_sessions(d)).sum();
            self.status = format!(
                "Week {}: {} ({} sess) — peak {} ({}m)",
                week_idx + 1,
                format_hours_mins(wk_mins),
                wk_sess,
                date_for_day(best_day).short_md(),
                best_mins
            );
        }
    }

    pub fn visible_session_entries(&self) -> Vec<&SessionEntry> {
        // Newest-first view
        let total = self.sessions.len();
        if total == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(VISIBLE_SESSION_ROWS);
        let skip = self.session_scroll.min(total.saturating_sub(1));
        for entry in self.sessions.iter().rev().skip(skip).take(VISIBLE_SESSION_ROWS) {
            out.push(entry);
        }
        out
    }

    pub fn select_visible_session(&mut self, vis_row: usize) -> bool {
        let id = self.visible_session_entries().get(vis_row).map(|e| e.id);
        if let Some(id) = id {
            self.selected_session_id = Some(id);
            if let Some(entry) = self.sessions.iter().find(|e| e.id == id) {
                self.selected_day = entry.day_idx;
                self.status = format!(
                    "Selected: {} {}m [{}] {}",
                    entry.time_hm,
                    entry.duration_min,
                    PROJECTS[entry.project_idx].short_name,
                    entry.task
                );
            }
            true
        } else {
            false
        }
    }

    pub fn scroll_sessions(&mut self, delta: i32) {
        let max_scroll = self.sessions.len().saturating_sub(VISIBLE_SESSION_ROWS);
        let next = (self.session_scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
        self.session_scroll = next;
        self.status = format!(
            "Sessions {}-{} of {}",
            if self.sessions.is_empty() { 0 } else { next + 1 },
            (next + VISIBLE_SESSION_ROWS).min(self.sessions.len()),
            self.sessions.len()
        );
    }

    fn clamp_session_scroll(&mut self) {
        let max_scroll = self.sessions.len().saturating_sub(VISIBLE_SESSION_ROWS);
        if self.session_scroll > max_scroll {
            self.session_scroll = max_scroll;
        }
    }

    /// Delete the selected session entry, or the most recent session entry if none selected.
    pub fn delete_last_session(&mut self) -> bool {
        if self.sessions.is_empty() {
            self.status = String::from("No session entries left to delete");
            return false;
        }
        self.push_undo();
        let removed = if let Some(sel_id) = self.selected_session_id {
            if let Some(pos) = self.sessions.iter().position(|s| s.id == sel_id) {
                self.sessions.remove(pos)
            } else {
                self.sessions.pop().unwrap()
            }
        } else {
            self.sessions.pop().unwrap()
        };
        self.selected_session_id = None;
        self.clamp_session_scroll();
        self.dirty = true;
        self.status = format!(
            "Deleted {}m [{}] '{}' (Undo available)",
            removed.duration_min,
            PROJECTS[removed.project_idx].short_name,
            removed.task
        );
        true
    }

    // ========================================================================
    // Pure-Integer Derived Analytics (100% consistent with sessions + archive)
    // ========================================================================

    /// Progress permille (`0..=1000`) of remaining time for the glowing circular ring.
    pub fn ring_remaining_permille(&self) -> u32 {
        if self.duration_secs == 0 {
            return 0;
        }
        ((self.remaining_secs as u64 * 1000 + (self.duration_secs as u64 / 2))
            / self.duration_secs as u64)
            .min(1000) as u32
    }

    /// Elapsed percentage (`0..=100`) of the current Pomodoro session.
    pub fn ring_elapsed_pct(&self) -> u32 {
        if self.duration_secs == 0 {
            return 0;
        }
        let elapsed = self.duration_secs.saturating_sub(self.remaining_secs);
        ((elapsed as u64 * 100 + (self.duration_secs as u64 / 2)) / self.duration_secs as u64)
            .min(100) as u32
    }

    pub fn day_minutes(&self, day_idx: usize) -> u32 {
        if day_idx >= HEATMAP_DAYS {
            return 0;
        }
        let base = self.archive_days.get(day_idx).map_or(0, |d| d.total_minutes());
        let live: u32 = self
            .sessions
            .iter()
            .filter(|s| s.day_idx == day_idx && s.mode.is_focus())
            .map(|s| s.duration_min)
            .sum();
        base + live
    }

    pub fn day_sessions(&self, day_idx: usize) -> u32 {
        if day_idx >= HEATMAP_DAYS {
            return 0;
        }
        let base = self.archive_days.get(day_idx).map_or(0, |d| d.sessions as u32);
        let live = self
            .sessions
            .iter()
            .filter(|s| s.day_idx == day_idx && s.mode.is_focus())
            .count() as u32;
        base + live
    }

    pub fn day_level(&self, day_idx: usize) -> u8 {
        heatmap_level(self.day_minutes(day_idx))
    }

    pub fn today_focus_sessions(&self) -> u32 {
        self.day_sessions(TODAY_IDX)
    }

    pub fn today_focus_minutes(&self) -> u32 {
        self.day_minutes(TODAY_IDX)
    }

    pub fn daily_goal_pct(&self) -> u32 {
        if self.daily_goal == 0 {
            return 0;
        }
        ((self.today_focus_sessions() as u64 * 100) / self.daily_goal as u64).min(100) as u32
    }

    /// Consecutive active focus days ending today (`day 83`).
    pub fn current_streak(&self) -> u32 {
        let mut streak = 0u32;
        for d in (0..HEATMAP_DAYS).rev() {
            if self.day_minutes(d) > 0 {
                streak += 1;
            } else {
                break;
            }
        }
        streak
    }

    /// Longest consecutive run of active focus days across the 12-week (84-day) window.
    pub fn best_streak(&self) -> u32 {
        let mut best = 0u32;
        let mut cur = 0u32;
        for d in 0..HEATMAP_DAYS {
            if self.day_minutes(d) > 0 {
                cur += 1;
                if cur > best {
                    best = cur;
                }
            } else {
                cur = 0;
            }
        }
        best
    }

    /// Total focus minutes across the most recent 7 days (`days 77..=83`).
    pub fn seven_day_minutes(&self) -> u32 {
        ((HEATMAP_DAYS - 7)..HEATMAP_DAYS)
            .map(|d| self.day_minutes(d))
            .sum()
    }

    /// Total focus sessions across the entire 12-week history + live session log.
    pub fn total_sessions(&self) -> u32 {
        (0..HEATMAP_DAYS).map(|d| self.day_sessions(d)).sum()
    }

    /// Total focus minutes for a single project (`0..5`).
    pub fn project_minutes(&self, proj_idx: usize) -> u32 {
        if proj_idx >= PROJECT_COUNT {
            return 0;
        }
        let base: u32 = self
            .archive_days
            .iter()
            .map(|d| d.proj_minutes[proj_idx])
            .sum();
        let live: u32 = self
            .sessions
            .iter()
            .filter(|s| s.project_idx == proj_idx && s.mode.is_focus())
            .map(|s| s.duration_min)
            .sum();
        base + live
    }

    pub fn total_focus_minutes(&self) -> u32 {
        (0..PROJECT_COUNT).map(|p| self.project_minutes(p)).sum()
    }

    pub fn project_share_pct(&self, proj_idx: usize) -> u32 {
        let total = self.total_focus_minutes();
        if total == 0 {
            return 0;
        }
        let pm = self.project_minutes(proj_idx);
        ((pm as u64 * 100 + (total as u64 / 2)) / total as u64).min(100) as u32
    }
}

fn parse_hm(s: &str) -> Option<(u32, u32)> {
    let mut parts = s.split(':');
    let h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next()?.trim().parse().ok()?;
    if h < 24 && m < 60 {
        Some((h, m))
    } else {
        None
    }
}
