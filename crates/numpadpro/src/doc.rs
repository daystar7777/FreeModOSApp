//! NumPad Pro — Document model, 4 sheet presets, 10 quick snippets, 24-level
//! undo/redo, live evaluation cache, and Markdown / Plain Text / `.numpad.json` I/O.

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::eval::{evaluate_sheet, AnswerKind, LineEval, Quantity};

/// Monotonic millisecond timestamp on FreeModOS bare-metal; deterministic `0` on host.
#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

pub const MAX_UNDO: usize = 24;
pub const MAX_LINES: usize = 128;
pub const MAX_LINE_LEN: usize = 96;
pub const PRESET_COUNT: usize = 4;
pub const SNIPPET_COUNT: usize = 10;

pub const DEFAULT_JSON_PATH: &str = "/home/numpad_sheet.numpad.json";
pub const DEFAULT_MD_PATH: &str = "/home/numpad_sheet.md";
pub const DEFAULT_TXT_PATH: &str = "/home/numpad_sheet.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    Sheet,
    FilePath,
}

#[derive(Debug, Clone, Copy)]
pub struct SheetPreset {
    pub short_name: &'static str,
    pub full_name: &'static str,
    pub lines: &'static [&'static str],
}

pub const PRESETS: [SheetPreset; PRESET_COUNT] = [
    SheetPreset {
        short_name: "Mix",
        full_name: "Power User Mix",
        lines: &[
            "# Power-User Mix — Variables, FX, Units & Dev",
            "tax = 10%",
            "total = $450 + tax",
            "$450 * 1.1 in KRW",
            "20% off 89000",
            "1920px to rem",
            "256 MiB in KB",
            "72 F to C",
            "10 km in mi",
            "14:30 KST in PST",
            "0xFF to bin",
            "chmod 755",
            "cron */15 * * * *",
            "sum",
        ],
    },
    SheetPreset {
        short_name: "Budget",
        full_name: "Startup Budget (KRW/USD)",
        lines: &[
            "# Startup Monthly Cloud & Team Budget",
            "vat = 10%",
            "cloud = $1200 + vat",
            "gpu = $850",
            "saas = €240 in USD",
            "infra_usd = sum",
            "infra_usd in KRW",
            "# Local Operations (KRW)",
            "office = 2500000 KRW",
            "promo = 15% off 400000 KRW",
            "local_krw = sum",
            "infra_usd + local_krw in KRW",
        ],
    },
    SheetPreset {
        short_name: "Dev Kit",
        full_name: "Dev & Systems Kit",
        lines: &[
            "# Developer, Systems & Ops Conversions",
            "0xFF to bin",
            "0b101010 to hex",
            "0b101010 to dec",
            "65535 to hex",
            "chmod 755",
            "chmod 644",
            "chmod 4755",
            "cron */15 9-17 * * 1-5",
            "cron 0 3 * * 0",
            "1920px to rem",
            "512 MiB in GB",
            "14:30 KST in UTC",
        ],
    },
    SheetPreset {
        short_name: "Units",
        full_name: "Physics & Cooking Units",
        lines: &[
            "# Physics, Travel & Kitchen Conversions",
            "72 F to C",
            "350 F to C",
            "100 C to K",
            "10 km in mi",
            "5.5 ft in cm",
            "24 in in mm",
            "2.5 kg in lb",
            "16 oz in g",
            "sqrt(2) * 100",
            "sin(30) + cos(60)",
            "2^10",
            "09:00 EST in JST",
        ],
    },
];

#[derive(Debug, Clone, Copy)]
pub struct QuickSnippet {
    pub label: &'static str,
    pub desc: &'static str,
    pub expr: &'static str,
}

