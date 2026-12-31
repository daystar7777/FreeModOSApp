//! RegexLab — Document state, 24-level Undo/Redo history, live regex execution,
//! unit test runner, RFC 4180 CSV & Markdown Report exports, and lossless `.regex.json`
//! round-trip persistence via `studio_io::FsBackend`.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::presets::{
    preset_test_cases, presets, PresetDef, TestCase, CHEAT_ENTRIES, PRESET_COUNT, QUICK_CHIPS,
    REDOS_PATTERN, REDOS_TEXT,
};
use crate::regex::{
    apply_replacement, CompiledRegex, ExplainStep, MatchRecord, RegexFlags, ReplaceResult,
    RunStatus, MAX_STEPS,
};

pub const MAX_UNDO: usize = 24;
pub const CSV_EXPORT_PATH: &str = "/home/regex_matches.csv";
pub const MD_EXPORT_PATH: &str = "/home/regex_report.md";
pub const DEFAULT_PROJECT_PATH: &str = "/home/regexlab.regex.json";

/// Cross-target monotonic/wall timestamp in milliseconds (pure integer, zero float).
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
    Pattern,
    TestText,
    Replace,
    TestCase(usize), // 0..4
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Groups = 0,
    Explain = 1,
    Tests = 2,
    Cheat = 3,
}

