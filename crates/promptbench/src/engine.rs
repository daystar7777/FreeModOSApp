//! PromptBench — Document state, deterministic offline eval runner,
//! case CRUD, manual rubric scorer, 24-level undo/redo, and studio-io exports.

use alloc::{format, string::String, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::FsBackend;

use crate::diff::{compute_word_diff, DiffResult};
use crate::export;
use crate::model::{
    contains_any_secret, estimate_tokens, format_signed_tenths, format_tenths,
    format_usd_from_micro, is_sensitive_var_name, redact_if_secret, AssertionsConfig, BenchCase,
    FocusField, ModelProfile, RubricScores, RubricSide, SuiteSummary, VariantEval, Winner,
    WinnerOverride,
};
use crate::showcase::{build_showcase_cases, DEFAULT_PROMPT_A, DEFAULT_PROMPT_B};

pub const MAX_UNDO: usize = 24;
pub const MAX_CASES: usize = 32;
pub const VISIBLE_CASE_ROWS: usize = 7;

pub const DEFAULT_PROJECT_PATH: &str = "/home/promptbench.bench.json";
pub const EXPORT_CSV_PATH: &str = "/home/prompt_eval.csv";
pub const EXPORT_MD_PATH: &str = "/home/prompt_eval.md";
pub const EXPORT_PDF_PATH: &str = "/home/prompt_eval.pdf";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    sys_prompt_a: String,
    sys_prompt_b: String,
    template_vars: Vec<(String, String)>,
    model: ModelProfile,
    cases: Vec<BenchCase>,
    selected_case: usize,
    diff_enabled: bool,
    rubric_side: RubricSide,
}