pub const SNIPPETS: [QuickSnippet; SNIPPET_COUNT] = [
    QuickSnippet { label: "$→KRW", desc: "Insert USD to KRW snippet", expr: "$100 in KRW" },
    QuickSnippet { label: "% off", desc: "Insert percentage discount snippet", expr: "20% off 50000" },
    QuickSnippet { label: "px→rem", desc: "Insert CSS px to rem snippet", expr: "1920px to rem" },
    QuickSnippet { label: "MiB→KB", desc: "Insert MiB to KB data snippet", expr: "256 MiB in KB" },
    QuickSnippet { label: "F→C", desc: "Insert Fahrenheit to Celsius snippet", expr: "72 F to C" },
    QuickSnippet { label: "km→mi", desc: "Insert kilometers to miles snippet", expr: "10 km in mi" },
    QuickSnippet { label: "KST→PST", desc: "Insert KST to PST timezone snippet", expr: "14:30 KST in PST" },
    QuickSnippet { label: "0x→bin", desc: "Insert hex to binary snippet", expr: "0xFF to bin" },
    QuickSnippet { label: "chmod", desc: "Insert chmod permission snippet", expr: "chmod 755" },
    QuickSnippet { label: "cron", desc: "Insert 5-field cron decoder snippet", expr: "cron */15 9-17 * * 1-5" },
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    lines: Vec<String>,
    selected_line: usize,
    scroll_top: usize,
    preset_idx: usize,
    css_base_px: i32,
}