impl InspectorTab {
    pub const ALL: [InspectorTab; 4] = [
        InspectorTab::Groups,
        InspectorTab::Explain,
        InspectorTab::Tests,
        InspectorTab::Cheat,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Groups => "Groups",
            Self::Explain => "Explain",
            Self::Tests => "Tests",
            Self::Cheat => "Cheat",
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Groups,
            1 => Self::Explain,
            2 => Self::Tests,
            _ => Self::Cheat,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestEval {
    pub actual_match: bool,
    pub passed: bool,
    pub step_limit_hit: bool,
    pub steps: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    preset_idx: Option<usize>,
    preset_name: String,
    pattern: String,
    flags: RegexFlags,
    test_text: String,
    replacement: String,
    tests: Vec<TestCase>,
}

pub struct RegexDocument {
    pub preset_idx: Option<usize>,
    pub preset_name: String,
    pub pattern: String,
    pub flags: RegexFlags,
    pub test_text: String,
    pub replacement: String,
    pub tests: Vec<TestCase>,
    pub file_path: String,

    // Compiled & evaluated outputs
    pub compile_error: Option<(usize, String)>,
    pub opcode_count: usize,
    pub group_count: usize,
    pub matches: Vec<MatchRecord>,
    pub steps: usize,
    pub run_status: RunStatus,
    pub explain_steps: Vec<ExplainStep>,
    pub replace_result: ReplaceResult,
    pub test_evals: Vec<TestEval>,

    // Navigation & UI state
    pub focus: FocusField,
    pub active_tab: InspectorTab,
    pub selected_match: usize,
    pub selected_group: usize,
    pub selected_explain: usize,
    pub text_scroll: usize,
    pub explain_scroll: usize,
    pub status: String,
    pub sem_log: SemanticLogger,

    // 24-level Undo / Redo history
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl RegexDocument {
    pub fn new() -> Self {
        let all = presets();
        let p = &all[0];
        let mut doc = Self {
            preset_idx: Some(0),
            preset_name: String::from(p.full_name),
            pattern: String::from(p.pattern),
            flags: p.flags,
            test_text: String::from(p.test_text),
            replacement: String::from(p.replacement),
            tests: preset_test_cases(p),
            file_path: String::from(DEFAULT_PROJECT_PATH),
            compile_error: None,
            opcode_count: 0,
            group_count: 0,
            matches: Vec::new(),
            steps: 0,
            run_status: RunStatus::Ok,
            explain_steps: Vec::new(),
            replace_result: ReplaceResult {
                output: String::new(),
                per_match: Vec::new(),
                replaced_spans: Vec::new(),
            },
            test_evals: Vec::new(),
            focus: FocusField::Pattern,
            active_tab: InspectorTab::Groups,
            selected_match: 0,
            selected_group: 0,
            selected_explain: 0,
            text_scroll: 0,
            explain_scroll: 0,
            status: String::new(),
            sem_log: SemanticLogger::new("regexlab"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.recompute();
        doc.status = format!(
            "Ready — {} matches ({} groups) in {} steps | {}/{} tests PASS",
            doc.matches.len(),
            doc.group_count,
            doc.steps,
            doc.tests_passed(),
            doc.tests.len()
        );
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "regexlab",
            &format!(
                "matches={} groups={} tests={}/{}",
                doc.matches.len(),
                doc.group_count,
                doc.tests_passed(),
                doc.tests.len()
            ),
        );
        doc
    }

    pub fn capture_snapshot(&self) -> Snapshot {
        Snapshot {
            preset_idx: self.preset_idx,
            preset_name: self.preset_name.clone(),
            pattern: self.pattern.clone(),
            flags: self.flags,
            test_text: self.test_text.clone(),
            replacement: self.replacement.clone(),
            tests: self.tests.clone(),
        }
    }

    pub fn commit_snapshot(&mut self, snap: Snapshot) {
        if self.undo_stack.last() == Some(&snap) {
            return;
        }
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    fn apply_snapshot(&mut self, snap: Snapshot) {
        self.preset_idx = snap.preset_idx;
        self.preset_name = snap.preset_name;
        self.pattern = snap.pattern;
        self.flags = snap.flags;
        self.test_text = snap.test_text;
        self.replacement = snap.replacement;
        self.tests = snap.tests;
        self.recompute();
    }

    pub fn push_undo(&mut self) {
        let snap = self.capture_snapshot();
        if self.undo_stack.last() == Some(&snap) {
            return;
        }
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
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.capture_snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.apply_snapshot(prev);
        self.status = format!(
            "Undo ({} remaining) — {} matches in {} steps",
            self.undo_stack.len(),
            self.matches.len(),
            self.steps
        );
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.capture_snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.apply_snapshot(next);
        self.status = format!(
            "Redo ({} remaining) — {} matches in {} steps",
            self.redo_stack.len(),
            self.matches.len(),
            self.steps
        );
        true
    }

    pub fn recompute(&mut self) {
        match CompiledRegex::compile(&self.pattern, self.flags) {
            Ok(compiled) => {
                self.compile_error = None;
                self.opcode_count = compiled.opcode_count();
                self.group_count = compiled.group_count;
                self.explain_steps = compiled.explain();

                let out = compiled.execute(&self.test_text);
                self.matches = out.matches;
                self.steps = out.steps;
                self.run_status = out.status;
                if self.run_status == RunStatus::StepLimitExceeded {
                    self.sem_log.log_error(
                        now_ms(),
                        0,
                        "regex.step_limit",
                        "engine",
                        &format!("halted at {} steps (ReDoS guard)", self.steps),
                    );
                }
                self.replace_result =
                    apply_replacement(&self.test_text, &self.matches, &self.replacement);

                // Evaluate all unit test assertions against the active pattern
                self.test_evals.clear();
                for tc in &self.tests {
                    let (matched, st, steps) = compiled.is_match(&tc.input);
                    let limit_hit = st == RunStatus::StepLimitExceeded;
                    let passed = !limit_hit && (matched == tc.expect_match);
                    self.test_evals.push(TestEval {
                        actual_match: matched,
                        passed,
                        step_limit_hit: limit_hit,
                        steps,
                    });
                }

                if self.matches.is_empty() {
                    self.selected_match = 0;
                } else if self.selected_match >= self.matches.len() {
                    self.selected_match = self.matches.len() - 1;
                }
                if self.selected_group > self.group_count {
                    self.selected_group = 0;
                }
                if self.selected_explain >= self.explain_steps.len() {
                    self.selected_explain = 0;
                }
                if self.explain_scroll >= self.explain_steps.len() {
                    self.explain_scroll = 0;
                }
            }
            Err(err) => {
                self.compile_error = Some((err.offset, err.message.clone()));
                self.opcode_count = 0;
                self.group_count = 0;
                self.matches.clear();
                self.steps = 0;
                self.run_status = RunStatus::Ok;
                self.explain_steps.clear();
                self.replace_result = ReplaceResult {
                    output: self.test_text.clone(),
                    per_match: Vec::new(),
                    replaced_spans: Vec::new(),
                };
                self.test_evals = self
                    .tests
                    .iter()
                    .map(|_| TestEval {
                        actual_match: false,
                        passed: false,
                        step_limit_hit: false,
                        steps: 0,
                    })
                    .collect();
                self.selected_match = 0;
                self.selected_group = 0;
                self.selected_explain = 0;
                self.status = format!("Syntax error @{}: {}", err.offset, err.message);
                self.sem_log.log_error(
                    now_ms(),
                    0,
                    "regex.syntax",
                    "pattern",
                    &format!("@{}: {}", err.offset, err.message),
                );
            }
        }
    }

    pub fn update_status_summary(&mut self) {
        if let Some((off, ref msg)) = self.compile_error {
            self.status = format!("Syntax error @{off}: {msg}");
        } else if self.run_status == RunStatus::StepLimitExceeded {
            self.status = format!(
                "Step Limit Guard! Halted at {} steps (max {}) — ReDoS prevented",
                self.steps, MAX_STEPS
            );
        } else {
            self.status = format!(
                "{} matches ({} groups) in {} steps | /{}/{} | {}/{} tests PASS",
                self.matches.len(),
                self.group_count,
                self.steps,
                truncate_chars(&self.pattern, 24),
                self.flags.as_str(),
                self.tests_passed(),
                self.tests.len()
            );
        }
    }

    pub fn tests_passed(&self) -> usize {
        self.test_evals.iter().filter(|e| e.passed).count()
    }

    pub fn load_preset(&mut self, idx: usize) {
        let all = presets();
        let pi = idx.min(PRESET_COUNT - 1);
        let p: &PresetDef = &all[pi];
        self.push_undo();
        self.preset_idx = Some(pi);
        self.preset_name = String::from(p.full_name);
        self.pattern = String::from(p.pattern);
        self.flags = p.flags;
        self.test_text = String::from(p.test_text);
        self.replacement = String::from(p.replacement);
        self.tests = preset_test_cases(p);
        self.selected_match = 0;
        self.selected_group = 0;
        self.text_scroll = 0;
        self.explain_scroll = 0;
        self.recompute();
        self.status = format!(
            "Loaded preset '{}' — {} matches in {} steps",
            p.short_name,
            self.matches.len(),
            self.steps
        );
    }

    pub fn load_redos_demo(&mut self) {
        self.push_undo();
        self.preset_idx = None;
        self.preset_name = String::from("ReDoS Step Limit Guard Demo");
        self.pattern = String::from(REDOS_PATTERN);
        self.flags = RegexFlags {
            global: true,
            ignore_case: false,
            multiline: true,
            dot_all: false,
        };
        self.test_text = String::from(REDOS_TEXT);
        self.replacement = String::from("[$0]");
        self.selected_match = 0;
        self.text_scroll = 0;
        self.recompute();
        self.update_status_summary();
    }

    pub fn reset_current_preset(&mut self) {
        let idx = self.preset_idx.unwrap_or(0);
        self.load_preset(idx);
    }

    pub fn clear_workspace(&mut self) {
        self.push_undo();
        self.preset_idx = None;
        self.preset_name = String::from("Custom Workspace");
        self.pattern.clear();
        self.test_text.clear();
        self.replacement.clear();
        self.selected_match = 0;
        self.text_scroll = 0;
        self.recompute();
        self.status = String::from("Cleared pattern, test text, and replacement");
    }

    pub fn set_pattern(&mut self, value: &str) {
        if self.pattern == value {
            return;
        }
        self.push_undo();
        self.pattern = String::from(value);
        self.recompute();
        self.update_status_summary();
    }

    pub fn append_pattern_snippet(&mut self, snippet: &str) {
        if snippet == REDOS_PATTERN {
            self.load_redos_demo();
            return;
        }
        self.push_undo();
        self.pattern.push_str(snippet);
        self.recompute();
        self.status = format!(
            "Inserted '{}' -> {} matches in {} steps",
            snippet,
            self.matches.len(),
            self.steps
        );
    }

    pub fn insert_quick_chip(&mut self, idx: usize) {
        if let Some((tok, _)) = QUICK_CHIPS.get(idx) {
            self.append_pattern_snippet(tok);
        }
    }

    pub fn insert_cheat_entry(&mut self, idx: usize) {
        if let Some(entry) = CHEAT_ENTRIES.get(idx) {
            self.append_pattern_snippet(entry.token);
        }
    }

    pub fn set_test_text(&mut self, value: &str) {
        if self.test_text == value {
            return;
        }
        self.push_undo();
        self.test_text = String::from(value);
        self.text_scroll = 0;
        self.recompute();
        self.update_status_summary();
    }

    pub fn set_replacement(&mut self, value: &str) {
        if self.replacement == value {
            return;
        }
        self.push_undo();
        self.replacement = String::from(value);
        self.recompute();
        self.status = format!("Updated replacement template: {}", self.replacement);
    }

    pub fn apply_replacement_to_text(&mut self) {
        if self.matches.is_empty() {
            self.status = String::from("No matches to replace");
            return;
        }
        self.push_undo();
        let replaced_n = self.matches.len();
        self.test_text = self.replace_result.output.clone();
        self.text_scroll = 0;
        self.recompute();
        self.status = format!("Applied replacement across {replaced_n} matches (Ctrl+Z to undo)");
    }

    pub fn toggle_flag(&mut self, flag_idx: usize) {
        self.push_undo();
        match flag_idx {
            0 => self.flags.global = !self.flags.global,
            1 => self.flags.ignore_case = !self.flags.ignore_case,
            2 => self.flags.multiline = !self.flags.multiline,
            _ => self.flags.dot_all = !self.flags.dot_all,
        }
        self.recompute();
        self.update_status_summary();
    }

    /// Set or modify flags via spec string: e.g. `"gims"`, `"none"`, `"+i"`, `"-g"`, `"toggle:m"`.
    pub fn set_flags_spec(&mut self, raw: &str) -> bool {
        let s = raw.trim();
        if s.is_empty() {
            return false;
        }
        let mut next = self.flags;
        if let Some(rest) = s.strip_prefix('+') {
            if rest.is_empty() {
                return false;
            }
            for ch in rest.chars() {
                match ch.to_ascii_lowercase() {
                    'g' => next.global = true,
                    'i' => next.ignore_case = true,
                    'm' => next.multiline = true,
                    's' => next.dot_all = true,
                    _ => return false,
                }
            }
        } else if let Some(rest) = s.strip_prefix('-') {
            if rest.is_empty() {
                return false;
            }
            for ch in rest.chars() {
                match ch.to_ascii_lowercase() {
                    'g' => next.global = false,
                    'i' => next.ignore_case = false,
                    'm' => next.multiline = false,
                    's' => next.dot_all = false,
                    _ => return false,
                }
            }
        } else if let Some(rest) = s.strip_prefix("toggle:").or_else(|| s.strip_prefix("toggle ")) {
            let r = rest.trim();
            if r.is_empty() {
                return false;
            }
            for ch in r.chars() {
                match ch.to_ascii_lowercase() {
                    'g' => next.global = !next.global,
                    'i' => next.ignore_case = !next.ignore_case,
                    'm' => next.multiline = !next.multiline,
                    's' => next.dot_all = !next.dot_all,
                    _ => return false,
                }
            }
        } else if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("clear") {
            next = RegexFlags {
                global: false,
                ignore_case: false,
                multiline: false,
                dot_all: false,
            };
        } else {
            next = RegexFlags {
                global: false,
                ignore_case: false,
                multiline: false,
                dot_all: false,
            };
            for ch in s.chars() {
                match ch.to_ascii_lowercase() {
                    'g' => next.global = true,
                    'i' => next.ignore_case = true,
                    'm' => next.multiline = true,
                    's' => next.dot_all = true,
                    _ => return false,
                }
            }
        }
        self.push_undo();
        self.flags = next;
        self.recompute();
        self.update_status_summary();
        true
    }

    pub fn select_match(&mut self, idx: usize) {
        if self.matches.is_empty() {
            self.selected_match = 0;
            return;
        }
        self.selected_match = idx.min(self.matches.len() - 1);
        let m = &self.matches[self.selected_match];
        self.status = format!(
            "Match #{}/{} at L{}:C{} [{}..{}] \"{}\"",
            self.selected_match + 1,
            self.matches.len(),
            m.line,
            m.col,
            m.byte_start,
            m.byte_end,
            truncate_chars(m.full_text(), 36)
        );
    }

    pub fn next_match(&mut self) {
        if self.matches.is_empty() {
            self.status = String::from("No matches to navigate");
            return;
        }
        let next = (self.selected_match + 1) % self.matches.len();
        self.select_match(next);
    }

    pub fn prev_match(&mut self) {
        if self.matches.is_empty() {
            self.status = String::from("No matches to navigate");
            return;
        }
        let prev = if self.selected_match == 0 {
            self.matches.len() - 1
        } else {
            self.selected_match - 1
        };
        self.select_match(prev);
    }

    pub fn select_group(&mut self, g: usize) {
        self.selected_group = g.min(self.group_count);
        if let Some(m) = self.matches.get(self.selected_match) {
            if let Some(val) = m.group_text(self.selected_group) {
                self.status = format!(
                    "Group ${} (Match #{}): \"{}\"",
                    self.selected_group,
                    self.selected_match + 1,
                    truncate_chars(val, 42)
                );
            } else {
                self.status = format!("Group ${}: <unmatched>", self.selected_group);
            }
        }
    }

    pub fn scroll_text(&mut self, delta: i32) -> bool {
        let total = self.test_text.split('\n').count();
        let max_scroll = total.saturating_sub(1);
        let next = if delta < 0 {
            self.text_scroll.saturating_sub((-delta) as usize)
        } else {
            self.text_scroll.saturating_add(delta as usize).min(max_scroll)
        };
        if next != self.text_scroll {
            self.text_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn scroll_text_cmd(&mut self, dir: &str) -> bool {
        let total = self.test_text.split('\n').count();
        let max_scroll = total.saturating_sub(1);
        let s = dir.trim();
        if s.is_empty() {
            return false;
        }
        let next = if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
            self.text_scroll.saturating_sub(2)
        } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
            self.text_scroll.saturating_add(2).min(max_scroll)
        } else if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pageup") {
            self.text_scroll.saturating_sub(6)
        } else if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pagedown") {
            self.text_scroll.saturating_add(6).min(max_scroll)
        } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            0
        } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            max_scroll
        } else if let Some(v) =
            app_semantic::parse_adjust_delta(s, self.text_scroll as i32, 2, 0, max_scroll as i32)
        {
            v.max(0) as usize
        } else {
            return false;
        };
        self.text_scroll = next;
        true
    }

    pub fn scroll_explain(&mut self, delta: i32) -> bool {
        let max_scroll = self.explain_steps.len().saturating_sub(1);
        let next = if delta < 0 {
            self.explain_scroll.saturating_sub((-delta) as usize)
        } else {
            self.explain_scroll
                .saturating_add(delta as usize)
                .min(max_scroll)
        };
        if next != self.explain_scroll {
            self.explain_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn scroll_explain_cmd(&mut self, dir: &str) -> bool {
        let max_scroll = self.explain_steps.len().saturating_sub(1);
        let s = dir.trim();
        if s.is_empty() {
            return false;
        }
        let next = if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
            self.explain_scroll.saturating_sub(3)
        } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
            self.explain_scroll.saturating_add(3).min(max_scroll)
        } else if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pageup") {
            self.explain_scroll.saturating_sub(8)
        } else if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pagedown") {
            self.explain_scroll.saturating_add(8).min(max_scroll)
        } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            0
        } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            max_scroll
        } else if let Some(v) =
            app_semantic::parse_adjust_delta(s, self.explain_scroll as i32, 3, 0, max_scroll as i32)
        {
            v.max(0) as usize
        } else {
            return false;
        };
        self.explain_scroll = next;
        true
    }

    pub fn toggle_test_expect(&mut self, idx: usize) {
        if idx >= self.tests.len() {
            return;
        }
        self.push_undo();
        self.tests[idx].expect_match = !self.tests[idx].expect_match;
        self.recompute();
        let exp = if self.tests[idx].expect_match {
            "Expect Match"
        } else {
            "Expect No Match"
        };
        self.status = format!(
            "Test #{} -> {exp} ({}/{} PASS)",
            idx + 1,
            self.tests_passed(),
            self.tests.len()
        );
    }

    pub fn set_test_input(&mut self, idx: usize, val: &str) {
        if idx >= self.tests.len() {
            return;
        }
        if self.tests[idx].input == val {
            return;
        }
        self.push_undo();
        self.tests[idx].input = String::from(val);
        self.recompute();
        self.status = format!(
            "Updated Test #{} ({}/{} PASS)",
            idx + 1,
            self.tests_passed(),
            self.tests.len()
        );
    }

    pub fn load_test_into_editor(&mut self, idx: usize) {
        let Some(tc) = self.tests.get(idx) else {
            return;
        };
        let inp = tc.input.clone();
        self.set_test_text(&inp);
        self.status = format!("Loaded Test #{} into test text editor", idx + 1);
    }

    pub fn reset_tests_from_preset(&mut self) {
        let pi = self.preset_idx.unwrap_or(0);
        let all = presets();
        self.push_undo();
        self.tests = preset_test_cases(&all[pi]);
        self.recompute();
        self.status = format!(
            "Restored {} preset unit tests ({}/{} PASS)",
            self.tests.len(),
            self.tests_passed(),
            self.tests.len()
        );
    }

    pub fn run_all_tests(&mut self) {
        self.recompute();
        self.status = format!(
            "Ran {} unit assertions: {}/{} PASS",
            self.tests.len(),
            self.tests_passed(),
            self.tests.len()
        );
    }

    pub fn selected_match_record(&self) -> Option<&MatchRecord> {
        self.matches.get(self.selected_match)
    }

    /// Match chip paging offset so the selected match is always visible among 6 chips.
    pub fn match_chip_offset(&self) -> usize {
        if self.selected_match >= 6 {
            self.selected_match - 5
        } else {
            0
        }
    }

    // ========================================================================
    // Exports: CSV, Markdown Report, and Lossless `.regex.json`
    // ========================================================================

    pub fn build_csv(&self) -> String {
        let mut out = String::from("match_index,line,col,byte_start,byte_end,full_match");
        for g in 1..=self.group_count {
            out.push_str(&format!(",group_{g}"));
        }
        out.push_str(",replacement\n");

        for (i, m) in self.matches.iter().enumerate() {
            out.push_str(&format!(
                "{},{},{},{},{},{}",
                i + 1,
                m.line,
                m.col,
                m.byte_start,
                m.byte_end,
                csv_escape(m.full_text())
            ));
            for g in 1..=self.group_count {
                let val = m.group_text(g).unwrap_or("");
                out.push(',');
                out.push_str(&csv_escape(val));
            }
            let rep = self
                .replace_result
                .per_match
                .get(i)
                .map(|s| s.as_str())
                .unwrap_or("");
            out.push(',');
            out.push_str(&csv_escape(rep));
            out.push('\n');
        }
        out
    }

    pub fn build_markdown_report(&self) -> String {
        let mut out = String::new();
        out.push_str("# RegexLab Pattern & Match Report\n\n");
        out.push_str(&format!("- **Preset**: {}\n", self.preset_name));
        out.push_str(&format!("- **Pattern**: `/{}/{}`\n", self.pattern, self.flags.as_str()));
        out.push_str(&format!("- **Replacement**: `{}`\n", self.replacement));
        let status_lbl = if let Some((off, ref e)) = self.compile_error {
            format!("Syntax Error @{off}: {e}")
        } else {
            match self.run_status {
                RunStatus::Ok => String::from("OK"),
                RunStatus::StepLimitExceeded => {
                    format!("Step Limit Guard (halted at {} / {} steps)", self.steps, MAX_STEPS)
                }
                RunStatus::MatchCapReached => String::from("Match Cap Reached"),
            }
        };
        out.push_str(&format!("- **Engine Status**: {status_lbl}\n"));
        out.push_str(&format!(
            "- **Telemetry**: {} matches, {} capture groups, {} opcodes, {} steps\n\n",
            self.matches.len(),
            self.group_count,
            self.opcode_count,
            self.steps
        ));

        out.push_str("## Pattern Breakdown (AST Explanation)\n\n");
        for step in &self.explain_steps {
            let indent = "  ".repeat(step.depth as usize);
            out.push_str(&format!("{indent}- `{}` — {}\n", step.token, step.summary));
        }

        out.push_str("\n## Matches & Capture Groups\n\n");
        out.push_str("| # | Line:Col | `$0` (Full Match) |");
        for g in 1..=self.group_count {
            out.push_str(&format!(" `${g}` |"));
        }
        out.push_str(" Replacement |\n|---|---|---|");
        for _ in 1..=self.group_count {
            out.push_str("---|");
        }
        out.push_str("---|\n");

        for (i, m) in self.matches.iter().enumerate() {
            out.push_str(&format!(
                "| {} | {}:{} | `{}` |",
                i + 1,
                m.line,
                m.col,
                md_cell(m.full_text())
            ));
            for g in 1..=self.group_count {
                let val = m.group_text(g).unwrap_or("-");
                out.push_str(&format!(" `{}` |", md_cell(val)));
            }
            let rep = self
                .replace_result
                .per_match
                .get(i)
                .map(|s| s.as_str())
                .unwrap_or("");
            out.push_str(&format!(" `{}` |\n", md_cell(rep)));
        }

        out.push_str("\n## Live Replacement Preview\n\n```text\n");
        out.push_str(&self.replace_result.output);
        if !self.replace_result.output.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("```\n\n## Unit Test Assertions\n\n");
        out.push_str("| # | Label | Input | Expected | Actual | Result |\n");
        out.push_str("|---|---|---|---|---|---|\n");
        for (i, tc) in self.tests.iter().enumerate() {
            let ev = self.test_evals.get(i);
            let exp_s = if tc.expect_match { "Match" } else { "No Match" };
            let act_s = match ev {
                Some(e) if e.step_limit_hit => "Step Limit",
                Some(e) if e.actual_match => "Match",
                _ => "No Match",
            };
            let res_s = match ev {
                Some(e) if e.passed => "PASS",
                _ => "FAIL",
            };
            out.push_str(&format!(
                "| {} | {} | `{}` | {} | {} | **{}** |\n",
                i + 1,
                md_cell(&tc.label),
                md_cell(&tc.input),
                exp_s,
                act_s,
                res_s
            ));
        }
        out
    }

    pub fn serialize_project_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str("  \"format\": \"freemodos.regexlab.v1\",\n");
        out.push_str(&format!("  \"preset_name\": \"{}\",\n", json_escape(&self.preset_name)));
        out.push_str(&format!("  \"pattern\": \"{}\",\n", json_escape(&self.pattern)));
        out.push_str(&format!("  \"flags\": \"{}\",\n", json_escape(&self.flags.as_str())));
        out.push_str(&format!("  \"test_text\": \"{}\",\n", json_escape(&self.test_text)));
        out.push_str(&format!("  \"replacement\": \"{}\",\n", json_escape(&self.replacement)));
        out.push_str("  \"tests\": [\n");
        for (i, tc) in self.tests.iter().enumerate() {
            let comma = if i + 1 < self.tests.len() { "," } else { "" };
            out.push_str(&format!(
                "    {{\"label\": \"{}\", \"input\": \"{}\", \"expect_match\": {}}}{comma}\n",
                json_escape(&tc.label),
                json_escape(&tc.input),
                if tc.expect_match { "true" } else { "false" }
            ));
        }
        out.push_str("  ]\n");
        out.push_str("}\n");
        out
    }

    pub fn load_project_json_str(&mut self, text: &str) -> Result<(), String> {
        let parsed = parse_project_json(text)?;
        self.push_undo();
        self.preset_idx = None;
        self.preset_name = parsed.preset_name;
        self.pattern = parsed.pattern;
        self.flags = parsed.flags;
        self.test_text = parsed.test_text;
        self.replacement = parsed.replacement;
        if !parsed.tests.is_empty() {
            self.tests = parsed.tests;
        }
        self.selected_match = 0;
        self.text_scroll = 0;
        self.explain_scroll = 0;
        self.recompute();
        self.status = format!(
            "Loaded project '{}' — {} matches in {} steps",
            self.preset_name,
            self.matches.len(),
            self.steps
        );
        Ok(())
    }

    pub fn export_csv_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let ts = now_ms();
        let csv = self.build_csv();
        if let Err(e) = fs.write_file(CSV_EXPORT_PATH, csv.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.csv", CSV_EXPORT_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported {} matches CSV -> {}",
            self.matches.len(),
            CSV_EXPORT_PATH
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.csv",
            CSV_EXPORT_PATH,
            &format!("{} B ({} matches)", csv.len(), self.matches.len()),
        );
        Ok(())
    }

    pub fn export_markdown_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let ts = now_ms();
        let md = self.build_markdown_report();
        if let Err(e) = fs.write_file(MD_EXPORT_PATH, md.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.md", MD_EXPORT_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported Markdown report ({} B) -> {}",
            md.len(),
            MD_EXPORT_PATH
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.md",
            MD_EXPORT_PATH,
            &format!("{} B", md.len()),
        );
        Ok(())
    }

    pub fn save_project_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let ts = now_ms();
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let json = self.serialize_project_json();
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(ts, 0, "project.save", &path, &e);
            return Err(e);
        }
        self.status = format!("Saved project ({} B) -> {}", json.len(), path);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.save",
            &path,
            &format!("{} B", json.len()),
        );
        Ok(())
    }

    pub fn load_project_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<(), String> {
        let ts = now_ms();
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let bytes = match fs.read_file(&path, 512 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(ts, 0, "project.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("File is not valid UTF-8");
                self.sem_log.log_error(ts, 0, "project.load", &path, &err);
                return Err(err);
            }
        };
        if path.ends_with(".json") || text.trim_start().starts_with('{') {
            if let Err(e) = self.load_project_json_str(text) {
                self.sem_log.log_error(ts, 0, "project.load", &path, &e);
                return Err(e);
            }
            self.status = format!("Loaded {} ({} matches)", path, self.matches.len());
            self.sem_log.log_file(
                ts,
                LogActor::App,
                "project.load",
                &path,
                &format!("{} B ({} matches)", bytes.len(), self.matches.len()),
            );
        } else {
            // Allow loading any plain text file directly as test text!
            self.set_test_text(text);
            self.status = format!("Loaded test text {} ({} B)", path, bytes.len());
            self.sem_log.log_file(
                ts,
                LogActor::App,
                "text.load",
                &path,
                &format!("{} B", bytes.len()),
            );
        }
        Ok(())
    }
}