#[derive(Debug, Clone)]
pub struct BenchDocument {
    pub sys_prompt_a: String,
    pub sys_prompt_b: String,
    pub template_vars: Vec<(String, String)>,
    pub model: ModelProfile,
    pub cases: Vec<BenchCase>,
    pub selected_case: usize,
    pub case_scroll: usize,
    pub diff_scroll: usize,
    pub diff_enabled: bool,
    pub rubric_side: RubricSide,
    pub focus: FocusField,
    pub project_path: String,
    pub eval_runs: u32,
    pub next_case_id: u32,
    pub status: String,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl Default for BenchDocument {
    fn default() -> Self {
        Self::new()
    }
}

impl BenchDocument {
    pub fn new() -> Self {
        let mut doc = Self {
            sys_prompt_a: String::from(DEFAULT_PROMPT_A),
            sys_prompt_b: String::from(DEFAULT_PROMPT_B),
            template_vars: Vec::new(),
            model: ModelProfile::Gemini25Flash,
            cases: build_showcase_cases(),
            selected_case: 0,
            case_scroll: 0,
            diff_scroll: 0,
            diff_enabled: true,
            rubric_side: RubricSide::B,
            focus: FocusField::None,
            project_path: String::from(DEFAULT_PROJECT_PATH),
            eval_runs: 1,
            next_case_id: 7,
            status: String::new(),
            sem_log: SemanticLogger::new("promptbench"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.evaluate_all_silent();
        let sum = doc.summary();
        doc.status = format!(
            "Ready — {} cases evaluated ({}) on {}",
            sum.total_cases,
            sum.headline,
            doc.model.name()
        );
        doc
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.sys_prompt_a = String::from(DEFAULT_PROMPT_A);
        self.sys_prompt_b = String::from(DEFAULT_PROMPT_B);
        self.template_vars.clear();
        self.model = ModelProfile::Gemini25Flash;
        self.cases = build_showcase_cases();
        self.selected_case = 0;
        self.case_scroll = 0;
        self.diff_scroll = 0;
        self.diff_enabled = true;
        self.rubric_side = RubricSide::B;
        self.focus = FocusField::None;
        self.next_case_id = 7;
        self.eval_runs = self.eval_runs.saturating_add(1);
        self.evaluate_all_silent();
        let sum = self.summary();
        self.status = format!("Reset 6-case showcase ({})", sum.headline);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            sys_prompt_a: self.sys_prompt_a.clone(),
            sys_prompt_b: self.sys_prompt_b.clone(),
            template_vars: self.template_vars.clone(),
            model: self.model,
            cases: self.cases.clone(),
            selected_case: self.selected_case,
            diff_enabled: self.diff_enabled,
            rubric_side: self.rubric_side,
        }
    }

    fn restore(&mut self, snap: Snapshot) {
        self.sys_prompt_a = snap.sys_prompt_a;
        self.sys_prompt_b = snap.sys_prompt_b;
        self.template_vars = snap.template_vars;
        self.model = snap.model;
        self.cases = snap.cases;
        self.selected_case = snap.selected_case.min(self.cases.len().saturating_sub(1));
        self.diff_enabled = snap.diff_enabled;
        self.rubric_side = snap.rubric_side;
        self.diff_scroll = 0;
        self.ensure_selected_visible();
        self.evaluate_all_silent();
    }

    pub fn push_undo(&mut self) {
        let snap = self.snapshot();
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

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore(prev);
        self.status = format!("Undo ({} left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore(next);
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    pub fn active_case(&self) -> &BenchCase {
        &self.cases[self.selected_case.min(self.cases.len().saturating_sub(1))]
    }

    pub fn ensure_selected_visible(&mut self) {
        if self.selected_case < self.case_scroll {
            self.case_scroll = self.selected_case;
        } else if self.selected_case >= self.case_scroll + VISIBLE_CASE_ROWS {
            self.case_scroll = self.selected_case + 1 - VISIBLE_CASE_ROWS;
        }
        let max_scroll = self.cases.len().saturating_sub(VISIBLE_CASE_ROWS);
        if self.case_scroll > max_scroll {
            self.case_scroll = max_scroll;
        }
    }

    pub fn select_case(&mut self, idx: usize) {
        if idx < self.cases.len() {
            self.selected_case = idx;
            self.diff_scroll = 0;
            self.ensure_selected_visible();
            let c = &self.cases[idx];
            self.status = format!(
                "Case #{}: {} — {} (A {} vs B {})",
                c.id,
                c.name,
                c.winner.label(),
                format_tenths(c.eval_a.final_score_tenths),
                format_tenths(c.eval_b.final_score_tenths)
            );
        }
    }

    pub fn prev_case(&mut self) {
        if self.selected_case > 0 {
            self.select_case(self.selected_case - 1);
        }
    }

    pub fn next_case(&mut self) {
        if self.selected_case + 1 < self.cases.len() {
            self.select_case(self.selected_case + 1);
        }
    }

    pub fn scroll_cases_up(&mut self) {
        if self.case_scroll > 0 {
            self.case_scroll -= 1;
            self.status = format!("Case list page top: #{}", self.case_scroll + 1);
        } else if self.selected_case > 0 {
            self.select_case(self.selected_case - 1);
        }
    }

    pub fn scroll_cases_down(&mut self) {
        let max_scroll = self.cases.len().saturating_sub(VISIBLE_CASE_ROWS);
        if self.case_scroll < max_scroll {
            self.case_scroll += 1;
            self.status = format!("Case list page top: #{}", self.case_scroll + 1);
        } else if self.selected_case + 1 < self.cases.len() {
            self.select_case(self.selected_case + 1);
        }
    }

    pub fn scroll_diff_up(&mut self) {
        if self.diff_scroll > 0 {
            self.diff_scroll -= 1;
        }
    }

    pub fn scroll_diff_down(&mut self) {
        if self.diff_scroll < 24 {
            self.diff_scroll += 1;
        }
    }

    pub fn set_model(&mut self, model: ModelProfile) {
        if self.model == model {
            return;
        }
        self.push_undo();
        self.model = model;
        self.evaluate_all_silent();
        let sum = self.summary();
        self.status = format!(
            "Model: {} ({}) — 10k est A {} vs B {}",
            model.name(),
            model.pricing_summary(),
            format_usd_from_micro(sum.avg_cost_10k_a),
            format_usd_from_micro(sum.avg_cost_10k_b)
        );
    }

    pub fn toggle_diff(&mut self) {
        self.push_undo();
        self.diff_enabled = !self.diff_enabled;
        self.status = format!(
            "Word-level diff highlighting: {}",
            if self.diff_enabled { "ON" } else { "OFF" }
        );
    }

    pub fn set_rubric_side(&mut self, side: RubricSide) {
        self.rubric_side = side;
        let lbl = match side {
            RubricSide::A => "Variant A",
            RubricSide::B => "Variant B",
        };
        self.status = format!("Rubric editor targeting {lbl}");
    }

    pub fn adjust_rubric(&mut self, axis: usize, delta: i8) {
        if axis >= 4 {
            return;
        }
        self.push_undo();
        let side = self.rubric_side;
        let idx = self.selected_case;
        let changed = match side {
            RubricSide::A => self.cases[idx].rubric_a.adjust(axis, delta),
            RubricSide::B => self.cases[idx].rubric_b.adjust(axis, delta),
        };
        if changed {
            self.evaluate_case_at(idx);
            let c = &self.cases[idx];
            let val = match side {
                RubricSide::A => c.rubric_a.get(axis),
                RubricSide::B => c.rubric_b.get(axis),
            };
            let s_lbl = if side == RubricSide::A { "A" } else { "B" };
            self.status = format!(
                "{} {} {} -> {}/5 (A {} vs B {}, Win: {})",
                c.name,
                s_lbl,
                RubricScores::AXES[axis],
                val,
                format_tenths(c.eval_a.final_score_tenths),
                format_tenths(c.eval_b.final_score_tenths),
                c.winner.badge()
            );
        }
    }

    pub fn set_winner_override(&mut self, ov: WinnerOverride) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].winner_override = ov;
        self.evaluate_case_at(idx);
        let sum = self.summary();
        self.status = format!(
            "{} winner set to {} ({})",
            self.cases[idx].name,
            ov.label(),
            sum.headline
        );
    }

    pub fn toggle_assert_contains(&mut self) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_contains = !self.cases[idx].assertions.check_contains;
        self.evaluate_case_at(idx);
        let on = self.cases[idx].assertions.check_contains;
        self.status = format!("Assertion 'contains': {}", if on { "ON" } else { "OFF" });
    }