pub struct NumPadDoc {
    pub title: String,
    pub preset_idx: usize,
    pub lines: Vec<String>,
    pub evals: Vec<LineEval>,
    pub vars: BTreeMap<String, Quantity>,
    pub selected_line: usize,
    pub scroll_top: usize,
    pub focus: FocusField,
    pub css_base_px: i32,
    pub file_path: String,
    pub last_copied: String,
    pub status: String,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl NumPadDoc {
    pub fn new() -> Self {
        let mut doc = Self {
            title: String::from(PRESETS[0].full_name),
            preset_idx: 0,
            lines: PRESETS[0].lines.iter().map(|s| String::from(*s)).collect(),
            evals: Vec::new(),
            vars: BTreeMap::new(),
            selected_line: 3, // Highlight `$450 * 1.1 in KRW` immediately on launch
            scroll_top: 0,
            focus: FocusField::Sheet,
            css_base_px: 16,
            file_path: String::from(DEFAULT_JSON_PATH),
            last_copied: String::new(),
            status: String::from("Ready — 14-line Power User Mix loaded (pure Q4 fixed-point)"),
            sem_log: SemanticLogger::new("numpadpro"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.recalc();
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
            "numpadpro",
            &format!(
                "preset={} lines={} vars={}",
                PRESETS[0].short_name,
                doc.lines.len(),
                doc.vars.len()
            ),
        );
        doc
    }

    pub fn recalc(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        if self.selected_line >= self.lines.len() {
            self.selected_line = self.lines.len() - 1;
        }
        let (evals, vars) = evaluate_sheet(&self.lines, self.css_base_px);
        self.evals = evals;
        self.vars = vars;
        self.ensure_visible(14);
    }

    pub fn ensure_visible(&mut self, visible_rows: usize) {
        if visible_rows == 0 {
            return;
        }
        if self.selected_line < self.scroll_top {
            self.scroll_top = self.selected_line;
        } else if self.selected_line >= self.scroll_top + visible_rows {
            self.scroll_top = self.selected_line + 1 - visible_rows;
        }
        let max_scroll = self.lines.len().saturating_sub(visible_rows);
        if self.scroll_top > max_scroll {
            self.scroll_top = max_scroll;
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            selected_line: self.selected_line,
            scroll_top: self.scroll_top,
            preset_idx: self.preset_idx,
            css_base_px: self.css_base_px,
        }
    }

    fn push_undo(&mut self) {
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

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.lines = prev.lines;
        self.selected_line = prev.selected_line;
        self.scroll_top = prev.scroll_top;
        self.preset_idx = prev.preset_idx;
        self.css_base_px = prev.css_base_px;
        self.recalc();
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.lines = next.lines;
        self.selected_line = next.selected_line;
        self.scroll_top = next.scroll_top;
        self.preset_idx = next.preset_idx;
        self.css_base_px = next.css_base_px;
        self.recalc();
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    pub fn load_preset(&mut self, idx: usize) {
        if idx >= PRESET_COUNT {
            return;
        }
        self.push_undo();
        self.preset_idx = idx;
        self.title = String::from(PRESETS[idx].full_name);
        self.lines = PRESETS[idx].lines.iter().map(|s| String::from(*s)).collect();
        self.selected_line = if self.lines.len() > 1 { 1 } else { 0 };
        self.scroll_top = 0;
        self.focus = FocusField::Sheet;
        self.recalc();
        self.status = format!("Loaded preset: {} ({} lines)", self.title, self.lines.len());
    }

    pub fn clear_sheet(&mut self) {
        self.push_undo();
        self.lines = vec![String::from("# New Calculation Sheet"), String::new()];
        self.selected_line = 1;
        self.scroll_top = 0;
        self.focus = FocusField::Sheet;
        self.recalc();
        self.status = String::from("Cleared sheet");
    }

    pub fn cycle_css_base(&mut self) {
        self.push_undo();
        self.css_base_px = match self.css_base_px {
            16 => 14,
            14 => 18,
            _ => 16,
        };
        self.recalc();
        self.status = format!("CSS root font base: {}px", self.css_base_px);
    }

    pub fn set_css_base(&mut self, px: i32) {
        let clamped = px.clamp(8, 32);
        if clamped != self.css_base_px {
            self.push_undo();
            self.css_base_px = clamped;
            self.recalc();
        }
        self.status = format!("CSS root font base: {}px", self.css_base_px);
    }

    /// Evaluate an expression against the current sheet's variables/context without mutating lines.
    pub fn eval_ad_hoc(&self, expr: &str) -> LineEval {
        let mut probe = self.lines.clone();
        probe.push(sanitize_line(expr));
        let (evals, _) = evaluate_sheet(&probe, self.css_base_px);
        evals.into_iter().last().unwrap_or_else(LineEval::empty)
    }

    pub fn select_line(&mut self, idx: usize) {
        if idx < self.lines.len() {
            self.selected_line = idx;
            self.focus = FocusField::Sheet;
            self.ensure_visible(14);
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        if self.lines.is_empty() {
            return;
        }
        let next = (self.selected_line as i32 + delta).clamp(0, (self.lines.len() - 1) as i32) as usize;
        self.selected_line = next;
        self.focus = FocusField::Sheet;
        self.ensure_visible(14);
    }

    pub fn scroll_by(&mut self, delta: i32, visible_rows: usize) {
        let max_scroll = self.lines.len().saturating_sub(visible_rows);
        let next = (self.scroll_top as i32 + delta).clamp(0, max_scroll as i32) as usize;
        self.scroll_top = next;
    }

    pub fn set_line_text(&mut self, idx: usize, text: &str) {
        if idx >= self.lines.len() {
            return;
        }
        let clean = sanitize_line(text);
        if self.lines[idx] == clean {
            self.selected_line = idx;
            return;
        }
        self.push_undo();
        self.lines[idx] = clean;
        self.selected_line = idx;
        self.focus = FocusField::Sheet;
        self.recalc();
        if let Some(ev) = self.evals.get(idx) {
            if !ev.display.is_empty() {
                self.status = format!("Line {}: {}", idx + 1, ev.display);
            } else {
                self.status = format!("Edited line {}", idx + 1);
            }
        }
    }

    pub fn push_char_selected(&mut self, ch: char) {
        if self.selected_line >= self.lines.len() {
            return;
        }
        if self.lines[self.selected_line].len() + ch.len_utf8() > MAX_LINE_LEN {
            return;
        }
        self.push_undo();
        self.lines[self.selected_line].push(ch);
        self.recalc();
    }

    pub fn backspace_selected(&mut self) -> bool {
        if self.selected_line >= self.lines.len() {
            return false;
        }
        if self.lines[self.selected_line].is_empty() {
            if self.lines.len() > 1 && self.selected_line > 0 {
                self.push_undo();
                self.lines.remove(self.selected_line);
                self.selected_line -= 1;
                self.recalc();
                return true;
            }
            return false;
        }
        self.push_undo();
        self.lines[self.selected_line].pop();
        self.recalc();
        true
    }

    pub fn add_line_after_selected(&mut self, initial: &str) {
        if self.lines.len() >= MAX_LINES {
            self.status = String::from("Maximum 128 lines reached");
            return;
        }
        self.push_undo();
        let insert_at = (self.selected_line + 1).min(self.lines.len());
        self.lines.insert(insert_at, sanitize_line(initial));
        self.selected_line = insert_at;
        self.focus = FocusField::Sheet;
        self.recalc();
        self.status = if initial.is_empty() {
            format!("Inserted blank line {}", insert_at + 1)
        } else {
            format!("Inserted snippet at line {}", insert_at + 1)
        };
    }

    pub fn duplicate_selected_line(&mut self) {
        if self.lines.len() >= MAX_LINES || self.selected_line >= self.lines.len() {
            return;
        }
        let copy = self.lines[self.selected_line].clone();
        self.add_line_after_selected(&copy);
        self.status = format!("Duplicated line {}", self.selected_line);
    }

    pub fn delete_selected_line(&mut self) {
        if self.lines.is_empty() {
            return;
        }
        self.push_undo();
        if self.lines.len() == 1 {
            self.lines[0].clear();
            self.selected_line = 0;
        } else {
            self.lines.remove(self.selected_line);
            if self.selected_line >= self.lines.len() {
                self.selected_line = self.lines.len() - 1;
            }
        }
        self.recalc();
        self.status = format!("Deleted line ({} remaining)", self.lines.len());
    }

    pub fn move_line_up(&mut self) {
        if self.selected_line == 0 || self.selected_line >= self.lines.len() {
            return;
        }
        self.push_undo();
        self.lines.swap(self.selected_line, self.selected_line - 1);
        self.selected_line -= 1;
        self.recalc();
        self.status = format!("Moved line up to #{}", self.selected_line + 1);
    }

    pub fn move_line_down(&mut self) {
        if self.selected_line + 1 >= self.lines.len() {
            return;
        }
        self.push_undo();
        self.lines.swap(self.selected_line, self.selected_line + 1);
        self.selected_line += 1;
        self.recalc();
        self.status = format!("Moved line down to #{}", self.selected_line + 1);
    }

    pub fn insert_snippet(&mut self, snippet_idx: usize) {
        let Some(sn) = SNIPPETS.get(snippet_idx) else {
            return;
        };
        if self.selected_line < self.lines.len() && self.lines[self.selected_line].trim().is_empty() {
            self.set_line_text(self.selected_line, sn.expr);
        } else {
            self.add_line_after_selected(sn.expr);
        }
    }

    pub fn copy_line_answer(&mut self, idx: usize) -> Option<String> {
        let ev = self.evals.get(idx)?;
        if ev.display.is_empty() || ev.kind == AnswerKind::Error {
            self.status = format!("Line {} has no copyable answer", idx + 1);
            return None;
        }
        self.last_copied = ev.display.clone();
        self.selected_line = idx;
        self.status = format!("Copied line {}: {}", idx + 1, self.last_copied);
        Some(self.last_copied.clone())
    }

    pub fn copy_selected_answer(&mut self) -> Option<String> {
        self.copy_line_answer(self.selected_line)
    }

    pub fn copy_all_answers(&mut self) -> String {
        let mut out = Vec::new();
        for (i, ev) in self.evals.iter().enumerate() {
            if !ev.display.is_empty() && ev.kind != AnswerKind::Error {
                out.push(format!("{} = {}", self.lines[i].trim(), ev.display));
            }
        }
        let joined = out.join("\n");
        self.last_copied = joined.clone();
        self.status = format!("Copied {} answers to clipboard", out.len());
        joined
    }

    /// Summary string for the bottom inspector bar (active variables & answered count).
    pub fn summary_text(&self) -> String {
        let answered = self
            .evals
            .iter()
            .filter(|e| !e.display.is_empty() && e.kind != AnswerKind::Error)
            .count();
        let errors = self.evals.iter().filter(|e| e.kind == AnswerKind::Error).count();
        let mut var_part = String::new();
        for (i, (k, v)) in self.vars.iter().take(4).enumerate() {
            if i > 0 {
                var_part.push_str(", ");
            }
            var_part.push_str(&format!("{k}={}", v.format_display()));
        }
        if var_part.is_empty() {
            if errors > 0 {
                format!("{answered}/{} ok  |  {errors} err  |  base {}px", self.lines.len(), self.css_base_px)
            } else {
                format!("{answered}/{} live  |  0 vars  |  base {}px", self.lines.len(), self.css_base_px)
            }
        } else {
            format!("Vars: {var_part}  |  {answered} live")
        }
    }

    // ========================================================================
    // Path Derivation & Standard Exports (Markdown, Plain Text, .numpad.json)
    // ========================================================================

    pub fn derived_export_path(&self, ext: &str) -> String {
        let p = self.file_path.trim();
        if p.is_empty() {
            return match ext {
                "md" => String::from(DEFAULT_MD_PATH),
                "txt" => String::from(DEFAULT_TXT_PATH),
                _ => String::from(DEFAULT_JSON_PATH),
            };
        }
        if let Some(stem) = p.strip_suffix(".numpad.json") {
            return format!("{stem}.{ext}");
        }
        if let Some(stem) = p.strip_suffix(".json") {
            return format!("{stem}.{ext}");
        }
        if let Some(dot) = p.rfind('.') {
            if p.rfind('/').map_or(true, |slash| dot > slash) {
                return format!("{}.{ext}", &p[..dot]);
            }
        }
        format!("{p}.{ext}")
    }

    /// Render a clean, aligned Markdown calculation report table.
    pub fn render_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("# NumPad Pro — {}\n\n", self.title));
        out.push_str(&format!(
            "> Pure Q4 Fixed-Point Calculation Report · CSS Base: `{}px` · {} lines\n\n",
            self.css_base_px,
            self.lines.len()
        ));
        out.push_str("| # | Expression | Type | Answer |\n");
        out.push_str("|---:|:-----------|:----:|-------:|\n");
        for (i, (line, ev)) in self.lines.iter().zip(self.evals.iter()).enumerate() {
            let expr_esc = escape_md_cell(line.trim());
            let ans_esc = escape_md_cell(&ev.display);
            let badge = if ev.kind.badge().is_empty() {
                if ev.kind == AnswerKind::Comment { "NOTE" } else { "—" }
            } else {
                ev.kind.badge()
            };
            let ans_cell = if ans_esc.is_empty() {
                String::from("—")
            } else {
                format!("`{ans_esc}`")
            };
            out.push_str(&format!("| {} | `{}` | {} | {} |\n", i + 1, expr_esc, badge, ans_cell));
        }
        if !self.vars.is_empty() {
            out.push_str("\n## Active Variables\n\n");
            for (k, v) in &self.vars {
                out.push_str(&format!("- `{k}` = **{}**\n", v.format_display()));
            }
        }
        out
    }

    /// Render a clean plain-text sheet with aligned answer columns.
    pub fn render_plain_text(&self) -> String {
        let mut out = String::new();
        let max_expr = self
            .lines
            .iter()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(24)
            .clamp(24, 48);
        for (line, ev) in self.lines.iter().zip(self.evals.iter()) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                out.push('\n');
            } else if ev.display.is_empty() {
                out.push_str(trimmed);
                out.push('\n');
            } else {
                let len = trimmed.chars().count();
                let pad = max_expr.saturating_sub(len) + 3;
                out.push_str(trimmed);
                for _ in 0..pad {
                    out.push(' ');
                }
                out.push_str("=> ");
                out.push_str(&ev.display);
                out.push('\n');
            }
        }
        out
    }