// ============================================================================
// Pure-Rust Formatting & Lossless `.regex.json` Parser Helpers
// ============================================================================

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(match ch {
            '\n' | '\r' | '\t' => ' ',
            c => c,
        });
    }
    out
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            if ch == '"' {
                out.push('"');
                out.push('"');
            } else {
                out.push(ch);
            }
        }
        out.push('"');
        out
    } else {
        String::from(s)
    }
}

fn md_cell(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '|' => out.push_str("\\|"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '`' => out.push('\''),
            c => out.push(c),
        }
    }
    out
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

struct ParsedProject {
    preset_name: String,
    pattern: String,
    flags: RegexFlags,
    test_text: String,
    replacement: String,
    tests: Vec<TestCase>,
}

struct JsonCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            if matches!(self.bytes[self.pos], b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect_byte(&mut self, b: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("JSON expected '{}' at byte {}", b as char, self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    if self.pos >= self.bytes.len() {
                        return Err(String::from("Unterminated escape in JSON string"));
                    }
                    let esc = self.bytes[self.pos];
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0C'),
                        b'u' => {
                            if self.pos + 4 > self.bytes.len() {
                                return Err(String::from("Invalid \\u escape"));
                            }
                            let hex = core::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                                .map_err(|_| String::from("Invalid \\u hex"))?;
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| String::from("Invalid \\u hex"))?;
                            self.pos += 4;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        other => out.push(other as char),
                    }
                }
                _ => {
                    // Multi-byte UTF-8 sequence handling
                    let start = self.pos - 1;
                    let mut end = self.pos;
                    while end < self.bytes.len() && (self.bytes[end] & 0xC0) == 0x80 {
                        end += 1;
                    }
                    let slice = core::str::from_utf8(&self.bytes[start..end])
                        .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                    out.push_str(slice);
                    self.pos = end;
                }
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_bool(&mut self) -> Result<bool, String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Ok(true)
        } else if self.bytes[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Ok(false)
        } else {
            Err(format!("Expected boolean at byte {}", self.pos))
        }
    }

    fn skip_value(&mut self) -> Result<(), String> {
        match self.peek() {
            Some(b'"') => {
                let _ = self.parse_string()?;
                Ok(())
            }
            Some(b'{') => {
                self.pos += 1;
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.expect_byte(b':')?;
                    self.skip_value()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(String::from("Malformed JSON object")),
                    }
                }
            }
            Some(b'[') => {
                self.pos += 1;
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    self.skip_value()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(String::from("Malformed JSON array")),
                    }
                }
            }
            Some(_) => {
                while self.pos < self.bytes.len()
                    && !matches!(self.bytes[self.pos], b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.pos += 1;
                }
                Ok(())
            }
            None => Err(String::from("Unexpected EOF in JSON")),
        }
    }

    fn parse_test_array(&mut self) -> Result<Vec<TestCase>, String> {
        self.expect_byte(b'[')?;
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.expect_byte(b'{')?;
            let mut label = String::from("Assertion");
            let mut input = String::new();
            let mut expect_match = true;
            if self.peek() != Some(b'}') {
                loop {
                    let key = self.parse_string()?;
                    self.expect_byte(b':')?;
                    match key.as_str() {
                        "label" => label = self.parse_string()?,
                        "input" => input = self.parse_string()?,
                        "expect_match" => expect_match = self.parse_bool()?,
                        _ => self.skip_value()?,
                    }
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => break,
                        _ => return Err(String::from("Malformed test object in JSON")),
                    }
                }
            }
            self.expect_byte(b'}')?;
            out.push(TestCase {
                label,
                input,
                expect_match,
            });
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(out);
                }
                _ => return Err(String::from("Malformed tests array in JSON")),
            }
        }
    }
}