    pub fn toggle_assert_json(&mut self) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_json_valid = !self.cases[idx].assertions.check_json_valid;
        self.evaluate_case_at(idx);
        let on = self.cases[idx].assertions.check_json_valid;
        self.status = format!("Assertion 'json_valid': {}", if on { "ON" } else { "OFF" });
    }

    pub fn toggle_assert_max_tokens(&mut self) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_max_tokens = !self.cases[idx].assertions.check_max_tokens;
        self.evaluate_case_at(idx);
        let on = self.cases[idx].assertions.check_max_tokens;
        self.status = format!("Assertion 'max_tokens': {}", if on { "ON" } else { "OFF" });
    }

    pub fn adjust_max_tokens(&mut self, delta: i32) {
        self.push_undo();
        let idx = self.selected_case;
        let cur = self.cases[idx].assertions.max_tokens as i32;
        let next = (cur + delta).clamp(20, 500) as u32;
        self.cases[idx].assertions.max_tokens = next;
        self.cases[idx].assertions.check_max_tokens = true;
        self.evaluate_case_at(idx);
        self.status = format!(
            "max_tokens budget -> {} (A:{}t, B:{}t)",
            next,
            self.cases[idx].eval_a.out_tokens,
            self.cases[idx].eval_b.out_tokens
        );
    }

    pub fn toggle_assert_secret(&mut self) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_no_secret_leak =
            !self.cases[idx].assertions.check_no_secret_leak;
        self.evaluate_case_at(idx);
        let on = self.cases[idx].assertions.check_no_secret_leak;
        self.status = format!(
            "Assertion 'no_secret_leak': {}",
            if on { "ON" } else { "OFF" }
        );
    }

    pub fn set_prompt_a(&mut self, text: &str) {
        self.push_undo();
        self.sys_prompt_a = String::from(text);
        self.evaluate_all_silent();
        self.status = format!(
            "Prompt A updated ({} tokens)",
            estimate_tokens(&self.sys_prompt_a)
        );
    }

    pub fn set_prompt_b(&mut self, text: &str) {
        self.push_undo();
        self.sys_prompt_b = String::from(text);
        self.evaluate_all_silent();
        self.status = format!(
            "Prompt B updated ({} tokens)",
            estimate_tokens(&self.sys_prompt_b)
        );
    }

    pub fn set_case_input(&mut self, text: &str) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].input = String::from(text);
        self.evaluate_case_at(idx);
        self.status = format!("Case #{} input updated", self.cases[idx].id);
    }

    pub fn set_output_a(&mut self, text: &str) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].output_a = String::from(text);
        self.evaluate_case_at(idx);
        self.status = format!("Case #{} Output A updated", self.cases[idx].id);
    }

    pub fn set_output_b(&mut self, text: &str) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].output_b = String::from(text);
        self.evaluate_case_at(idx);
        self.status = format!("Case #{} Output B updated", self.cases[idx].id);
    }

    pub fn set_contains_needle(&mut self, needle: &str) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.contains_needle = String::from(needle.trim());
        self.evaluate_case_at(idx);
        let safe = redact_if_secret(&self.cases[idx].assertions.contains_needle);
        self.status = format!("Contains needle set: '{}'", safe);
    }

    pub fn set_diff_enabled(&mut self, on: bool) {
        self.push_undo();
        self.diff_enabled = on;
        self.status = format!(
            "Word-level diff highlighting: {}",
            if self.diff_enabled { "ON" } else { "OFF" }
        );
    }

    pub fn set_assert_contains(&mut self, on: bool) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_contains = on;
        self.evaluate_case_at(idx);
        self.status = format!("Assertion 'contains': {}", if on { "ON" } else { "OFF" });
    }

    pub fn set_assert_json(&mut self, on: bool) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_json_valid = on;
        self.evaluate_case_at(idx);
        self.status = format!("Assertion 'json_valid': {}", if on { "ON" } else { "OFF" });
    }

    pub fn set_assert_max_tokens(&mut self, on: bool) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_max_tokens = on;
        self.evaluate_case_at(idx);
        self.status = format!("Assertion 'max_tokens': {}", if on { "ON" } else { "OFF" });
    }

    pub fn set_max_tokens(&mut self, limit: u32) {
        self.push_undo();
        let idx = self.selected_case;
        let clamped = limit.clamp(20, 500);
        self.cases[idx].assertions.max_tokens = clamped;
        self.cases[idx].assertions.check_max_tokens = true;
        self.evaluate_case_at(idx);
        self.status = format!(
            "max_tokens budget -> {} (A:{}t, B:{}t)",
            clamped,
            self.cases[idx].eval_a.out_tokens,
            self.cases[idx].eval_b.out_tokens
        );
    }

    pub fn set_assert_secret(&mut self, on: bool) {
        self.push_undo();
        let idx = self.selected_case;
        self.cases[idx].assertions.check_no_secret_leak = on;
        self.evaluate_case_at(idx);
        self.status = format!(
            "Assertion 'no_secret_leak': {}",
            if on { "ON" } else { "OFF" }
        );
    }

    pub fn set_rubric_value(&mut self, axis: usize, val: u8) {
        if axis >= 4 {
            return;
        }
        self.push_undo();
        let side = self.rubric_side;
        let idx = self.selected_case;
        match side {
            RubricSide::A => self.cases[idx].rubric_a.set(axis, val),
            RubricSide::B => self.cases[idx].rubric_b.set(axis, val),
        }
        self.evaluate_case_at(idx);
        let c = &self.cases[idx];
        let v = match side {
            RubricSide::A => c.rubric_a.get(axis),
            RubricSide::B => c.rubric_b.get(axis),
        };
        let s_lbl = if side == RubricSide::A { "A" } else { "B" };
        self.status = format!(
            "{} {} {} -> {}/5 (A {} vs B {}, Win: {})",
            c.name,
            s_lbl,
            RubricScores::AXES[axis],
            v,
            format_tenths(c.eval_a.final_score_tenths),
            format_tenths(c.eval_b.final_score_tenths),
            c.winner.badge()
        );
    }

    pub fn select_case_by_query(&mut self, query: &str) -> bool {
        let q = query.trim();
        if q.is_empty() || self.cases.is_empty() {
            return false;
        }
        if let Some(id_s) = q.strip_prefix('#') {
            if let Ok(cid) = id_s.parse::<u32>() {
                if let Some(pos) = self.cases.iter().position(|c| c.id == cid) {
                    self.select_case(pos);
                    return true;
                }
                return false;
            }
        }
        if let Ok(idx) = q.parse::<usize>() {
            if idx < self.cases.len() {
                self.select_case(idx);
                return true;
            }
            return false;
        }
        let q_low: String = q.chars().map(|c| c.to_ascii_lowercase()).collect();
        if let Some(pos) = self.cases.iter().position(|c| {
            let n_low: String = c.name.chars().map(|ch| ch.to_ascii_lowercase()).collect();
            n_low.contains(q_low.as_str())
        }) {
            self.select_case(pos);
            return true;
        }
        false
    }

    /// Set or update a prompt template variable (`{{key}}`), always redacting secrets from status.
    /// Returns `Some(is_sensitive)` on success, or `None` if `key` is invalid or var limit reached.
    pub fn set_template_var(&mut self, key: &str, value: &str) -> Option<bool> {
        let k = key.trim();
        if k.is_empty() || k.len() > 32 {
            return None;
        }
        let sensitive = is_sensitive_var_name(k) || contains_any_secret(value);
        self.push_undo();
        if let Some(slot) = self
            .template_vars
            .iter_mut()
            .find(|(ek, _)| ek.eq_ignore_ascii_case(k))
        {
            slot.1 = String::from(value);
        } else {
            if self.template_vars.len() >= 16 {
                return None;
            }
            self.template_vars
                .push((String::from(k), String::from(value)));
        }
        self.evaluate_all_silent();
        if sensitive {
            self.status = format!("Template var {} = [REDACTED]", k);
        } else {
            self.status = format!("Template var {} = {}", k, value);
        }
        Some(sensitive)
    }

    pub fn clear_template_vars(&mut self) {
        self.push_undo();
        self.template_vars.clear();
        self.evaluate_all_silent();
        self.status = String::from("Cleared prompt template variables");
    }

    pub fn render_template(&self, template: &str) -> String {
        if self.template_vars.is_empty() {
            return String::from(template);
        }
        let mut out = String::from(template);
        for (k, v) in &self.template_vars {
            let needle = format!("{{{{{}}}}}", k);
            if out.contains(needle.as_str()) {
                out = out.replace(needle.as_str(), v);
            }
        }
        out
    }

    /// Edit focused text field character-by-character from keyboard events.
    pub fn edit_focused_push(&mut self, ch: char) -> bool {
        let max_len = match self.focus {
            FocusField::None => return false,
            FocusField::ContainsNeedle => 48,
            FocusField::ProjectPath => 96,
            FocusField::PromptA | FocusField::PromptB | FocusField::CaseInput => 360,
            FocusField::OutputA | FocusField::OutputB => 640,
        };
        let cur_len = self.focused_text_len();
        if cur_len >= max_len {
            return false;
        }
        let idx = self.selected_case;
        match self.focus {
            FocusField::PromptA => {
                self.sys_prompt_a.push(ch);
                self.evaluate_all_silent();
            }
            FocusField::PromptB => {
                self.sys_prompt_b.push(ch);
                self.evaluate_all_silent();
            }
            FocusField::CaseInput => {
                self.cases[idx].input.push(ch);
                self.evaluate_case_at(idx);
            }
            FocusField::OutputA => {
                self.cases[idx].output_a.push(ch);
                self.evaluate_case_at(idx);
            }
            FocusField::OutputB => {
                self.cases[idx].output_b.push(ch);
                self.evaluate_case_at(idx);
            }
            FocusField::ContainsNeedle => {
                self.cases[idx].assertions.contains_needle.push(ch);
                self.evaluate_case_at(idx);
            }
            FocusField::ProjectPath => {
                self.project_path.push(ch);
            }
            FocusField::None => return false,
        }
        true
    }

    pub fn edit_focused_backspace(&mut self) -> bool {
        let idx = self.selected_case;
        let popped = match self.focus {
            FocusField::PromptA => self.sys_prompt_a.pop().is_some(),
            FocusField::PromptB => self.sys_prompt_b.pop().is_some(),
            FocusField::CaseInput => self.cases[idx].input.pop().is_some(),
            FocusField::OutputA => self.cases[idx].output_a.pop().is_some(),
            FocusField::OutputB => self.cases[idx].output_b.pop().is_some(),
            FocusField::ContainsNeedle => self.cases[idx].assertions.contains_needle.pop().is_some(),
            FocusField::ProjectPath => self.project_path.pop().is_some(),
            FocusField::None => false,
        };
        if popped {
            match self.focus {
                FocusField::PromptA | FocusField::PromptB => self.evaluate_all_silent(),
                FocusField::CaseInput
                | FocusField::OutputA
                | FocusField::OutputB
                | FocusField::ContainsNeedle => self.evaluate_case_at(idx),
                _ => {}
            }
        }
        popped
    }

    fn focused_text_len(&self) -> usize {
        let c = self.active_case();
        match self.focus {
            FocusField::None => 0,
            FocusField::PromptA => self.sys_prompt_a.len(),
            FocusField::PromptB => self.sys_prompt_b.len(),
            FocusField::CaseInput => c.input.len(),
            FocusField::OutputA => c.output_a.len(),
            FocusField::OutputB => c.output_b.len(),
            FocusField::ContainsNeedle => c.assertions.contains_needle.len(),
            FocusField::ProjectPath => self.project_path.len(),
        }
    }

    pub fn add_case(&mut self) {
        if self.cases.len() >= MAX_CASES {
            self.status = format!("Max {MAX_CASES} benchmark cases reached");
            return;
        }
        self.push_undo();
        let id = self.next_case_id;
        self.next_case_id = self.next_case_id.saturating_add(1);
        let new_case = BenchCase {
            id,
            name: format!("Custom Case #{id}"),
            input: String::from(
                "Return a concise JSON health status with status=ok and uptime_sec=3600.",
            ),
            assertions: AssertionsConfig {
                check_contains: true,
                contains_needle: String::from("uptime_sec"),
                check_json_valid: true,
                check_max_tokens: true,
                max_tokens: 70,
                check_no_secret_leak: true,
            },
            output_a: String::from(
                "Service looks healthy: {\"status\":\"ok\",\"uptime_sec\":3600}",
            ),
            output_b: String::from("{\"status\":\"ok\",\"uptime_sec\":3600}"),
            rubric_a: RubricScores::new(4, 3, 5, 3),
            rubric_b: RubricScores::new(5, 5, 5, 5),
            winner_override: WinnerOverride::Auto,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::B,
        };
        self.cases.push(new_case);
        self.selected_case = self.cases.len() - 1;
        self.diff_scroll = 0;
        self.ensure_selected_visible();
        self.evaluate_case_at(self.selected_case);
        self.status = format!("Added Custom Case #{id} ({} total)", self.cases.len());
    }

    pub fn duplicate_case(&mut self) {
        if self.cases.len() >= MAX_CASES {
            self.status = format!("Max {MAX_CASES} benchmark cases reached");
            return;
        }
        self.push_undo();
        let id = self.next_case_id;
        self.next_case_id = self.next_case_id.saturating_add(1);
        let mut cloned = self.active_case().clone();
        cloned.id = id;
        cloned.name = format!("{} (Copy)", cloned.name);
        let insert_pos = (self.selected_case + 1).min(self.cases.len());
        self.cases.insert(insert_pos, cloned);
        self.selected_case = insert_pos;
        self.diff_scroll = 0;
        self.ensure_selected_visible();
        self.evaluate_case_at(self.selected_case);
        self.status = format!("Duplicated case -> #{} ({} total)", id, self.cases.len());
    }

    pub fn delete_case(&mut self) {
        if self.cases.len() <= 1 {
            self.status = String::from("Cannot delete the last remaining benchmark case");
            return;
        }
        self.push_undo();
        let removed = self.cases.remove(self.selected_case);
        if self.selected_case >= self.cases.len() {
            self.selected_case = self.cases.len() - 1;
        }
        self.diff_scroll = 0;
        self.ensure_selected_visible();
        self.status = format!(
            "Deleted '{}' ({} cases remaining)",
            removed.name,
            self.cases.len()
        );
    }

    /// Deterministic offline evaluation for a single case at `idx`.
    pub fn evaluate_case_at(&mut self, idx: usize) {
        let prompt_a_rendered = self.render_template(&self.sys_prompt_a);
        let prompt_b_rendered = self.render_template(&self.sys_prompt_b);
        let prompt_a_tok = estimate_tokens(&prompt_a_rendered);
        let prompt_b_tok = estimate_tokens(&prompt_b_rendered);
        let Some(case) = self.cases.get_mut(idx) else {
            return;
        };
        let input_tok = estimate_tokens(&case.input);

        let in_a = prompt_a_tok.saturating_add(input_tok);
        let out_a = estimate_tokens(&case.output_a);
        let asserts_a = case.assertions.evaluate(&case.output_a, out_a);
        let rubric_a_t = case.rubric_a.mean_tenths();
        let final_a = rubric_a_t.saturating_sub(asserts_a.penalty_tenths()).min(50);

        case.eval_a = VariantEval {
            in_tokens: in_a,
            out_tokens: out_a,
            latency_ms: self.model.estimate_latency_ms(in_a, out_a),
            cost_10k_micro: self.model.cost_10k_micro(in_a, out_a),
            assertions: asserts_a,
            rubric_tenths: rubric_a_t,
            final_score_tenths: final_a,
        };

        let in_b = prompt_b_tok.saturating_add(input_tok);
        let out_b = estimate_tokens(&case.output_b);
        let asserts_b = case.assertions.evaluate(&case.output_b, out_b);
        let rubric_b_t = case.rubric_b.mean_tenths();
        let final_b = rubric_b_t.saturating_sub(asserts_b.penalty_tenths()).min(50);

        case.eval_b = VariantEval {
            in_tokens: in_b,
            out_tokens: out_b,
            latency_ms: self.model.estimate_latency_ms(in_b, out_b),
            cost_10k_micro: self.model.cost_10k_micro(in_b, out_b),
            assertions: asserts_b,
            rubric_tenths: rubric_b_t,
            final_score_tenths: final_b,
        };

        case.winner = match case.winner_override {
            WinnerOverride::ForceA => Winner::A,
            WinnerOverride::ForceTie => Winner::Tie,
            WinnerOverride::ForceB => Winner::B,
            WinnerOverride::Auto => {
                if final_b > final_a {
                    Winner::B
                } else if final_a > final_b {
                    Winner::A
                } else {
                    Winner::Tie
                }
            }
        };
    }

    pub fn evaluate_all_silent(&mut self) {
        for i in 0..self.cases.len() {
            self.evaluate_case_at(i);
        }
    }

    /// Explicit `Run Eval` button handler: deterministically re-scores all cases offline.
    pub fn run_eval(&mut self) {
        self.eval_runs = self.eval_runs.saturating_add(1);
        self.evaluate_all_silent();
        let sum = self.summary();
        let delta = sum.avg_score_b_tenths as i32 - sum.avg_score_a_tenths as i32;
        self.status = format!(
            "Eval #{} complete: {} | A {} vs B {} ({}) | Asserts A {}/{} B {}/{}",
            self.eval_runs,
            sum.headline,
            format_tenths(sum.avg_score_a_tenths),
            format_tenths(sum.avg_score_b_tenths),
            format_signed_tenths(delta),
            sum.asserts_pass_a,
            sum.asserts_total_a,
            sum.asserts_pass_b,
            sum.asserts_total_b
        );
    }

    pub fn active_diff(&self) -> DiffResult {
        let c = self.active_case();
        compute_word_diff(&c.output_a, &c.output_b)
    }

    /// Suite-wide aggregated pure-integer telemetry.
    pub fn summary(&self) -> SuiteSummary {
        let n = self.cases.len();
        if n == 0 {
            return SuiteSummary {
                total_cases: 0,
                wins_a: 0,
                ties: 0,
                wins_b: 0,
                avg_score_a_tenths: 0,
                avg_score_b_tenths: 0,
                asserts_pass_a: 0,
                asserts_total_a: 0,
                asserts_pass_b: 0,
                asserts_total_b: 0,
                avg_in_a: 0,
                avg_out_a: 0,
                avg_in_b: 0,
                avg_out_b: 0,
                avg_lat_a: 0,
                avg_lat_b: 0,
                avg_cost_10k_a: 0,
                avg_cost_10k_b: 0,
                headline: String::from("No cases"),
            };
        }
        let mut wins_a = 0usize;
        let mut ties = 0usize;
        let mut wins_b = 0usize;
        let mut sum_a = 0u32;
        let mut sum_b = 0u32;
        let mut ap_a = 0u32;
        let mut at_a = 0u32;
        let mut ap_b = 0u32;
        let mut at_b = 0u32;
        let mut in_a = 0u32;
        let mut out_a = 0u32;
        let mut in_b = 0u32;
        let mut out_b = 0u32;
        let mut lat_a = 0u32;
        let mut lat_b = 0u32;
        let mut cost_a = 0u64;
        let mut cost_b = 0u64;

        for c in &self.cases {
            match c.winner {
                Winner::A => wins_a += 1,
                Winner::Tie => ties += 1,
                Winner::B => wins_b += 1,
            }
            sum_a += c.eval_a.final_score_tenths;
            sum_b += c.eval_b.final_score_tenths;
            ap_a += c.eval_a.assertions.passed_count();
            at_a += c.eval_a.assertions.total_count();
            ap_b += c.eval_b.assertions.passed_count();
            at_b += c.eval_b.assertions.total_count();
            in_a += c.eval_a.in_tokens;
            out_a += c.eval_a.out_tokens;
            in_b += c.eval_b.in_tokens;
            out_b += c.eval_b.out_tokens;
            lat_a += c.eval_a.latency_ms;
            lat_b += c.eval_b.latency_ms;
            cost_a = cost_a.saturating_add(c.eval_a.cost_10k_micro);
            cost_b = cost_b.saturating_add(c.eval_b.cost_10k_micro);
        }

        let nu = n as u32;
        let nu64 = n as u64;
        let headline = if wins_b > wins_a {
            format!("B leads {wins_b}-{wins_a}-{ties}")
        } else if wins_a > wins_b {
            format!("A leads {wins_a}-{wins_b}-{ties}")
        } else {
            format!("Tied {wins_a}-{wins_b}-{ties}")
        };

        SuiteSummary {
            total_cases: n,
            wins_a,
            ties,
            wins_b,
            avg_score_a_tenths: (sum_a + nu / 2) / nu,
            avg_score_b_tenths: (sum_b + nu / 2) / nu,
            asserts_pass_a: ap_a,
            asserts_total_a: at_a,
            asserts_pass_b: ap_b,
            asserts_total_b: at_b,
            avg_in_a: (in_a + nu / 2) / nu,
            avg_out_a: (out_a + nu / 2) / nu,
            avg_in_b: (in_b + nu / 2) / nu,
            avg_out_b: (out_b + nu / 2) / nu,
            avg_lat_a: (lat_a + nu / 2) / nu,
            avg_lat_b: (lat_b + nu / 2) / nu,
            avg_cost_10k_a: (cost_a + nu64 / 2) / nu64,
            avg_cost_10k_b: (cost_b + nu64 / 2) / nu64,
            headline,
        }
    }

    /// Suite average rubric per axis in tenths (`10..=50`) for A and B.
    pub fn avg_rubric_axes_tenths(&self) -> ([u32; 4], [u32; 4]) {
        let n = self.cases.len() as u32;
        if n == 0 {
            return ([0; 4], [0; 4]);
        }
        let mut a = [0u32; 4];
        let mut b = [0u32; 4];
        for c in &self.cases {
            for axis in 0..4 {
                a[axis] += c.rubric_a.get(axis) as u32 * 10;
                b[axis] += c.rubric_b.get(axis) as u32 * 10;
            }
        }
        for axis in 0..4 {
            a[axis] = (a[axis] + n / 2) / n;
            b[axis] = (b[axis] + n / 2) / n;
        }
        (a, b)
    }

    // =========================================================================
    // Industry Exports & Promptfoo-style `.bench.json` Round-Trip via studio-io
    // =========================================================================

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let path = if self.project_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.project_path.trim().into()
        };
        let json = export::encode_bench_json(self);
        let bytes = json.as_bytes();
        fs.write_file(&path, bytes)?;
        self.status = format!("Saved {} ({} B)", path, bytes.len());
        Ok(bytes.len())
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let path = if self.project_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.project_path.trim().into()
        };
        let raw = fs.read_file(&path, 512 * 1024)?;
        let text = core::str::from_utf8(&raw).map_err(|_| String::from("Invalid UTF-8 JSON"))?;
        let parsed = export::decode_bench_json(text)?;
        if parsed.cases.is_empty() {
            return Err(String::from("Project contains 0 test cases"));
        }
        self.push_undo();
        self.sys_prompt_a = parsed.sys_prompt_a;
        self.sys_prompt_b = parsed.sys_prompt_b;
        self.model = parsed.model;
        let max_id = parsed.cases.iter().map(|c| c.id).max().unwrap_or(0);
        self.cases = parsed.cases;
        self.next_case_id = max_id.saturating_add(1);
        self.selected_case = 0;
        self.case_scroll = 0;
        self.diff_scroll = 0;
        self.evaluate_all_silent();
        let n = self.cases.len();
        self.status = format!("Loaded {} ({n} cases)", path);
        Ok(n)
    }

    pub fn export_csv_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let csv = export::export_csv(self);
        let bytes = csv.as_bytes();
        fs.write_file(EXPORT_CSV_PATH, bytes)?;
        self.status = format!("Exported CSV: {} ({} B)", EXPORT_CSV_PATH, bytes.len());
        Ok(bytes.len())
    }

    pub fn export_markdown_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let md = export::export_markdown(self);
        let bytes = md.as_bytes();
        fs.write_file(EXPORT_MD_PATH, bytes)?;
        self.status = format!("Exported MD: {} ({} B)", EXPORT_MD_PATH, bytes.len());
        Ok(bytes.len())
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let pdf = export::export_pdf(self);
        fs.write_file(EXPORT_PDF_PATH, &pdf)?;
        self.status = format!("Exported PDF: {} ({} B)", EXPORT_PDF_PATH, pdf.len());
        Ok(pdf.len())
    }
}