    /// Serialize project into lossless `.numpad.json` (`format: "numpadpro-v1"`).
    pub fn serialize_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str("  \"format\": \"numpadpro-v1\",\n");
        out.push_str(&format!("  \"title\": \"{}\",\n", escape_json_str(&self.title)));
        out.push_str(&format!("  \"preset_idx\": {},\n", self.preset_idx));
        out.push_str(&format!("  \"css_base_px\": {},\n", self.css_base_px));
        out.push_str("  \"lines\": [\n");
        for (i, line) in self.lines.iter().enumerate() {
            let comma = if i + 1 < self.lines.len() { "," } else { "" };
            out.push_str(&format!("    \"{}\"{comma}\n", escape_json_str(line)));
        }
        out.push_str("  ]\n");
        out.push_str("}\n");
        out
    }

    /// Parse and load `.numpad.json`, updating state and re-evaluating live.
    pub fn load_json_str(&mut self, raw: &str) -> Result<(), String> {
        let fmt = extract_json_string_field(raw, "format")
            .ok_or_else(|| String::from("Missing format field"))?;
        if fmt != "numpadpro-v1" {
            return Err(format!("Unsupported format: {fmt}"));
        }
        let title = extract_json_string_field(raw, "title")
            .unwrap_or_else(|| String::from("Loaded Sheet"));
        let preset_idx = extract_json_int_field(raw, "preset_idx")
            .unwrap_or(0)
            .clamp(0, (PRESET_COUNT - 1) as i64) as usize;
        let css_base_px = extract_json_int_field(raw, "css_base_px")
            .unwrap_or(16)
            .clamp(8, 32) as i32;
        let lines = extract_json_string_array(raw, "lines")
            .ok_or_else(|| String::from("Missing lines array"))?;
        if lines.is_empty() {
            return Err(String::from("Empty lines array"));
        }

        self.push_undo();
        self.title = title;
        self.preset_idx = preset_idx;
        self.css_base_px = css_base_px;
        self.lines = lines.into_iter().take(MAX_LINES).map(|s| sanitize_line(&s)).collect();
        self.selected_line = 0;
        self.scroll_top = 0;
        self.recalc();
        self.status = format!("Loaded {} lines from JSON", self.lines.len());
        Ok(())
    }

    pub fn save_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_JSON_PATH)
        } else {
            self.file_path.trim().to_string()
        };
        let data = self.serialize_json();
        let ts = now_ms();
        if let Err(e) = fs.write_file(&path, data.as_bytes()) {
            self.sem_log.log_error(ts, 19, "sheet.save", &path, &e);
            return Err(e);
        }
        self.status = format!("Saved {path} ({} B)", data.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "sheet.save",
            &path,
            &format!("{}B {} lines", data.len(), self.lines.len()),
        );
        Ok(path)
    }

    pub fn load_json_from_fs(&mut self, fs: &dyn FsBackend) -> Result<String, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_JSON_PATH)
        } else {
            self.file_path.trim().to_string()
        };
        let ts = now_ms();
        let bytes = match fs.read_file(&path, 256 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(ts, 20, "sheet.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 JSON");
                self.sem_log.log_error(ts, 20, "sheet.load", &path, &err);
                return Err(err);
            }
        };
        if let Err(e) = self.load_json_str(text) {
            self.sem_log.log_error(ts, 20, "sheet.load", &path, &e);
            return Err(e);
        }
        self.status = format!("Loaded {path} ({} lines)", self.lines.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "sheet.load",
            &path,
            &format!("{} lines", self.lines.len()),
        );
        Ok(path)
    }

    pub fn export_markdown_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.derived_export_path("md");
        let md = self.render_markdown();
        let ts = now_ms();
        if let Err(e) = fs.write_file(&path, md.as_bytes()) {
            self.sem_log.log_error(ts, 21, "export.md", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported MD: {path} ({} B)", md.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.md",
            &path,
            &format!("{}B", md.len()),
        );
        Ok(path)
    }

    pub fn export_plain_text_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.derived_export_path("txt");
        let txt = self.render_plain_text();
        let ts = now_ms();
        if let Err(e) = fs.write_file(&path, txt.as_bytes()) {
            self.sem_log.log_error(ts, 22, "export.txt", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported TXT: {path} ({} B)", txt.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.txt",
            &path,
            &format!("{}B", txt.len()),
        );
        Ok(path)
    }
}