fn parse_project_json(text: &str) -> Result<ParsedProject, String> {
    let mut cur = JsonCursor::new(text);
    cur.expect_byte(b'{')?;
    let mut preset_name = String::from("Loaded Project");
    let mut pattern = String::new();
    let mut flags = RegexFlags::default();
    let mut test_text = String::new();
    let mut replacement = String::new();
    let mut tests = Vec::new();
    let mut saw_pattern = false;

    if cur.peek() != Some(b'}') {
        loop {
            let key = cur.parse_string()?;
            cur.expect_byte(b':')?;
            match key.as_str() {
                "preset_name" => preset_name = cur.parse_string()?,
                "pattern" => {
                    pattern = cur.parse_string()?;
                    saw_pattern = true;
                }
                "flags" => {
                    let fs = cur.parse_string()?;
                    flags = RegexFlags::from_str(&fs);
                }
                "test_text" => test_text = cur.parse_string()?,
                "replacement" => replacement = cur.parse_string()?,
                "tests" => tests = cur.parse_test_array()?,
                _ => cur.skip_value()?,
            }
            match cur.peek() {
                Some(b',') => cur.pos += 1,
                Some(b'}') => break,
                _ => return Err(String::from("Malformed .regex.json object")),
            }
        }
    }
    cur.expect_byte(b'}')?;
    if !saw_pattern {
        return Err(String::from("Missing 'pattern' field in .regex.json"));
    }
    Ok(ParsedProject {
        preset_name,
        pattern,
        flags,
        test_text,
        replacement,
        tests,
    })
}
