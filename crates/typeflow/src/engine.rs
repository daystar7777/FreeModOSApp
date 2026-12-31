//! Core typing engine, telemetry, personal bests, and persistence codec.
//! Zero-float, `no_std + alloc` compatible; unit-tested natively on host.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::SemanticLogger;

use crate::drills::{
    build_default_custom_drills, format_prose_text, normalize_drill_text, Category, Drill,
    DurationMode, PROSE_DRILLS, PYTHON_DRILLS, QUICK_TEMPLATES, RUST_DRILLS,
};
use crate::layout::{ActiveTab, Hit, DRILL_VISIBLE_ROWS};

pub const MAX_HISTORY: usize = 36;
pub const MAX_CUSTOM_DRILLS: usize = 12;
pub const KEY_BUCKETS: usize = 96; // ASCII 0x20..0x7F

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPhase {
    Ready,
    Running,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecondSample {
    pub second: u32,
    pub wpm: u32,
    pub raw_wpm: u32,
    pub errors: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunRecord {
    pub category: Category,
    pub duration: DurationMode,
    pub wpm: u32,
    pub raw_wpm: u32,
    pub acc_x10: u32, // 0..=1000 (tenths of %)
    pub chars: u32,
    pub errors: u32,
    pub elapsed_s: u32,
    pub consistency: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorFocus {
    None,
    Title,
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyStat {
    pub ch: char,
    pub hits: u32,
    pub errors: u32,
    pub acc_x10: u32,
}

pub struct TypeFlowEngine {
    pub tab: ActiveTab,
    pub category: Category,
    pub duration: DurationMode,
    pub punct_enabled: bool,
    pub auto_indent: bool,
    pub snippet_idx: [usize; 4],

    // Active typing session
    pub phase: SessionPhase,
    pub current_title: String,
    pub current_subtitle: String,
    pub target: Vec<char>,
    pub typed: Vec<char>,
    pub auto_skipped: Vec<bool>,
    pub start_ns: u64,
    pub last_tick_ns: u64,
    pub finish_ms: u64,
    pub total_keystrokes: u32,
    pub total_errors: u32,
    pub errors_this_sec: u16,
    pub last_sampled_sec: u32,
    pub samples: Vec<SecondSample>,
    pub last_run_new_pb: bool,

    // Persistent stats & history
    pub history: Vec<RunRecord>,
    pub last_samples_preview: Vec<SecondSample>,
    pub personal_bests: [[u32; 4]; 4], // [category][duration] -> best net WPM
    pub key_hits: [u32; KEY_BUCKETS],
    pub key_errors: [u32; KEY_BUCKETS],
    pub selected_history_row: usize,
    pub confirm_clear: bool,

    // Drills library & custom editor
    pub custom_drills: Vec<Drill>,
    pub drill_filter: usize, // 0=All, 1=Prose, 2=Rust, 3=Python, 4=Custom
    pub selected_drill_row: usize,
    pub drill_scroll: usize,
    pub editor_focus: EditorFocus,
    pub editor_title: String,
    pub editor_body: String,
    pub editing_custom_idx: Option<usize>,

    // UI feedback
    pub status_msg: String,
    pub dirty_stats: bool,
    pub dirty_drills: bool,
    pub sem_log: SemanticLogger,
}

impl TypeFlowEngine {
    pub fn new() -> Self {
        let mut engine = Self {
            tab: ActiveTab::Practice,
            category: Category::Prose,
            duration: DurationMode::Sec30,
            punct_enabled: false,
            auto_indent: true,
            snippet_idx: [0; 4],

            phase: SessionPhase::Ready,
            current_title: String::new(),
            current_subtitle: String::new(),
            target: Vec::new(),
            typed: Vec::new(),
            auto_skipped: Vec::new(),
            start_ns: 0,
            last_tick_ns: 0,
            finish_ms: 0,
            total_keystrokes: 0,
            total_errors: 0,
            errors_this_sec: 0,
            last_sampled_sec: 0,
            samples: Vec::new(),
            last_run_new_pb: false,

            history: Vec::new(),
            last_samples_preview: Vec::new(),
            personal_bests: [[0; 4]; 4],
            key_hits: [0; KEY_BUCKETS],
            key_errors: [0; KEY_BUCKETS],
            selected_history_row: 0,
            confirm_clear: false,

            custom_drills: build_default_custom_drills(),
            drill_filter: 0,
            selected_drill_row: 0,
            drill_scroll: 0,
            editor_focus: EditorFocus::None,
            editor_title: String::from("Daily Warmup"),
            editor_body: String::from(
                "steady fingers build effortless rhythm when focus stays calm and accurate across every word",
            ),
            editing_custom_idx: None,

            status_msg: String::from("Ready — start typing anytime, or press Tab to restart"),
            dirty_stats: false,
            dirty_drills: false,
            sem_log: SemanticLogger::new("typeflow"),
        };
        engine.seed_starter_stats();
        engine.load_current_passage();
        engine
    }

    fn seed_starter_stats(&mut self) {
        let starter_runs = [
            RunRecord {
                category: Category::Prose,
                duration: DurationMode::Sec30,
                wpm: 62,
                raw_wpm: 66,
                acc_x10: 958,
                chars: 155,
                errors: 6,
                elapsed_s: 30,
                consistency: 84,
            },
            RunRecord {
                category: Category::Prose,
                duration: DurationMode::Sec15,
                wpm: 71,
                raw_wpm: 75,
                acc_x10: 969,
                chars: 89,
                errors: 3,
                elapsed_s: 15,
                consistency: 88,
            },
            RunRecord {
                category: Category::Rust,
                duration: DurationMode::Full,
                wpm: 58,
                raw_wpm: 63,
                acc_x10: 942,
                chars: 192,
                errors: 11,
                elapsed_s: 38,
                consistency: 81,
            },
            RunRecord {
                category: Category::Python,
                duration: DurationMode::Full,
                wpm: 66,
                raw_wpm: 70,
                acc_x10: 965,
                chars: 178,
                errors: 6,
                elapsed_s: 32,
                consistency: 86,
            },
            RunRecord {
                category: Category::Prose,
                duration: DurationMode::Sec30,
                wpm: 76,
                raw_wpm: 79,
                acc_x10: 978,
                chars: 190,
                errors: 4,
                elapsed_s: 30,
                consistency: 90,
            },
            RunRecord {
                category: Category::Custom,
                duration: DurationMode::Sec30,
                wpm: 69,
                raw_wpm: 73,
                acc_x10: 961,
                chars: 172,
                errors: 7,
                elapsed_s: 30,
                consistency: 85,
            },
            RunRecord {
                category: Category::Rust,
                duration: DurationMode::Sec60,
                wpm: 64,
                raw_wpm: 68,
                acc_x10: 956,
                chars: 320,
                errors: 14,
                elapsed_s: 60,
                consistency: 87,
            },
            RunRecord {
                category: Category::Prose,
                duration: DurationMode::Sec30,
                wpm: 84,
                raw_wpm: 87,
                acc_x10: 984,
                chars: 210,
                errors: 3,
                elapsed_s: 30,
                consistency: 92,
            },
        ];

        self.history.clear();
        self.personal_bests = [[0; 4]; 4];
        for r in starter_runs {
            self.history.push(r);
            let pb = &mut self.personal_bests[r.category.index()][r.duration.index()];
            if r.wpm > *pb {
                *pb = r.wpm;
            }
        }

        // Starter per-second WPM curve from the latest 84 WPM session
        self.last_samples_preview = vec![
            SecondSample { second: 1, wpm: 72, raw_wpm: 75, errors: 0 },
            SecondSample { second: 4, wpm: 78, raw_wpm: 80, errors: 0 },
            SecondSample { second: 8, wpm: 82, raw_wpm: 86, errors: 1 },
            SecondSample { second: 12, wpm: 79, raw_wpm: 84, errors: 1 },
            SecondSample { second: 16, wpm: 85, raw_wpm: 88, errors: 0 },
            SecondSample { second: 20, wpm: 88, raw_wpm: 90, errors: 0 },
            SecondSample { second: 25, wpm: 83, raw_wpm: 87, errors: 1 },
            SecondSample { second: 30, wpm: 84, raw_wpm: 87, errors: 0 },
        ];

        // Seed realistic keyboard heatmap stats across common keys
        let seeded_keys: &[(char, u32, u32)] = &[
            ('e', 98, 1), ('t', 84, 2), ('a', 78, 1), ('o', 70, 1), ('i', 68, 2),
            ('n', 66, 1), ('s', 64, 2), ('r', 62, 3), ('h', 52, 1), ('l', 48, 2),
            ('d', 44, 1), ('c', 42, 3), ('u', 40, 2), ('m', 38, 1), ('f', 36, 2),
            ('p', 34, 4), ('g', 32, 2), ('w', 30, 1), ('y', 28, 3), ('b', 26, 3),
            ('v', 22, 2), ('k', 20, 2), ('x', 14, 3), ('q', 12, 2), ('z', 10, 2),
            ('j', 16, 1), (';', 18, 3), ('[', 14, 3), (']', 14, 2), ('(', 22, 2),
        ];
        self.key_hits = [0; KEY_BUCKETS];
        self.key_errors = [0; KEY_BUCKETS];
        for &(ch, hits, errs) in seeded_keys {
            if let Some(b) = char_bucket(ch) {
                self.key_hits[b] = hits;
                self.key_errors[b] = errs;
            }
        }
    }

    pub fn snippet_count(&self, cat: Category) -> usize {
        match cat {
            Category::Prose => PROSE_DRILLS.len(),
            Category::Rust => RUST_DRILLS.len(),
            Category::Python => PYTHON_DRILLS.len(),
            Category::Custom => self.custom_drills.len().max(1),
        }
    }

    pub fn current_snippet_index(&self) -> usize {
        let count = self.snippet_count(self.category);
        self.snippet_idx[self.category.index()] % count
    }

    pub fn load_current_passage(&mut self) {
        let idx = self.current_snippet_index();
        let (title, subtitle, text) = match self.category {
            Category::Prose => {
                let d = &PROSE_DRILLS[idx];
                (
                    String::from(d.title),
                    String::from(d.subtitle),
                    format_prose_text(d.text, self.punct_enabled),
                )
            }
            Category::Rust => {
                let d = &RUST_DRILLS[idx];
                (
                    String::from(d.title),
                    String::from(d.subtitle),
                    normalize_drill_text(d.text),
                )
            }
            Category::Python => {
                let d = &PYTHON_DRILLS[idx];
                (
                    String::from(d.title),
                    String::from(d.subtitle),
                    normalize_drill_text(d.text),
                )
            }
            Category::Custom => {
                if let Some(d) = self.custom_drills.get(idx) {
                    (
                        d.title.clone(),
                        d.subtitle.clone(),
                        normalize_drill_text(&d.text),
                    )
                } else {
                    (
                        String::from("Custom Drill"),
                        String::from("User drill"),
                        String::from("the quick brown fox jumps over the lazy dog"),
                    )
                }
            }
        };

        self.current_title = title;
        self.current_subtitle = subtitle;
        self.target = text.chars().collect();
        if self.target.is_empty() {
            self.target = "the quick brown fox jumps over the lazy dog".chars().collect();
        }
        self.reset_session();
    }

    pub fn reset_session(&mut self) {
        self.phase = SessionPhase::Ready;
        self.typed.clear();
        self.auto_skipped.clear();
        self.start_ns = 0;
        self.last_tick_ns = 0;
        self.finish_ms = 0;
        self.total_keystrokes = 0;
        self.total_errors = 0;
        self.errors_this_sec = 0;
        self.last_sampled_sec = 0;
        self.samples.clear();
        self.last_run_new_pb = false;
        self.confirm_clear = false;
        self.status_msg = format!(
            "{} • {} • Ready — start typing anytime",
            self.category.label(),
            self.duration.label()
        );
    }

    pub fn set_category(&mut self, cat: Category) {
        if self.category != cat {
            self.category = cat;
            self.load_current_passage();
        } else {
            self.reset_session();
        }
    }

    pub fn set_duration(&mut self, dur: DurationMode) {
        self.duration = dur;
        self.reset_session();
    }

    pub fn toggle_punct(&mut self) {
        self.punct_enabled = !self.punct_enabled;
        if self.category == Category::Prose {
            self.load_current_passage();
        } else {
            self.status_msg = if self.punct_enabled {
                String::from("Punctuation & casing ON (applies to Prose passages)")
            } else {
                String::from("Clean lowercase mode ON (applies to Prose passages)")
            };
        }
    }

    pub fn toggle_auto_indent(&mut self) {
        self.auto_indent = !self.auto_indent;
        self.status_msg = if self.auto_indent {
            String::from("Code auto-indent ON — Enter skips leading indentation")
        } else {
            String::from("Code auto-indent OFF — type indentation manually")
        };
    }

    pub fn toggle_mode_modifier(&mut self) {
        if self.category.is_code() {
            self.toggle_auto_indent();
        } else {
            self.toggle_punct();
        }
    }

    pub fn next_snippet(&mut self) {
        let count = self.snippet_count(self.category);
        let slot = &mut self.snippet_idx[self.category.index()];
        *slot = (*slot + 1) % count;
        self.load_current_passage();
    }

    pub fn prev_snippet(&mut self) {
        let count = self.snippet_count(self.category);
        let slot = &mut self.snippet_idx[self.category.index()];
        *slot = (*slot + count - 1) % count;
        self.load_current_passage();
    }

    pub fn select_snippet(&mut self, idx: usize) -> bool {
        let count = self.snippet_count(self.category);
        if count == 0 || idx >= count {
            return false;
        }
        self.snippet_idx[self.category.index()] = idx;
        self.load_current_passage();
        true
    }

    pub fn clear_stats_now(&mut self) {
        self.history.clear();
        self.personal_bests = [[0; 4]; 4];
        self.key_hits = [0; KEY_BUCKETS];
        self.key_errors = [0; KEY_BUCKETS];
        self.last_samples_preview.clear();
        self.selected_history_row = 0;
        self.confirm_clear = false;
        self.dirty_stats = true;
        self.status_msg = String::from("Cleared typing history and personal bests");
    }

    /// Processes one typed character during Practice mode. Returns true if UI should redraw.
    pub fn type_char(&mut self, ch: char, now_ns: u64) -> bool {
        if self.tab != ActiveTab::Practice {
            return false;
        }
        if self.phase == SessionPhase::Finished {
            return false;
        }
        if self.typed.len() >= self.target.len() {
            return false;
        }

        // Start timer on very first typed character
        if self.phase == SessionPhase::Ready {
            self.phase = SessionPhase::Running;
            self.start_ns = now_ns;
            self.last_tick_ns = now_ns;
            self.last_sampled_sec = 0;
            self.status_msg = format!(
                "Typing {} ({})... Esc to reset, Tab to restart",
                self.current_title,
                self.duration.label()
            );
        }

        let pos = self.typed.len();
        let expected = self.target[pos];
        let matched = ch == expected;

        self.typed.push(ch);
        self.auto_skipped.push(false);
        self.total_keystrokes = self.total_keystrokes.saturating_add(1);

        if let Some(bucket) = char_bucket(expected) {
            self.key_hits[bucket] = self.key_hits[bucket].saturating_add(1);
            if !matched {
                self.key_errors[bucket] = self.key_errors[bucket].saturating_add(1);
            }
        }
        if !matched {
            self.total_errors = self.total_errors.saturating_add(1);
            self.errors_this_sec = self.errors_this_sec.saturating_add(1);
        }

        // In code mode with auto-indent enabled, pressing Enter on '\n' skips leading spaces
        if self.category.is_code() && self.auto_indent && expected == '\n' && ch == '\n' {
            while self.typed.len() < self.target.len() && self.target[self.typed.len()] == ' ' {
                self.typed.push(' ');
                self.auto_skipped.push(true);
            }
        }

        self.tick(now_ns);

        if self.typed.len() >= self.target.len() && self.phase == SessionPhase::Running {
            self.finish_session(now_ns);
        }
        true
    }

    pub fn backspace(&mut self, delete_word: bool) -> bool {
        if self.tab != ActiveTab::Practice || self.phase != SessionPhase::Running {
            return false;
        }
        if self.typed.is_empty() {
            return false;
        }
        if delete_word {
            // Skip trailing spaces first, then delete back to previous space/newline
            while self.typed.last().copied() == Some(' ') {
                self.typed.pop();
                self.auto_skipped.pop();
            }
            while let Some(&c) = self.typed.last() {
                if c == ' ' || c == '\n' {
                    break;
                }
                self.typed.pop();
                self.auto_skipped.pop();
            }
        } else {
            // Undo any auto-skipped indent spaces together with their newline
            while self.auto_skipped.last().copied() == Some(true) {
                self.typed.pop();
                self.auto_skipped.pop();
            }
            self.typed.pop();
            self.auto_skipped.pop();
        }
        true
    }

    /// Periodic tick while running. Records per-second WPM curve and enforces countdown limit.
    /// Returns true if visible timer/chart/state changed.
    pub fn tick(&mut self, now_ns: u64) -> bool {
        if self.phase != SessionPhase::Running {
            return false;
        }
        self.last_tick_ns = now_ns.max(self.start_ns);
        let elapsed_ms = self.elapsed_ms(self.last_tick_ns);
        let sec = (elapsed_ms / 1000) as u32;
        let mut changed = false;

        if sec > self.last_sampled_sec {
            let wpm = self.current_wpm_x10(self.last_tick_ns) / 10;
            let raw = self.current_raw_wpm_x10(self.last_tick_ns) / 10;
            self.samples.push(SecondSample {
                second: sec,
                wpm,
                raw_wpm: raw,
                errors: self.errors_this_sec,
            });
            self.errors_this_sec = 0;
            self.last_sampled_sec = sec;
            changed = true;
        }

        if let Some(limit) = self.duration.limit_secs() {
            if elapsed_ms >= u64::from(limit) * 1000 {
                self.finish_session(self.start_ns.saturating_add(u64::from(limit) * 1_000_000_000));
                return true;
            }
        }
        changed
    }

    pub fn finish_session(&mut self, now_ns: u64) {
        if self.phase == SessionPhase::Finished {
            return;
        }
        let elapsed_ms = now_ns.saturating_sub(self.start_ns) / 1_000_000;
        self.finish_ms = elapsed_ms.max(250);
        self.last_tick_ns = now_ns.max(self.start_ns);
        self.phase = SessionPhase::Finished;

        let sec = ((self.finish_ms + 500) / 1000).max(1) as u32;
        let wpm = self.current_wpm_x10(now_ns) / 10;
        let raw_wpm = self.current_raw_wpm_x10(now_ns) / 10;
        if self.samples.last().map(|s| s.second) != Some(sec) {
            self.samples.push(SecondSample {
                second: sec,
                wpm,
                raw_wpm,
                errors: self.errors_this_sec,
            });
        }
        self.errors_this_sec = 0;

        let acc_x10 = self.accuracy_x10();
        let consistency = self.consistency_pct();
        let chars = self.correct_chars();

        let rec = RunRecord {
            category: self.category,
            duration: self.duration,
            wpm,
            raw_wpm,
            acc_x10,
            chars,
            errors: self.total_errors,
            elapsed_s: sec,
            consistency,
        };

        let pb_slot = &mut self.personal_bests[self.category.index()][self.duration.index()];
        if wpm > *pb_slot && self.total_keystrokes >= 10 {
            *pb_slot = wpm;
            self.last_run_new_pb = true;
        } else {
            self.last_run_new_pb = false;
        }

        if self.total_keystrokes >= 5 {
            self.history.push(rec);
            if self.history.len() > MAX_HISTORY {
                let excess = self.history.len() - MAX_HISTORY;
                self.history.drain(0..excess);
            }
            self.last_samples_preview = self.samples.clone();
            self.dirty_stats = true;
        }

        self.status_msg = if self.last_run_new_pb {
            format!(
                "NEW PERSONAL BEST! {} WPM ({}.{}% acc) — Press Tab or Enter for next run",
                wpm,
                acc_x10 / 10,
                acc_x10 % 10
            )
        } else {
            format!(
                "Run complete: {} WPM ({}.{}% acc, {}% consistency) — Tab to retry",
                wpm,
                acc_x10 / 10,
                acc_x10 % 10,
                consistency
            )
        };
    }

    pub fn elapsed_ms(&self, now_ns: u64) -> u64 {
        match self.phase {
            SessionPhase::Ready => 0,
            SessionPhase::Running => now_ns.saturating_sub(self.start_ns) / 1_000_000,
            SessionPhase::Finished => self.finish_ms,
        }
    }

    pub fn remaining_secs(&self, now_ns: u64) -> Option<u32> {
        let limit = self.duration.limit_secs()?;
        let elapsed_s = (self.elapsed_ms(now_ns) / 1000) as u32;
        Some(limit.saturating_sub(elapsed_s))
    }

    pub fn correct_chars(&self) -> u32 {
        let mut ok = 0u32;
        for (i, &c) in self.typed.iter().enumerate() {
            if self.auto_skipped.get(i).copied() == Some(true) {
                continue;
            }
            if self.target.get(i).copied() == Some(c) {
                ok += 1;
            }
        }
        ok
    }

    pub fn current_uncorrected_errors(&self) -> u32 {
        let mut errs = 0u32;
        for (i, &c) in self.typed.iter().enumerate() {
            if self.target.get(i).copied() != Some(c) {
                errs += 1;
            }
        }
        errs
    }

    /// Net WPM in tenths (e.g. 745 => 74.5 WPM). Zero-float exact integer math.
    pub fn current_wpm_x10(&self, now_ns: u64) -> u32 {
        let ms = self.elapsed_ms(now_ns);
        if ms == 0 || self.phase == SessionPhase::Ready {
            return 0;
        }
        let denom = ms.max(500);
        let ok = u64::from(self.correct_chars());
        ((ok.saturating_mul(120_000)) / denom).min(3000) as u32
    }

    /// Raw WPM in tenths based on total keystrokes pressed.
    pub fn current_raw_wpm_x10(&self, now_ns: u64) -> u32 {
        let ms = self.elapsed_ms(now_ns);
        if ms == 0 || self.phase == SessionPhase::Ready {
            return 0;
        }
        let denom = ms.max(500);
        let ks = u64::from(self.total_keystrokes);
        ((ks.saturating_mul(120_000)) / denom).min(3500) as u32
    }

    /// Accuracy in tenths of a percent (`0..=1000`, where `984` = `98.4%`).
    pub fn accuracy_x10(&self) -> u32 {
        if self.total_keystrokes == 0 {
            return 1000;
        }
        let good = u64::from(self.total_keystrokes.saturating_sub(self.total_errors));
        ((good * 1000) / u64::from(self.total_keystrokes)).min(1000) as u32
    }

    /// Consistency score (`0..=100`) derived from integer mean absolute deviation of WPM samples.
    pub fn consistency_pct(&self) -> u32 {
        if self.samples.len() < 2 {
            return if self.phase == SessionPhase::Ready { 90 } else { 100 };
        }
        let sum: u64 = self.samples.iter().map(|s| u64::from(s.wpm)).sum();
        let mean = sum / (self.samples.len() as u64);
        if mean == 0 {
            return 100;
        }
        let mad_sum: u64 = self
            .samples
            .iter()
            .map(|s| u64::from(s.wpm).abs_diff(mean))
            .sum();
        let mad = mad_sum / (self.samples.len() as u64);
        let penalty = ((mad * 100) / mean).min(100);
        (100 - penalty) as u32
    }

    /// Progress in permille (`0..=1000`).
    pub fn progress_permille(&self, now_ns: u64) -> u32 {
        if let Some(limit) = self.duration.limit_secs() {
            if self.phase == SessionPhase::Ready {
                return 0;
            }
            let ms = self.elapsed_ms(now_ns);
            let total_ms = u64::from(limit) * 1000;
            ((ms * 1000) / total_ms.max(1)).min(1000) as u32
        } else {
            let total = self.target.len().max(1) as u64;
            ((self.typed.len() as u64 * 1000) / total).min(1000) as u32
        }
    }

    pub fn current_pb(&self) -> u32 {
        self.personal_bests[self.category.index()][self.duration.index()]
    }

    pub fn overall_best_wpm(&self) -> u32 {
        let mut best = 0u32;
        for row in &self.personal_bests {
            for &v in row {
                if v > best {
                    best = v;
                }
            }
        }
        for r in &self.history {
            if r.wpm > best {
                best = r.wpm;
            }
        }
        best
    }

    pub fn average_wpm(&self) -> u32 {
        if self.history.is_empty() {
            return 0;
        }
        let sum: u64 = self.history.iter().map(|r| u64::from(r.wpm)).sum();
        (sum / self.history.len() as u64) as u32
    }

    pub fn average_acc_x10(&self) -> u32 {
        if self.history.is_empty() {
            return 1000;
        }
        let sum: u64 = self.history.iter().map(|r| u64::from(r.acc_x10)).sum();
        (sum / self.history.len() as u64) as u32
    }

    pub fn total_chars_history(&self) -> u32 {
        self.history.iter().map(|r| r.chars).sum()
    }

    /// Returns up to `limit` weakest keys sorted by lowest accuracy (then highest errors).
    pub fn weakest_keys(&self, limit: usize) -> Vec<KeyStat> {
        let mut out = Vec::new();
        for b in 0..KEY_BUCKETS {
            let hits = self.key_hits[b];
            let errors = self.key_errors[b];
            if hits < 3 {
                continue;
            }
            let ch = (b as u8 + 32) as char;
            if ch == ' ' {
                continue;
            }
            let ok = hits.saturating_sub(errors);
            let acc_x10 = ((u64::from(ok) * 1000) / u64::from(hits)) as u32;
            out.push(KeyStat { ch, hits, errors, acc_x10 });
        }
        out.sort_by(|a, b| a.acc_x10.cmp(&b.acc_x10).then_with(|| b.errors.cmp(&a.errors)));
        out.truncate(limit);
        out
    }

    pub fn key_accuracy_x10(&self, ch: char) -> Option<u32> {
        let b = char_bucket(ch)?;
        let hits = self.key_hits[b];
        if hits == 0 {
            return None;
        }
        let ok = hits.saturating_sub(self.key_errors[b]);
        Some(((u64::from(ok) * 1000) / u64::from(hits)) as u32)
    }

    /// Lists all drills matching the current `drill_filter` in the Drills tab.
    pub fn filtered_drills(&self) -> Vec<(Category, usize, String, String, usize)> {
        let mut list = Vec::new();
        let want = |cat: Category| -> bool {
            match self.drill_filter {
                0 => true,
                1 => cat == Category::Prose,
                2 => cat == Category::Rust,
                3 => cat == Category::Python,
                4 => cat == Category::Custom,
                _ => true,
            }
        };
        if want(Category::Prose) {
            for (i, d) in PROSE_DRILLS.iter().enumerate() {
                list.push((
                    Category::Prose,
                    i,
                    String::from(d.title),
                    String::from(d.subtitle),
                    d.text.len(),
                ));
            }
        }
        if want(Category::Rust) {
            for (i, d) in RUST_DRILLS.iter().enumerate() {
                list.push((
                    Category::Rust,
                    i,
                    String::from(d.title),
                    String::from(d.subtitle),
                    d.text.len(),
                ));
            }
        }
        if want(Category::Python) {
            for (i, d) in PYTHON_DRILLS.iter().enumerate() {
                list.push((
                    Category::Python,
                    i,
                    String::from(d.title),
                    String::from(d.subtitle),
                    d.text.len(),
                ));
            }
        }
        if want(Category::Custom) {
            for (i, d) in self.custom_drills.iter().enumerate() {
                list.push((
                    Category::Custom,
                    i,
                    d.title.clone(),
                    d.subtitle.clone(),
                    d.text.len(),
                ));
            }
        }
        list
    }

    /// Types a full text burst programmatically (used by `SemanticAction::SetValue` on TypingArea).
    pub fn type_text_semantic(&mut self, text: &str, now_ns: u64) -> bool {
        if self.tab != ActiveTab::Practice {
            return false;
        }
        if text.is_empty() {
            self.reset_session();
            return true;
        }
        if self.phase == SessionPhase::Finished {
            self.reset_session();
        }
        let step_ns: u64 = 120_000_000; // 120ms/char (~100 WPM realistic cadence)
        let mut t = now_ns.max(self.last_tick_ns.saturating_add(step_ns)).max(1_000_000_000);
        let mut typed_any = false;
        for ch in text.chars() {
            if self.phase == SessionPhase::Finished || self.typed.len() >= self.target.len() {
                break;
            }
            let mapped = match ch {
                '\r' => continue,
                '\n' => {
                    if self.category.is_code() {
                        '\n'
                    } else {
                        ' '
                    }
                }
                ' '..='~' => ch,
                _ => continue,
            };
            if self.type_char(mapped, t) {
                typed_any = true;
                t = t.saturating_add(step_ns);
            }
        }
        typed_any
    }

    pub fn clamp_drill_selection(&mut self) {
        let total = self.filtered_drills().len();
        if total == 0 {
            self.selected_drill_row = 0;
            self.drill_scroll = 0;
            return;
        }
        if self.selected_drill_row >= total {
            self.selected_drill_row = total - 1;
        }
        let max_scroll = total.saturating_sub(DRILL_VISIBLE_ROWS);
        if self.drill_scroll > max_scroll {
            self.drill_scroll = max_scroll;
        }
        if self.selected_drill_row < self.drill_scroll {
            self.drill_scroll = self.selected_drill_row;
        } else if self.selected_drill_row >= self.drill_scroll + DRILL_VISIBLE_ROWS {
            self.drill_scroll = self.selected_drill_row + 1 - DRILL_VISIBLE_ROWS;
        }
    }

    pub fn scroll_drills(&mut self, delta: i32) -> bool {
        let total = self.filtered_drills().len();
        let max_scroll = total.saturating_sub(DRILL_VISIBLE_ROWS);
        if max_scroll == 0 {
            return false;
        }
        let next = if delta < 0 {
            self.drill_scroll.saturating_sub((-delta) as usize)
        } else {
            (self.drill_scroll + delta as usize).min(max_scroll)
        };
        if next != self.drill_scroll {
            self.drill_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn move_drill_selection(&mut self, delta: i32) -> bool {
        let total = self.filtered_drills().len();
        if total == 0 {
            return false;
        }
        let next = if delta < 0 {
            self.selected_drill_row.saturating_sub((-delta) as usize)
        } else {
            (self.selected_drill_row + delta as usize).min(total - 1)
        };
        if next != self.selected_drill_row || self.editor_focus == EditorFocus::None {
            self.load_drill_into_editor(next);
            self.clamp_drill_selection();
            return true;
        }
        false
    }

    pub fn move_history_selection(&mut self, delta: i32) -> bool {
        let count = self.history.len().min(6);
        if count == 0 {
            return false;
        }
        let next = if delta < 0 {
            self.selected_history_row.saturating_sub((-delta) as usize)
        } else {
            (self.selected_history_row + delta as usize).min(count - 1)
        };
        if next != self.selected_history_row {
            self.select_history_row(next);
            true
        } else {
            false
        }
    }

    pub fn select_history_row(&mut self, row: usize) {
        let count = self.history.len().min(6);
        if count == 0 {
            self.selected_history_row = 0;
            return;
        }
        self.selected_history_row = row.min(count - 1);
        if let Some(rec) = self.history.iter().rev().nth(self.selected_history_row) {
            let run_no = self.history.len().saturating_sub(self.selected_history_row);
            self.status_msg = format!(
                "Run #{}: {} {} — {} WPM ({}.{}% acc, {} err, {}% con)",
                run_no,
                rec.category.label(),
                rec.duration.label(),
                rec.wpm,
                rec.acc_x10 / 10,
                rec.acc_x10 % 10,
                rec.errors,
                rec.consistency
            );
        }
    }

    pub fn set_editor_title(&mut self, raw: &str) {
        let mut clean = String::new();
        for ch in raw.chars() {
            if (' '..='~').contains(&ch) && clean.len() < 36 {
                clean.push(ch);
            }
        }
        self.editor_title = clean;
        self.editor_focus = EditorFocus::Title;
        self.status_msg = format!("Drill title updated ({} chars)", self.editor_title.len());
    }

    pub fn set_editor_body(&mut self, raw: &str) {
        let mut clean = String::new();
        for ch in raw.chars() {
            if clean.len() >= 420 {
                break;
            }
            match ch {
                '\r' => {}
                '\t' => {
                    if clean.len() + 2 <= 420 {
                        clean.push_str("  ");
                    }
                }
                '\n' | ' '..='~' => clean.push(ch),
                _ => {}
            }
        }
        self.editor_body = clean;
        self.editor_focus = EditorFocus::Body;
        self.status_msg = format!("Drill text updated ({}/420 chars)", self.editor_body.len());
    }

    pub fn load_drill_into_editor(&mut self, row: usize) {
        let list = self.filtered_drills();
        let Some((cat, idx, title, _, _)) = list.get(row).cloned() else {
            return;
        };
        self.selected_drill_row = row;
        self.clamp_drill_selection();
        let text = match cat {
            Category::Prose => String::from(PROSE_DRILLS[idx].text),
            Category::Rust => String::from(RUST_DRILLS[idx].text),
            Category::Python => String::from(PYTHON_DRILLS[idx].text),
            Category::Custom => self
                .custom_drills
                .get(idx)
                .map(|d| d.text.clone())
                .unwrap_or_default(),
        };
        self.editor_title = title;
        self.editor_body = text;
        self.editing_custom_idx = if cat == Category::Custom { Some(idx) } else { None };
        self.status_msg = format!("Loaded '{}' into preview/editor", self.editor_title);
    }

    pub fn save_custom_drill(&mut self) -> bool {
        let title = self.editor_title.trim();
        let body = normalize_drill_text(&self.editor_body);
        if body.len() < 12 {
            self.status_msg = String::from("Custom drill needs at least 12 characters");
            return false;
        }
        let clean_title = if title.is_empty() {
            String::from("Untitled Drill")
        } else {
            String::from(title)
        };
        let drill = Drill {
            title: clean_title.clone(),
            subtitle: String::from("Saved custom drill"),
            text: body,
            user_created: true,
        };
        if let Some(idx) = self.editing_custom_idx {
            if idx < self.custom_drills.len() {
                self.custom_drills[idx] = drill;
                self.snippet_idx[Category::Custom.index()] = idx;
                self.dirty_drills = true;
                self.status_msg = format!("Updated custom drill '{}'", clean_title);
                return true;
            }
        }
        if self.custom_drills.len() >= MAX_CUSTOM_DRILLS {
            self.custom_drills.remove(0);
        }
        self.custom_drills.push(drill);
        let new_idx = self.custom_drills.len() - 1;
        self.editing_custom_idx = Some(new_idx);
        self.snippet_idx[Category::Custom.index()] = new_idx;
        self.dirty_drills = true;
        self.status_msg = format!("Saved custom drill '{}'", clean_title);
        true
    }

    pub fn editor_type_char(&mut self, ch: char) -> bool {
        match self.editor_focus {
            EditorFocus::Title => {
                if ch != '\n' && self.editor_title.len() < 36 {
                    self.editor_title.push(ch);
                    return true;
                }
                false
            }
            EditorFocus::Body => {
                if self.editor_body.len() < 420 {
                    self.editor_body.push(ch);
                    return true;
                }
                false
            }
            EditorFocus::None => false,
        }
    }

    pub fn editor_backspace(&mut self) -> bool {
        match self.editor_focus {
            EditorFocus::Title => self.editor_title.pop().is_some(),
            EditorFocus::Body => self.editor_body.pop().is_some(),
            EditorFocus::None => false,
        }
    }

    /// Dispatches a mouse click on a hit target. Returns true if state changed.
    pub fn handle_hit(&mut self, hit: Hit) -> bool {
        match hit {
            Hit::Tab(t) => {
                self.tab = t;
                self.confirm_clear = false;
                if t != ActiveTab::Drills {
                    self.editor_focus = EditorFocus::None;
                }
                match t {
                    ActiveTab::Practice => {
                        self.status_msg = format!(
                            "{} • {} • {}",
                            self.category.label(),
                            self.duration.label(),
                            match self.phase {
                                SessionPhase::Ready => "Ready — start typing anytime",
                                SessionPhase::Running => "Session active — keep typing",
                                SessionPhase::Finished => "Run finished — Tab to retry",
                            }
                        );
                    }
                    ActiveTab::Analytics => {
                        if self.selected_history_row >= self.history.len().min(6) {
                            self.selected_history_row = 0;
                        }
                        self.status_msg = format!(
                            "Analytics — {} runs logged, peak {} WPM, avg {}.{}% acc",
                            self.history.len(),
                            self.overall_best_wpm(),
                            self.average_acc_x10() / 10,
                            self.average_acc_x10() % 10
                        );
                    }
                    ActiveTab::Drills => {
                        self.clamp_drill_selection();
                        let count = self.filtered_drills().len();
                        self.status_msg = format!(
                            "Drills Studio — {} drills available (Up/Down browse, Ctrl+S save)",
                            count
                        );
                    }
                }
                true
            }
            Hit::HeaderRestart => {
                self.tab = ActiveTab::Practice;
                self.reset_session();
                true
            }
            Hit::Category(idx) => {
                if let Some(cat) = Category::from_index(idx) {
                    self.set_category(cat);
                    true
                } else {
                    false
                }
            }
            Hit::Duration(idx) => {
                if let Some(dur) = DurationMode::from_index(idx) {
                    self.set_duration(dur);
                    true
                } else {
                    false
                }
            }
            Hit::TogglePunct => {
                self.toggle_mode_modifier();
                true
            }
            Hit::PrevSnippet => {
                self.prev_snippet();
                true
            }
            Hit::NextSnippet => {
                self.next_snippet();
                true
            }
            Hit::RestartBtn => {
                self.reset_session();
                true
            }
            Hit::TypingArea => {
                if self.phase == SessionPhase::Finished {
                    self.reset_session();
                } else {
                    self.status_msg = format!(
                        "{} • {} • Focused — start typing anytime",
                        self.category.label(),
                        self.duration.label()
                    );
                }
                true
            }
            Hit::QuickActionPrimary => {
                if self.phase == SessionPhase::Finished {
                    self.reset_session();
                } else {
                    let next_cat = match self.category {
                        Category::Prose => Category::Rust,
                        Category::Rust => Category::Python,
                        Category::Python => Category::Custom,
                        Category::Custom => Category::Prose,
                    };
                    self.set_category(next_cat);
                }
                true
            }
            Hit::QuickActionSecondary => {
                if self.phase == SessionPhase::Finished {
                    self.next_snippet();
                } else {
                    return self.handle_hit(Hit::Tab(ActiveTab::Analytics));
                }
                true
            }
            Hit::HistoryRow(row) => {
                self.select_history_row(row);
                true
            }
            Hit::ClearHistoryBtn => {
                if !self.confirm_clear {
                    self.confirm_clear = true;
                    self.status_msg = String::from("Click 'Confirm Clear' again to erase all saved runs");
                } else {
                    self.history.clear();
                    self.personal_bests = [[0; 4]; 4];
                    self.key_hits = [0; KEY_BUCKETS];
                    self.key_errors = [0; KEY_BUCKETS];
                    self.last_samples_preview.clear();
                    self.selected_history_row = 0;
                    self.confirm_clear = false;
                    self.dirty_stats = true;
                    self.status_msg = String::from("Cleared typing history and personal bests");
                }
                true
            }
            Hit::DrillFilter(f) => {
                self.drill_filter = f.min(4);
                self.selected_drill_row = 0;
                self.drill_scroll = 0;
                let filter_name = match self.drill_filter {
                    0 => "All",
                    1 => "Prose",
                    2 => "Rust",
                    3 => "Python",
                    _ => "Custom",
                };
                let count = self.filtered_drills().len();
                self.status_msg = format!("Filter: {} ({} drills)", filter_name, count);
                true
            }
            Hit::DrillRow(vis_row) => {
                let abs_row = self.drill_scroll.saturating_add(vis_row);
                self.load_drill_into_editor(abs_row);
                true
            }
            Hit::EditorTitle => {
                self.editor_focus = EditorFocus::Title;
                self.status_msg = String::from("Editing drill title (Tab for body, Ctrl+S to save)");
                true
            }
            Hit::EditorBody => {
                self.editor_focus = EditorFocus::Body;
                self.status_msg = String::from("Editing drill text (Ctrl+S to save, Esc to browse)");
                true
            }
            Hit::QuickTemplate(idx) => {
                if let Some(&(title, body)) = QUICK_TEMPLATES.get(idx) {
                    self.editor_title = String::from(title);
                    self.editor_body = String::from(body);
                    self.editing_custom_idx = None;
                    self.editor_focus = EditorFocus::Body;
                    self.status_msg = format!("Loaded template '{}'", title);
                    true
                } else {
                    false
                }
            }
            Hit::SaveCustomBtn => {
                let _ = self.save_custom_drill();
                true
            }
            Hit::PracticeDrillBtn => {
                // If user selected a built-in drill and didn't edit it, launch it directly;
                // otherwise save/launch as Custom drill!
                let list = self.filtered_drills();
                if let Some((cat, idx, title, _, _)) = list.get(self.selected_drill_row).cloned() {
                    let unmodified = match cat {
                        Category::Prose => {
                            title == self.editor_title && PROSE_DRILLS[idx].text == self.editor_body
                        }
                        Category::Rust => {
                            title == self.editor_title && RUST_DRILLS[idx].text == self.editor_body
                        }
                        Category::Python => {
                            title == self.editor_title && PYTHON_DRILLS[idx].text == self.editor_body
                        }
                        Category::Custom => {
                            self.custom_drills
                                .get(idx)
                                .map(|d| d.title == self.editor_title && d.text == self.editor_body)
                                .unwrap_or(false)
                        }
                    };
                    if unmodified {
                        self.category = cat;
                        self.snippet_idx[cat.index()] = idx;
                        self.tab = ActiveTab::Practice;
                        self.editor_focus = EditorFocus::None;
                        self.load_current_passage();
                        return true;
                    }
                }
                if self.save_custom_drill() {
                    self.category = Category::Custom;
                    self.tab = ActiveTab::Practice;
                    self.editor_focus = EditorFocus::None;
                    self.load_current_passage();
                }
                true
            }
            Hit::NewCustomBtn => {
                self.editor_title = String::from("My Custom Drill");
                self.editor_body.clear();
                self.editing_custom_idx = None;
                self.editor_focus = EditorFocus::Body;
                self.status_msg = String::from("Type your custom drill text, then click Save");
                true
            }
        }
    }

    // ── Resilient line-oriented persistence codecs ─────────────────────────

    pub fn serialize_stats(&self) -> String {
        let mut out = String::from("TYPEFLOW_STATS_V1\n");
        for cat in Category::ALL {
            let p = self.personal_bests[cat.index()];
            out.push_str(&format!("PB|{}|{}|{}|{}|{}\n", cat.index(), p[0], p[1], p[2], p[3]));
        }
        for r in &self.history {
            out.push_str(&format!(
                "RUN|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                r.category.index(),
                r.duration.index(),
                r.wpm,
                r.raw_wpm,
                r.acc_x10,
                r.chars,
                r.errors,
                r.elapsed_s,
                r.consistency
            ));
        }
        for b in 0..KEY_BUCKETS {
            if self.key_hits[b] > 0 {
                out.push_str(&format!("KEY|{}|{}|{}\n", b, self.key_hits[b], self.key_errors[b]));
            }
        }
        for s in &self.last_samples_preview {
            out.push_str(&format!("SMP|{}|{}|{}|{}\n", s.second, s.wpm, s.raw_wpm, s.errors));
        }
        out
    }

    pub fn deserialize_stats(&mut self, raw: &str) -> bool {
        let mut lines = raw.lines();
        if lines.next().map(str::trim) != Some("TYPEFLOW_STATS_V1") {
            return false;
        }
        let mut pbs = [[0u32; 4]; 4];
        let mut hist = Vec::new();
        let mut hits = [0u32; KEY_BUCKETS];
        let mut errs = [0u32; KEY_BUCKETS];
        let mut preview = Vec::new();

        for line in lines {
            let parts: Vec<&str> = line.trim().split('|').collect();
            match parts.first().copied() {
                Some("PB") if parts.len() == 6 => {
                    if let (Some(c), Some(a), Some(b), Some(d), Some(e)) = (
                        parse_usize(parts[1]),
                        parse_u32(parts[2]),
                        parse_u32(parts[3]),
                        parse_u32(parts[4]),
                        parse_u32(parts[5]),
                    ) {
                        if c < 4 {
                            pbs[c] = [a, b, d, e];
                        }
                    }
                }
                Some("RUN") if parts.len() == 10 => {
                    if let (
                        Some(cat),
                        Some(dur),
                        Some(wpm),
                        Some(raw_wpm),
                        Some(acc_x10),
                        Some(chars),
                        Some(errors),
                        Some(elapsed_s),
                        Some(consistency),
                    ) = (
                        parse_usize(parts[1]).and_then(Category::from_index),
                        parse_usize(parts[2]).and_then(DurationMode::from_index),
                        parse_u32(parts[3]),
                        parse_u32(parts[4]),
                        parse_u32(parts[5]),
                        parse_u32(parts[6]),
                        parse_u32(parts[7]),
                        parse_u32(parts[8]),
                        parse_u32(parts[9]),
                    ) {
                        hist.push(RunRecord {
                            category: cat,
                            duration: dur,
                            wpm,
                            raw_wpm,
                            acc_x10: acc_x10.min(1000),
                            chars,
                            errors,
                            elapsed_s,
                            consistency: consistency.min(100),
                        });
                    }
                }
                Some("KEY") if parts.len() == 4 => {
                    if let (Some(b), Some(h), Some(e)) = (
                        parse_usize(parts[1]),
                        parse_u32(parts[2]),
                        parse_u32(parts[3]),
                    ) {
                        if b < KEY_BUCKETS {
                            hits[b] = h;
                            errs[b] = e.min(h);
                        }
                    }
                }
                Some("SMP") if parts.len() == 5 => {
                    if let (Some(sec), Some(wpm), Some(raw_wpm), Some(err)) = (
                        parse_u32(parts[1]),
                        parse_u32(parts[2]),
                        parse_u32(parts[3]),
                        parse_u32(parts[4]),
                    ) {
                        preview.push(SecondSample {
                            second: sec,
                            wpm,
                            raw_wpm,
                            errors: err.min(u32::from(u16::MAX)) as u16,
                        });
                    }
                }
                _ => {}
            }
        }

        if hist.len() > MAX_HISTORY {
            let excess = hist.len() - MAX_HISTORY;
            hist.drain(0..excess);
        }
        self.personal_bests = pbs;
        self.history = hist;
        self.key_hits = hits;
        self.key_errors = errs;
        self.last_samples_preview = preview;
        true
    }

    pub fn serialize_custom_drills(&self) -> String {
        let mut out = String::from("TYPEFLOW_DRILLS_V1\n");
        for d in &self.custom_drills {
            let esc_title = escape_field(&d.title);
            let esc_sub = escape_field(&d.subtitle);
            let esc_text = escape_field(&d.text);
            let user_flag = if d.user_created { 1 } else { 0 };
            out.push_str(&format!("DRILL|{}|{}|{}|{}\n", user_flag, esc_title, esc_sub, esc_text));
        }
        out
    }

    pub fn deserialize_custom_drills(&mut self, raw: &str) -> bool {
        let mut lines = raw.lines();
        if lines.next().map(str::trim) != Some("TYPEFLOW_DRILLS_V1") {
            return false;
        }
        let mut loaded = Vec::new();
        for line in lines {
            let parts: Vec<&str> = line.split('|').collect();
            if parts.len() == 5 && parts[0] == "DRILL" {
                let user_created = parts[1] == "1";
                let title = unescape_field(parts[2]);
                let subtitle = unescape_field(parts[3]);
                let text = normalize_drill_text(&unescape_field(parts[4]));
                if !title.is_empty() && text.len() >= 8 {
                    loaded.push(Drill {
                        title,
                        subtitle,
                        text,
                        user_created,
                    });
                }
            }
        }
        if loaded.is_empty() {
            return false;
        }
        loaded.truncate(MAX_CUSTOM_DRILLS);
        self.custom_drills = loaded;
        true
    }
}

pub fn char_bucket(ch: char) -> Option<usize> {
    let lower = ch.to_ascii_lowercase();
    let code = lower as u32;
    if (32..128).contains(&code) {
        Some((code - 32) as usize)
    } else {
        None
    }
}

fn parse_u32(s: &str) -> Option<u32> {
    s.trim().parse::<u32>().ok()
}

fn parse_usize(s: &str) -> Option<usize> {
    s.trim().parse::<usize>().ok()
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '|' => out.push_str("\\p"),
            _ => out.push(ch),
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
                Some('n') => out.push('\n'),
                Some('p') => out.push('|'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => break,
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
    use crate::layout::*;
    use gui_core::Rect;

    #[test]
    fn test_initial_state_seeded_and_lowercase_prose_ready() {
        let eng = TypeFlowEngine::new();
        assert_eq!(eng.tab, ActiveTab::Practice);
        assert_eq!(eng.category, Category::Prose);
        assert_eq!(eng.duration, DurationMode::Sec30);
        assert_eq!(eng.phase, SessionPhase::Ready);
        assert!(!eng.punct_enabled);
        assert!(eng.history.len() >= 6);
        assert!(eng.overall_best_wpm() >= 80);
        let prefix: String = eng.target.iter().take(16).collect();
        assert_eq!(prefix, "the quiet rhythm");
    }

    #[test]
    fn test_typing_wpm_accuracy_and_completion() {
        let mut eng = TypeFlowEngine::new();
        eng.set_duration(DurationMode::Full);
        // Set a short 25-char target ("hello world hello world!!")
        eng.target = "hello world hello world ok".chars().collect();
        eng.reset_session();

        let t0: u64 = 1_000_000_000;
        let expected: Vec<char> = eng.target.clone();
        // Type 26 chars over 5.2 seconds (= 60 WPM exact: 26/5 / (5.2/60) = 60.0 WPM)
        for (i, ch) in expected.iter().copied().enumerate() {
            let now = t0 + (i as u64 + 1) * 200_000_000;
            eng.type_char(ch, now);
        }
        assert_eq!(eng.phase, SessionPhase::Finished);
        assert_eq!(eng.accuracy_x10(), 1000);
        assert_eq!(eng.total_errors, 0);
        assert_eq!(eng.correct_chars(), expected.len() as u32);
        // 26 chars in 5000 ms (from first keystroke at t0+200ms to last at t0+5200ms = 5000ms):
        // 26 * 120_000 / 5000 = 624 => 62.4 WPM
        let wpm_x10 = eng.current_wpm_x10(t0 + 5_200_000_000);
        assert_eq!(wpm_x10, 624);
    }

    #[test]
    fn test_error_tracking_and_backspace_preserves_accuracy_penalty() {
        let mut eng = TypeFlowEngine::new();
        eng.target = "rust code".chars().collect();
        eng.reset_session();

        let t0 = 10_000_000_000u64;
        eng.type_char('r', t0);
        eng.type_char('x', t0 + 100_000_000); // wrong! expected 'u'
        assert_eq!(eng.total_errors, 1);
        assert_eq!(eng.current_uncorrected_errors(), 1);
        assert_eq!(eng.accuracy_x10(), 500); // 1/2 = 50.0%

        // Backspace fixes typed buffer, but historical error remains in accuracy (Monkeytype behavior)
        assert!(eng.backspace(false));
        assert_eq!(eng.current_uncorrected_errors(), 0);
        eng.type_char('u', t0 + 200_000_000);
        eng.type_char('s', t0 + 300_000_000);
        eng.type_char('t', t0 + 400_000_000);
        assert_eq!(eng.total_keystrokes, 5);
        assert_eq!(eng.total_errors, 1);
        assert_eq!(eng.accuracy_x10(), 800); // 4/5 = 80.0%
    }

    #[test]
    fn test_ctrl_backspace_word_delete() {
        let mut eng = TypeFlowEngine::new();
        eng.target = "the quiet rhythm".chars().collect();
        eng.reset_session();
        let t0 = 5_000_000_000u64;
        for (i, ch) in "the qui".chars().enumerate() {
            eng.type_char(ch, t0 + i as u64 * 100_000_000);
        }
        assert_eq!(eng.typed.len(), 7);
        assert!(eng.backspace(true));
        let remaining: String = eng.typed.iter().collect();
        assert_eq!(remaining, "the ");
    }

    #[test]
    fn test_countdown_timer_auto_finishes_and_samples_curve() {
        let mut eng = TypeFlowEngine::new();
        eng.set_duration(DurationMode::Sec15);
        let t0 = 1_000_000_000u64;
        let sample_chars: Vec<char> = eng.target.iter().take(20).copied().collect();
        for (i, ch) in sample_chars.into_iter().enumerate() {
            eng.type_char(ch, t0 + (i as u64) * 500_000_000);
        }
        assert_eq!(eng.phase, SessionPhase::Running);
        assert!(!eng.samples.is_empty());
        assert_eq!(eng.remaining_secs(t0 + 10_000_000_000), Some(5));

        // Advance past 15s limit
        assert!(eng.tick(t0 + 15_100_000_000));
        assert_eq!(eng.phase, SessionPhase::Finished);
        assert_eq!(eng.remaining_secs(t0 + 16_000_000_000), Some(0));
    }

    #[test]
    fn test_code_mode_enter_auto_skips_indentation_and_backspace_reverts() {
        let mut eng = TypeFlowEngine::new();
        eng.set_category(Category::Rust);
        eng.target = "fn a() {\n  ok\n}".chars().collect();
        eng.reset_session();
        let t0 = 2_000_000_000u64;
        for (i, ch) in "fn a() {".chars().enumerate() {
            eng.type_char(ch, t0 + i as u64 * 50_000_000);
        }
        eng.type_char('\n', t0 + 500_000_000);
        // Should have matched '\n' AND auto-skipped the 2 leading spaces!
        assert_eq!(eng.typed.len(), 11);
        assert_eq!(eng.target[eng.typed.len()], 'o');
        assert_eq!(eng.auto_skipped[9], true);
        assert_eq!(eng.auto_skipped[10], true);
        // Backspace removes the auto-skipped spaces AND the newline cleanly
        assert!(eng.backspace(false));
        assert_eq!(eng.typed.len(), 8);
    }

    #[test]
    fn test_punct_toggle_transforms_prose() {
        let mut eng = TypeFlowEngine::new();
        assert!(!eng.punct_enabled);
        assert!(eng.target.iter().all(|c| !c.is_ascii_uppercase() && *c != '.' && *c != ','));
        eng.toggle_punct();
        assert!(eng.punct_enabled);
        assert!(eng.target.iter().any(|c| c.is_ascii_uppercase()));
        assert!(eng.target.iter().any(|c| *c == '.'));
    }

    #[test]
    fn test_stats_and_custom_drills_roundtrip_serialization() {
        let mut eng = TypeFlowEngine::new();
        eng.personal_bests[Category::Rust.index()][DurationMode::Sec60.index()] = 93;
        eng.editor_title = String::from("Pipe | Test\\1");
        eng.editor_body = String::from("line one | a\nline two \\ b");
        assert!(eng.save_custom_drill());

        let stats_blob = eng.serialize_stats();
        let drills_blob = eng.serialize_custom_drills();

        let mut restored = TypeFlowEngine::new();
        assert!(restored.deserialize_stats(&stats_blob));
        assert!(restored.deserialize_custom_drills(&drills_blob));

        assert_eq!(
            restored.personal_bests[Category::Rust.index()][DurationMode::Sec60.index()],
            93
        );
        assert_eq!(restored.history.len(), eng.history.len());
        let last_drill = restored.custom_drills.last().expect("saved drill");
        assert_eq!(last_drill.title, "Pipe | Test\\1");
        assert_eq!(last_drill.text, "line one | a\nline two \\ b");

        // Corrupt input is rejected cleanly without panicking
        assert!(!restored.deserialize_stats("GARBAGE\nPB|999|abc\n"));
        assert!(!restored.deserialize_custom_drills("BROKEN"));
    }

    #[test]
    fn test_layout_hit_testing_and_no_overlaps() {
        // Verify all tabs, category pills, duration pills fit inside 820x560 and don't overlap
        let win = Rect::new(0, 0, WIN_W as i32, WIN_H as i32);
        let practice_controls = [
            tab_rect(ActiveTab::Practice),
            tab_rect(ActiveTab::Analytics),
            tab_rect(ActiveTab::Drills),
            header_restart_rect(),
            category_rect(0),
            category_rect(1),
            category_rect(2),
            category_rect(3),
            duration_rect(0),
            duration_rect(1),
            duration_rect(2),
            duration_rect(3),
            punct_toggle_rect(),
            prev_snippet_rect(),
            next_snippet_rect(),
            restart_btn_rect(),
            typing_card_rect(),
            practice_chart_card_rect(),
            practice_side_card_rect(),
        ];
        for (i, &r) in practice_controls.iter().enumerate() {
            assert_eq!(r.intersect(win), r, "rect {} out of window bounds: {:?}", i, r);
            for (j, &other) in practice_controls.iter().enumerate().skip(i + 1) {
                assert!(
                    r.intersect(other).is_empty(),
                    "overlap between rect {} ({:?}) and {} ({:?})",
                    i,
                    r,
                    j,
                    other
                );
            }
        }
        // Verify exact hit-testing for 60s pill & Analytics tab
        let dur60 = duration_rect(2);
        let cx = (dur60.left + dur60.right) / 2;
        let cy = (dur60.top + dur60.bottom) / 2;
        assert_eq!(hit_test(ActiveTab::Practice, cx, cy, 8, 10), Some(Hit::Duration(2)));

        let atab = tab_rect(ActiveTab::Analytics);
        assert_eq!(
            hit_test(
                ActiveTab::Practice,
                (atab.left + atab.right) / 2,
                (atab.top + atab.bottom) / 2,
                8,
                10
            ),
            Some(Hit::Tab(ActiveTab::Analytics))
        );
    }

    #[test]
    fn test_weakest_keys_and_clear_confirmation_flow() {
        let mut eng = TypeFlowEngine::new();
        let weak = eng.weakest_keys(4);
        assert_eq!(weak.len(), 4);
        assert!(weak[0].acc_x10 <= weak[1].acc_x10);

        // Two-click clear safety
        assert!(!eng.confirm_clear);
        eng.handle_hit(Hit::ClearHistoryBtn);
        assert!(eng.confirm_clear);
        assert!(!eng.history.is_empty());
        eng.handle_hit(Hit::ClearHistoryBtn);
        assert!(!eng.confirm_clear);
        assert!(eng.history.is_empty());
        assert_eq!(eng.overall_best_wpm(), 0);
    }

    #[test]
    fn test_auto_indent_toggle_and_drill_scroll_navigation() {
        let mut eng = TypeFlowEngine::new();
        eng.set_category(Category::Rust);
        eng.target = "fn a() {\n  ok\n}".chars().collect();
        eng.reset_session();
        assert!(eng.auto_indent);

        // Disable auto-indent via Hit::TogglePunct in code mode
        assert!(eng.handle_hit(Hit::TogglePunct));
        assert!(!eng.auto_indent);

        let t0 = 3_000_000_000u64;
        for (i, ch) in "fn a() {".chars().enumerate() {
            eng.type_char(ch, t0 + i as u64 * 50_000_000);
        }
        eng.type_char('\n', t0 + 500_000_000);
        // With auto-indent OFF, Enter only consumes '\n' and does NOT skip leading spaces!
        assert_eq!(eng.typed.len(), 9);
        assert_eq!(eng.target[eng.typed.len()], ' ');

        // Drills scrolling reaches all 18 drills in "All" filter
        eng.handle_hit(Hit::Tab(ActiveTab::Drills));
        let total = eng.filtered_drills().len();
        assert!(total > DRILL_VISIBLE_ROWS);
        for _ in 0..total {
            eng.move_drill_selection(1);
        }
        assert_eq!(eng.selected_drill_row, total - 1);
        assert_eq!(eng.drill_scroll, total - DRILL_VISIBLE_ROWS);

        // Saving too-short custom drill returns true from handle_hit so error status paints
        eng.handle_hit(Hit::NewCustomBtn);
        eng.editor_body = String::from("short");
        assert!(eng.handle_hit(Hit::SaveCustomBtn));
        assert!(eng.status_msg.contains("at least 12"));

        // Analytics header and first history row do not overlap
        assert!(analytics_runs_header_rect()
            .intersect(analytics_run_row_rect(0))
            .is_empty());
        assert_eq!(
            analytics_run_row_rect(5).intersect(analytics_runs_rect()),
            analytics_run_row_rect(5)
        );
        assert_eq!(
            analytics_clear_btn_rect().intersect(analytics_heatmap_rect()),
            analytics_clear_btn_rect()
        );
    }
}