fn sanitize_line(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch == '\n' || ch == '\r' {
            continue;
        }
        let mapped = if ch == '\t' { ' ' } else { ch };
        if out.len() + mapped.len_utf8() > MAX_LINE_LEN {
            break;
        }
        out.push(mapped);
    }
    out
}

fn escape_md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('`', "'")
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn parse_json_string_at(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    let mut raw_buf = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let s = String::from_utf8(raw_buf).ok()?;
            return Some((s, i + 1));
        }
        if b == b'\\' {
            i += 1;
            let esc = *bytes.get(i)?;
            match esc {
                b'"' => raw_buf.push(b'"'),
                b'\\' => raw_buf.push(b'\\'),
                b'/' => raw_buf.push(b'/'),
                b'n' => raw_buf.push(b'\n'),
                b'r' => raw_buf.push(b'\r'),
                b't' => raw_buf.push(b'\t'),
                b'u' if i + 4 < bytes.len() => {
                    let hex = core::str::from_utf8(&bytes[i + 1..i + 5]).ok()?;
                    let code = u32::from_str_radix(hex, 16).ok()?;
                    if let Some(ch) = char::from_u32(code) {
                        let mut enc = [0u8; 4];
                        raw_buf.extend_from_slice(ch.encode_utf8(&mut enc).as_bytes());
                    }
                    i += 4;
                }
                other => raw_buf.push(other),
            }
            i += 1;
        } else {
            raw_buf.push(b);
            i += 1;
        }
    }
    None
}

fn find_json_field_value_start(raw: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{key}\"");
    let pos = raw.find(&needle)?;
    let bytes = raw.as_bytes();
    let mut i = pos + needle.len();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) != Some(&b':') {
        return None;
    }
    i += 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    Some(i)
}

fn extract_json_string_field(raw: &str, key: &str) -> Option<String> {
    let i = find_json_field_value_start(raw, key)?;
    parse_json_string_at(raw.as_bytes(), i).map(|(s, _)| s)
}

fn extract_json_int_field(raw: &str, key: &str) -> Option<i64> {
    let mut i = find_json_field_value_start(raw, key)?;
    let bytes = raw.as_bytes();
    let start = i;
    if bytes.get(i) == Some(&b'-') {
        i += 1;
    }
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    core::str::from_utf8(&bytes[start..i]).ok()?.parse::<i64>().ok()
}

fn extract_json_string_array(raw: &str, key: &str) -> Option<Vec<String>> {
    let mut i = find_json_field_value_start(raw, key)?;
    let bytes = raw.as_bytes();
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    i += 1;
    let mut out = Vec::new();
    loop {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if bytes.get(i) == Some(&b']') {
            return Some(out);
        }
        let (s, next_i) = parse_json_string_at(bytes, i)?;
        out.push(s);
        i = next_i;
    }
}
